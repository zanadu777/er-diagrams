use super::{Validated, sql_server, type_declaration};
use crate::diagram::{
    Column, Table,
    models::{Dbms, Schema},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use super::identifier_quoting::IdentifierQuoting;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TableDefinition {
    pub original_name: String,
    pub original_columns: Vec<Column>,
    pub columns: BTreeMap<String, ColumnDefinition>,
    pub indexes: Vec<IndexDefinition>,
    pub checks: Vec<CheckDefinition>,
    pub foreign_keys: BTreeMap<String, ForeignKeyDefinition>,
    pub dependencies: Vec<String>,
    pub storage: String,
    pub unsupported: Vec<String>,
    pub fulltext: Option<FullTextDefinition>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FullTextDefinition {
    pub catalog: String,
    pub key: String,
    pub tracking: String,
    pub system_stoplist: bool,
    pub enabled: bool,
    pub columns: Vec<(String, Option<String>, i32, bool)>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ColumnDefinition {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias_base_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias_length: Option<u32>,
    pub identity: Option<String>,
    pub computed: Option<String>,
    pub persisted: bool,
    pub rowguid: bool,
    pub sparse: bool,
    pub collation: Option<String>,
    pub xml_collection: Option<String>,
    pub xml_document: bool,
    pub default: Option<(String, String)>,
}

pub fn alias_column_metadata<'a>(table: &'a Table, column: &Column) -> Option<&'a ColumnDefinition> {
    let metadata = table.sql_server.as_ref()?;
    let original = metadata.original_columns.iter().find(|saved|
        saved.id == column.id && saved.data_type == column.data_type && saved.length == column.length)?;
    metadata.columns.get(&original.name).filter(|definition| definition.alias_base_type.is_some())
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct IndexDefinition {
    pub name: String,
    pub kind: String,
    pub primary: bool,
    pub constraint: bool,
    pub unique: bool,
    pub columns: Vec<(String, bool)>,
    pub included: Vec<String>,
    pub filter: Option<String>,
    pub options: String,
    pub storage: String,
    pub disabled: bool,
    pub xml_parent: Option<String>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CheckDefinition {
    pub name: String,
    pub expression: String,
    pub disabled: bool,
    pub untrusted: bool,
    pub not_for_replication: bool,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ForeignKeyDefinition {
    pub name: String,
    pub delete_action: String,
    pub update_action: String,
    pub disabled: bool,
    pub untrusted: bool,
    pub not_for_replication: bool,
}

pub fn quote(name: &str) -> String {
    sql_server::quote(name)
}

pub fn literal(text: &str) -> String {
    format!("N'{}'", text.replace('\'', "''"))
}

pub fn current_column<'a>(table: &'a Table, original: &str) -> Result<&'a Column, String> {
    let metadata = table
        .sql_server
        .as_ref()
        .ok_or("Missing SQL Server table metadata.")?;
    let saved = metadata
        .original_columns
        .iter()
        .find(|column| column.name == original)
        .ok_or_else(|| format!("Missing imported column '{}.{original}'.", table.name))?;
    table
        .columns
        .iter()
        .find(|column| column.id == saved.id)
        .ok_or_else(|| {
            format!(
                "Imported constraint or index still references deleted column '{}.{original}'.",
                table.name
            )
        })
}

pub fn generate(schema: &Schema, quoting: IdentifierQuoting) -> Result<String, String> {
    generate_selected(schema, quoting, None)
}

pub fn generate_selected(schema: &Schema, quoting: IdentifierQuoting, table_id: Option<u64>) -> Result<String, String> {
    let quote = |name: &str| quoting.quote(name, Dbms::SqlServer);
    let table_name = |name: &str| sql_server::table_name(name, quoting);
    let model = Validated::new(schema, Dbms::SqlServer)?;
    let mut schemas = BTreeSet::new();
    let mut dependencies = Vec::new();
    let mut seen = BTreeSet::new();
    for table in schema.tables.iter().filter(|table| table_id.is_none_or(|id| table.id == id)) {
        let parts = super::table_name_parts(&table.name, Dbms::SqlServer)?;
        if parts.len() == 2 {
            schemas.insert(parts[0].to_owned());
        }
        if let Some(metadata) = &table.sql_server {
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
    if schema.tables.iter().filter(|table| table_id.is_none_or(|id| table.id == id)).any(|table| table.sql_server.is_none()) {
        statements.push("-- Tables without imported SQL Server metadata include only their stored modeled definitions; additional database-specific properties are not inferred.".into());
    }
    for table in schema.tables.iter().filter(|table| table_id.is_none_or(|id| table.id == id)) {
        let metadata = table.sql_server.as_ref();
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
                definition.push_str(&format!(" {}", quoting.format_type(&type_declaration(column, Dbms::SqlServer)?, Dbms::SqlServer)?));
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
            table_name(&table.name)?,
            definitions.join(",\n"),
            metadata.map_or("", |metadata| metadata.storage.as_str())
        ));
    }
    // Unique indexes must precede foreign keys that reference them.
    for table in schema.tables.iter().filter(|table| table_id.is_none_or(|id| table.id == id)) {
        if let Some(metadata) = &table.sql_server {
            for index in metadata
                .indexes
                .iter()
                .filter(|index| !index.primary && !index.constraint)
            {
                statements.push(super::index_script::statement(table, index, quoting)?);
            }
            for check in &metadata.checks {
                let target = table_name(&table.name)?;
                statements.push(format!(
                    "ALTER TABLE {target} WITH {} ADD CONSTRAINT {} CHECK {}({});",
                    if check.untrusted || check.disabled {
                        "NOCHECK"
                    } else {
                        "CHECK"
                    },
                    quote(&check.name),
                    if check.not_for_replication {
                        "NOT FOR REPLICATION "
                    } else {
                        ""
                    },
                    check.expression
                ));
                statements.push(format!(
                    "ALTER TABLE {target} {} CONSTRAINT {};",
                    if check.disabled { "NOCHECK" } else { "CHECK" },
                    quote(&check.name)
                ));
            }
        }
    }
    for group in model.foreign_keys.iter().filter(|group| table_id.is_none_or(|id| group[0].from_table == id)) {
        let (source, _, target, _) = model.resolve(group[0]);
        let extra = source.sql_server.as_ref().and_then(|metadata| {
            group[0]
                .foreign_key
                .as_ref()
                .and_then(|part| metadata.foreign_keys.get(&part.group))
        });
        let constraint = extra.map_or(String::new(), |extra| {
            format!("CONSTRAINT {} ", quote(&extra.name))
        });
        let mut actions = String::new();
        if let Some(extra) = extra {
            for (event, action) in [
                ("DELETE", &extra.delete_action),
                ("UPDATE", &extra.update_action),
            ] {
                if !action.is_empty() && action != "NO_ACTION" {
                    if !matches!(action.as_str(), "CASCADE" | "SET_NULL" | "SET_DEFAULT") {
                        return Err("Invalid foreign-key action metadata.".into());
                    }
                    actions.push_str(&format!(" ON {event} {}", action.replace('_', " ")));
                }
            }
            if extra.not_for_replication {
                actions.push_str(" NOT FOR REPLICATION");
            }
        }
        let target_name = table_name(&source.name)?;
        statements.push(format!("ALTER TABLE {target_name} WITH {} ADD {constraint}FOREIGN KEY ({}) REFERENCES {} ({}){actions};",
            if extra.is_some_and(|extra| extra.disabled || extra.untrusted) { "NOCHECK" } else { "CHECK" },
            group.iter().map(|link| quote(&model.resolve(link).1.name)).collect::<Vec<_>>().join(", "),
            table_name(&target.name)?,
            group.iter().map(|link| quote(&model.resolve(link).3.name)).collect::<Vec<_>>().join(", ")));
        if let Some(extra) = extra {
            statements.push(format!(
                "ALTER TABLE {target_name} {} CONSTRAINT {};",
                if extra.disabled { "NOCHECK" } else { "CHECK" },
                quote(&extra.name)
            ));
        }
    }
    for table in schema.tables.iter().filter(|table| table_id.is_none_or(|id| table.id == id)) {
        if let Some(metadata) = &table.sql_server {
            let target = table_name(&table.name)?;
            if metadata.fulltext.is_some() {
                statements.extend(super::fulltext_script::statements(table, quoting)?);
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

pub fn index_columns(table: &Table, index: &IndexDefinition, quoting: IdentifierQuoting) -> Result<String, String> {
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
                quoting.quote(&column.name, Dbms::SqlServer),
                if *descending { "DESC" } else { "ASC" }
            ))
        })
        .collect::<Result<Vec<_>, String>>()
        .map(|columns| columns.join(", "))
}
