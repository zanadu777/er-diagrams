use crate::dbms::sql_server::SQL_SERVER;
use crate::dbms::sql_server::dialect as sql_server;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::{Validated, metadata::*, type_declaration};
use crate::diagram::{Table, models::Schema};
use std::collections::BTreeSet;

pub fn quote(name: &str) -> String {
    sql_server::quote(name)
}

pub fn literal(text: &str) -> String {
    format!("N'{}'", text.replace('\'', "''"))
}

pub fn generate_selected(
    schema: &Schema,
    quoting: IdentifierQuoting,
    table_id: Option<u64>,
) -> Result<String, String> {
    let quote = |name: &str| quoting.quote(name, SQL_SERVER);
    let table_name = |table: &Table| sql_server::table_name(table, quoting);
    let model = Validated::new(schema, SQL_SERVER)?;
    let mut schemas = BTreeSet::new();
    let mut dependencies = Vec::new();
    let mut seen = BTreeSet::new();
    for table in schema
        .tables
        .iter()
        .filter(|table| table_id.is_none_or(|id| table.id == id))
    {
        let parts = crate::ddl::table_parts(table, SQL_SERVER)?;
        if parts.len() == 2 {
            schemas.insert(parts[0].to_owned());
        }
        if let Some(metadata) = &table.native {
            if !metadata.unsupported.is_empty() {
                return Err(format!(
                    "Cannot faithfully script '{}': {}.",
                    table.name,
                    metadata.unsupported.join("; ")
                ));
            }
            // Expressions are stored as SQL, not editable diagram objects. Never silently
            // leave them pointing at old names after a diagram edit.
            let expressions = metadata
                .columns
                .values()
                .any(|column| column.computed.is_some())
                || !metadata.checks.is_empty()
                || metadata.indexes.iter().any(|index| index.filter.is_some());
            if expressions
                && metadata.original_columns.iter().any(|saved| {
                    !table
                        .columns
                        .iter()
                        .any(|column| column.id == saved.id && column.name == saved.name)
                })
            {
                return Err(format!(
                    "'{}' has imported SQL expressions and renamed/deleted columns. Update those expressions before scripting; this editor cannot rewrite them safely yet.",
                    table.name
                ));
            }
            for dependency in &metadata.dependencies {
                if seen.insert(dependency.clone()) {
                    dependencies.push(dependency.clone());
                }
            }
        }
    }
    let mut statements = vec![
        "-- Table definitions and dependencies only; no database creation, data, or unrelated programmable objects.\nSET ANSI_NULLS ON;\nSET QUOTED_IDENTIFIER ON;\nSET ANSI_PADDING ON;".to_owned()
    ];
    for name in schemas {
        statements.push(format!(
            "IF SCHEMA_ID({}) IS NULL EXEC({});",
            literal(&name),
            literal(&format!("CREATE SCHEMA {}", quote(&name)))
        ));
    }
    statements.extend(dependencies);
    if schema
        .tables
        .iter()
        .filter(|table| table_id.is_none_or(|id| table.id == id))
        .any(|table| table.native.is_none())
    {
        statements.push("-- Tables without imported SQL Server metadata include only their stored modeled definitions; additional database-specific properties are not inferred.".into());
    }
    for table in schema
        .tables
        .iter()
        .filter(|table| table_id.is_none_or(|id| table.id == id))
    {
        let metadata = table.native.as_ref();
        let mut definitions = Vec::new();
        for column in &table.columns {
            let saved = metadata.and_then(|m| {
                m.original_columns
                    .iter()
                    .find(|saved| saved.id == column.id)
            });
            let extra = saved.and_then(|saved| metadata?.columns.get(&saved.name));
            let mut definition = format!("    {}", quote(&column.name));
            if let Some(expression) = extra.and_then(|extra| extra.computed.as_ref()) {
                if saved.is_some_and(|saved| {
                    saved.data_type != column.data_type
                        || saved.length != column.length
                        || saved.nullable != column.nullable
                }) {
                    return Err(format!(
                        "Computed column '{}.{}' cannot be changed independently of its expression.",
                        table.name, column.name
                    ));
                }
                definition.push_str(&format!(" AS {expression}"));
                if extra.is_some_and(|extra| extra.persisted) {
                    definition.push_str(" PERSISTED");
                    if !column.nullable {
                        definition.push_str(" NOT NULL");
                    }
                }
            } else {
                definition.push_str(&format!(
                    " {}",
                    quoting.format_type(&type_declaration(column, SQL_SERVER)?, SQL_SERVER)?
                ));
                if let Some(extra) = extra {
                    if let Some(collection) = &extra.xml_collection {
                        if !column.data_type.eq_ignore_ascii_case("xml") {
                            return Err(format!(
                                "Typed XML column '{}.{}' has been changed to a non-XML type.",
                                table.name, column.name
                            ));
                        }
                        definition.push_str(&format!(
                            " ({} {collection})",
                            if extra.xml_document {
                                "DOCUMENT"
                            } else {
                                "CONTENT"
                            }
                        ));
                    }
                    if let Some(collation) = &extra.collation {
                        let (base, _) = sql_server::split_type(&column.data_type);
                        let character_type = matches!(
                            base.trim()
                                .trim_matches(['[', ']'])
                                .to_ascii_lowercase()
                                .as_str(),
                            "char" | "varchar" | "nchar" | "nvarchar" | "text" | "ntext"
                        );
                        if !character_type
                            && saved.is_some_and(|saved| saved.data_type != column.data_type)
                        {
                            return Err(format!(
                                "Column '{}.{}' has an imported collation; changing its type requires updating that metadata.",
                                table.name, column.name
                            ));
                        }
                        definition.push_str(&format!(" COLLATE {}", quote(collation)));
                    }
                    if let Some(identity) = &extra.identity {
                        if saved.is_some_and(|saved| {
                            saved.data_type != column.data_type || saved.nullable != column.nullable
                        }) {
                            return Err(format!(
                                "Identity column '{}.{}' has incompatible edits.",
                                table.name, column.name
                            ));
                        }
                        definition.push_str(&format!(" {identity}"));
                    }
                    if extra.rowguid {
                        if !column.data_type.eq_ignore_ascii_case("uniqueidentifier")
                            && saved.is_some_and(|saved| saved.data_type != column.data_type)
                        {
                            return Err(format!(
                                "ROWGUIDCOL '{}.{}' must retain a uniqueidentifier type.",
                                table.name, column.name
                            ));
                        }
                        definition.push_str(" ROWGUIDCOL");
                    }
                    if extra.sparse {
                        if !column.nullable {
                            return Err(format!(
                                "Sparse column '{}.{}' must remain nullable.",
                                table.name, column.name
                            ));
                        }
                        definition.push_str(" SPARSE");
                    }
                }
                definition.push_str(if column.nullable {
                    " NULL"
                } else {
                    " NOT NULL"
                });
                if let Some((name, expression)) = extra.and_then(|extra| extra.default.as_ref()) {
                    definition
                        .push_str(&format!(" CONSTRAINT {} DEFAULT {expression}", quote(name)));
                }
            }
            definitions.push(definition);
        }
        let primary: Vec<_> = table
            .columns
            .iter()
            .filter(|column| column.primary_key)
            .map(|column| column.id)
            .collect();
        let saved_primary: Vec<_> = metadata
            .map(|metadata| {
                metadata
                    .original_columns
                    .iter()
                    .filter(|column| column.primary_key)
                    .map(|column| column.id)
                    .collect()
            })
            .unwrap_or_default();
        let unchanged_primary = primary == saved_primary;
        let mut has_primary = false;
        if let Some(metadata) = metadata {
            for index in metadata
                .indexes
                .iter()
                .filter(|index| index.primary || index.constraint)
            {
                if index.primary && !unchanged_primary {
                    continue;
                }
                if index.primary {
                    has_primary = true;
                }
                definitions.push(format!(
                    "    CONSTRAINT {} {} {} ({}){}{}",
                    quote(&index.name),
                    if index.primary {
                        "PRIMARY KEY"
                    } else {
                        "UNIQUE"
                    },
                    index.kind,
                    index_columns(table, index, quoting)?,
                    index.options,
                    index.storage
                ));
            }
        }
        if !has_primary && !primary.is_empty() {
            let saved_index =
                metadata.and_then(|metadata| metadata.indexes.iter().find(|index| index.primary));
            let kind = saved_index.map_or_else(
                || {
                    if metadata.is_some_and(|metadata| {
                        metadata
                            .indexes
                            .iter()
                            .any(|index| index.kind == "CLUSTERED")
                    }) {
                        "NONCLUSTERED"
                    } else {
                        "CLUSTERED"
                    }
                },
                |index| index.kind.as_str(),
            );
            let name = saved_index.map_or(String::new(), |index| {
                format!("CONSTRAINT {} ", quote(&index.name))
            });
            definitions.push(format!(
                "    {name}PRIMARY KEY {kind} ({}){}{}",
                table
                    .columns
                    .iter()
                    .filter(|column| column.primary_key)
                    .map(|column| quote(&column.name))
                    .collect::<Vec<_>>()
                    .join(", "),
                saved_index.map_or("", |index| index.options.as_str()),
                saved_index.map_or("", |index| index.storage.as_str())
            ));
        }
        if let Some(keys) = model.unique_keys.get(&table.id) {
            for key in keys {
                let represented = metadata.is_some_and(|metadata| {
                    metadata.indexes.iter().any(|index| {
                        if !index.unique
                            || index.filter.is_some()
                            || (index.primary && !unchanged_primary)
                        {
                            return false;
                        }
                        let mut ids = index
                            .columns
                            .iter()
                            .filter_map(|(name, _)| {
                                current_column(table, name).ok().map(|column| column.id)
                            })
                            .collect::<Vec<_>>();
                        let mut required = key.clone();
                        ids.sort_unstable();
                        required.sort_unstable();
                        ids == required
                    })
                });
                if !represented {
                    definitions.push(format!(
                        "    UNIQUE ({})",
                        key.iter()
                            .map(|id| quote(
                                &table
                                    .columns
                                    .iter()
                                    .find(|column| column.id == *id)
                                    .expect("validated key")
                                    .name
                            ))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
            }
        }
        statements.push(format!(
            "CREATE TABLE {} (\n{}\n){};",
            table_name(table)?,
            definitions.join(",\n"),
            metadata.map_or("", |metadata| metadata.storage.as_str())
        ));
    }
    // Unique indexes must precede foreign keys that reference them.
    for table in schema
        .tables
        .iter()
        .filter(|table| table_id.is_none_or(|id| table.id == id))
    {
        if let Some(metadata) = &table.native {
            for index in metadata
                .indexes
                .iter()
                .filter(|index| !index.primary && !index.constraint)
            {
                statements.push(super::index::statement(table, index, quoting)?);
            }
            for check in &metadata.checks {
                statements.extend(super::check::statements(table, check, quoting)?);
            }
        }
    }
    for group in model
        .foreign_keys
        .iter()
        .filter(|group| table_id.is_none_or(|id| group[0].from_table == id))
    {
        let (source, _, _, _) = model.resolve(group[0]);
        let extra = source.native.as_ref().and_then(|metadata| {
            group[0]
                .foreign_key
                .as_ref()
                .and_then(|part| metadata.foreign_keys.get(&part.group))
        });
        statements.extend(super::foreign_key::statements(
            &model, group, extra, quoting,
        )?);
    }
    for table in schema
        .tables
        .iter()
        .filter(|table| table_id.is_none_or(|id| table.id == id))
    {
        if let Some(metadata) = &table.native {
            let target = table_name(table)?;
            if metadata.fulltext.is_some() {
                statements.extend(super::fulltext::statements(table, quoting)?);
            }
            for index in metadata.indexes.iter().filter(|index| {
                index.disabled
                    && (!index.primary || table.columns.iter().any(|column| column.primary_key))
            }) {
                statements.push(format!(
                    "ALTER INDEX {} ON {target} DISABLE;",
                    quote(&index.name)
                ));
            }
        }
    }
    Ok(statements.join("\n\n"))
}

pub fn index_columns(
    table: &Table,
    index: &IndexDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    index
        .columns
        .iter()
        .map(|(name, descending)| {
            let column = current_column(table, name)?;
            sql_server::validate_key_type(column).map_err(|error| {
                format!("Invalid index '{}.{}': {error}", table.name, index.name)
            })?;
            Ok(format!(
                "{} {}",
                quoting.quote(&column.name, SQL_SERVER),
                if *descending { "DESC" } else { "ASC" }
            ))
        })
        .collect::<Result<Vec<_>, String>>()
        .map(|columns| columns.join(", "))
}
