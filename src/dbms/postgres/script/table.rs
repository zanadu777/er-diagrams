use super::check::{check_clause, check_statement};
use super::foreign_key::foreign_key_statement;
use super::index::{index_statement, key_body};
use super::sequence::{sequence_create, sequence_owner};
use super::{columns_unchanged, primary_ids};
use crate::dbms::postgres::POSTGRES;
use crate::dbms::postgres::dialect::{structured_table_name, table_name};
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::metadata::current_column;
use crate::ddl::{Validated, type_declaration};
use crate::diagram::models::Schema;
use std::collections::BTreeSet;

pub const TABLE_HEADER: &str = "-- Table definitions and dependencies only; no database creation, data, or unrelated programmable objects.";

fn character_type(data_type: &str) -> bool {
    let lower = data_type.trim().to_ascii_lowercase();
    [
        "character",
        "char",
        "varchar",
        "text",
        "bpchar",
        "citext",
        "name",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix))
}

pub fn generate_selected(
    schema: &Schema,
    quoting: IdentifierQuoting,
    table_id: Option<u64>,
) -> Result<String, String> {
    let model = Validated::new(schema, POSTGRES)?;
    let tables = schema
        .tables
        .iter()
        .filter(|table| table_id.is_none_or(|id| table.id == id))
        .collect::<Vec<_>>();
    if tables.iter().all(|table| table.native.is_none()) {
        return super::model::generate_selected(&model, quoting, table_id);
    }
    let quote = |name: &str| quoting.quote(name, POSTGRES);
    let mut schemas = BTreeSet::new();
    let mut dependencies: Vec<String> = Vec::new();
    for table in &tables {
        if let Some(name) = &table.schema_name {
            schemas.insert(name.clone());
        }
        let Some(metadata) = &table.native else {
            continue;
        };
        if !metadata.unsupported.is_empty() {
            return Err(format!(
                "Cannot faithfully script '{}': {}.",
                table.name,
                metadata.unsupported.join("; ")
            ));
        }
        let expressions = metadata
            .columns
            .values()
            .any(|column| column.computed.is_some())
            || !metadata.checks.is_empty()
            || !metadata.storage.is_empty()
            || metadata.indexes.iter().any(|index| index.filter.is_some());
        if expressions && !columns_unchanged(table, metadata) {
            return Err(format!(
                "'{}' has imported SQL expressions and renamed/deleted columns. Update those expressions before scripting; this editor cannot rewrite them safely yet.",
                table.name
            ));
        }
        for partition in &metadata.partitions {
            structured_table_name(&partition.identity, quoting)?;
            if let Some(name) = &partition.identity.schema_name {
                schemas.insert(name.clone());
            }
            if let Some(parent) = &partition.parent {
                structured_table_name(parent, quoting)?;
                if let Some(name) = &parent.schema_name {
                    schemas.insert(name.clone());
                }
            }
        }
        for dependency in &metadata.dependencies {
            if !dependencies.contains(dependency) {
                dependencies.push(dependency.clone());
            }
        }
    }
    schemas.remove("public");
    let mut statements = vec![TABLE_HEADER.to_owned()];
    for name in schemas {
        statements.push(format!("CREATE SCHEMA IF NOT EXISTS {};", quote(&name)));
    }
    statements.extend(dependencies);
    if tables.iter().any(|table| table.native.is_none()) {
        statements.push("-- Tables without imported PostgreSQL metadata include only their stored modeled definitions; additional database-specific properties are not inferred.".into());
    }
    let owned = schema
        .sequences
        .iter()
        .filter(|sequence| {
            sequence.owned_by.as_ref().is_some_and(|owner| {
                tables.iter().any(|table| {
                    table
                        .native
                        .as_ref()
                        .is_some_and(|metadata| metadata.original_schema == owner.table.schema_name
                            && metadata.original_name == owner.table.name)
                })
            })
        })
        .collect::<Vec<_>>();
    for sequence in &owned {
        statements.push(sequence_create(sequence, quoting)?);
    }
    let mut after = Vec::new();
    for table in &tables {
        let metadata = table.native.as_ref();
        let target = table_name(table, quoting)?;
        let mut definitions = Vec::new();
        for column in &table.columns {
            let identity = super::identity_clause(table, column)?;
            let saved = metadata.and_then(|metadata| {
                metadata
                    .original_columns
                    .iter()
                    .find(|saved| saved.id == column.id)
            });
            let extra = saved.and_then(|saved| metadata?.columns.get(&saved.name));
            let type_changed = saved.is_some_and(|saved| {
                saved.data_type != column.data_type || saved.length != column.length
            });
            let mut definition = format!(
                "    {} {}",
                quote(&column.name),
                quoting.format_type(&type_declaration(column, POSTGRES)?, POSTGRES)?
            );
            if let Some(collation) = extra.and_then(|extra| extra.collation.as_ref()) {
                if type_changed && !character_type(&column.data_type) {
                    return Err(format!(
                        "Column '{}.{}' has an imported collation; changing it to a non-character type requires updating that metadata.",
                        table.name, column.name
                    ));
                }
                definition.push_str(&format!(" COLLATE {collation}"));
            }
            if let Some(expression) = extra.and_then(|extra| extra.computed.as_ref()) {
                if type_changed {
                    return Err(format!(
                        "Generated column '{}.{}' cannot change type independently of its expression.",
                        table.name, column.name
                    ));
                }
                definition.push_str(&format!(
                    " GENERATED ALWAYS AS ({expression}) {}",
                    if extra.is_some_and(|extra| extra.persisted) {
                        "STORED"
                    } else {
                        "VIRTUAL"
                    }
                ));
                if !column.nullable {
                    definition.push_str(" NOT NULL");
                }
            } else {
                definition.push_str(if column.nullable {
                    " NULL"
                } else {
                    " NOT NULL"
                });
                if let Some(identity) = identity {
                    if type_changed || column.nullable {
                        return Err(format!(
                            "Identity column '{}.{}' has incompatible edits.",
                            table.name, column.name
                        ));
                    }
                    definition.push_str(&format!(" {identity}"));
                } else if let Some((_, expression)) = extra.and_then(|extra| extra.default.as_ref())
                {
                    definition.push_str(&format!(" DEFAULT {expression}"));
                }
            }
            definitions.push(definition);
        }
        let (primary, saved_primary) = primary_ids(table, metadata);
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
                has_primary |= index.primary;
                definitions.push(format!(
                    "    CONSTRAINT {} {}",
                    quote(&index.name),
                    key_body(table, index, quoting)?
                ));
            }
        }
        if !has_primary && !primary.is_empty() {
            let name = metadata
                .and_then(|metadata| metadata.indexes.iter().find(|index| index.primary))
                .map_or(String::new(), |index| {
                    format!("CONSTRAINT {} ", quote(&index.name))
                });
            definitions.push(format!(
                "    {name}PRIMARY KEY ({})",
                table
                    .columns
                    .iter()
                    .filter(|column| column.primary_key)
                    .map(|column| quote(&column.name))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if let Some(keys) = model.unique_keys.get(&table.id) {
            for key in keys {
                let represented = metadata.is_some_and(|metadata| {
                    metadata.indexes.iter().any(|index| {
                        if !index.unique
                            || index.filter.is_some()
                            || index.columns.iter().any(|(name, _)| name.is_empty())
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
        if let Some(metadata) = metadata {
            for check in &metadata.checks {
                if check.untrusted {
                    after.push(check_statement(table, check, quoting)?);
                } else {
                    definitions.push(format!(
                        "    CONSTRAINT {} {}",
                        quote(&check.name),
                        check_clause(check)?
                    ));
                }
            }
        }
        statements.push(format!(
            "CREATE TABLE {target} (\n{}\n){};",
            definitions.join(",\n"),
            metadata.map_or("", |metadata| metadata.storage.as_str())
        ));
        if let Some(metadata) = metadata {
            for partition in &metadata.partitions {
                let parent = match &partition.parent {
                    Some(parent) => structured_table_name(parent, quoting)?,
                    None => target.clone(),
                };
                statements.push(format!(
                    "CREATE TABLE {} PARTITION OF {parent} {}{};",
                    structured_table_name(&partition.identity, quoting)?,
                    partition.bound,
                    partition
                        .key
                        .as_ref()
                        .map_or(String::new(), |key| format!(" PARTITION BY {key}"))
                ));
            }
        }
    }
    statements.extend(after);
    for table in &tables {
        if let Some(metadata) = &table.native {
            for index in metadata
                .indexes
                .iter()
                .filter(|index| !index.primary && !index.constraint)
            {
                statements.push(index_statement(table, index, quoting)?);
            }
        }
    }
    for sequence in owned {
        if let Some(owner) = sequence_owner(schema, sequence, quoting)? {
            statements.push(owner);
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
        statements.push(foreign_key_statement(&model, group, extra, quoting)?);
    }
    for table in &tables {
        let Some(metadata) = &table.native else {
            continue;
        };
        let local = metadata
            .partitions
            .iter()
            .flat_map(|partition| &partition.statements)
            .collect::<Vec<_>>();
        if local.is_empty() {
            continue;
        }
        if metadata.original_name != table.name || metadata.original_schema != table.schema_name || !columns_unchanged(table, metadata) {
            return Err(format!(
                "'{}' has partition-level indexes, constraints or triggers and a renamed table or renamed/deleted columns; they cannot be rewritten safely.",
                table.name
            ));
        }
        statements.extend(
            local
                .into_iter()
                .map(|statement| format!("{};", statement.trim_end().trim_end_matches(';'))),
        );
    }
    Ok(statements.join("\n\n"))
}
