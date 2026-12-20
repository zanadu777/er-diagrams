use super::check::{check_clause, constraint_name};
use super::default::default_clause;
use super::foreign_key::foreign_key_clause;
use super::index::{index_statement, key_clause};
use super::virtual_table::virtual_table_statement;
use super::{columns_unchanged, primary_ids};
use crate::dbms::sqlite::SQLITE;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::metadata::current_column;
use crate::ddl::{Validated, type_declaration};
use crate::diagram::{Table, models::Schema};

pub const TABLE_HEADER: &str =
    "-- Table definitions and their indexes only; no data, views or triggers.";

pub fn generate_selected(
    schema: &Schema,
    quoting: IdentifierQuoting,
    table_id: Option<u64>,
) -> Result<String, String> {
    let model = Validated::new(schema, SQLITE)?;
    let tables = schema
        .tables
        .iter()
        .filter(|table| table_id.is_none_or(|id| table.id == id))
        .collect::<Vec<_>>();
    if tables.iter().all(|table| table.native.is_none()) {
        return super::model::generate_selected(&model, quoting, table_id);
    }
    let mut statements = vec![TABLE_HEADER.to_owned()];
    if tables.iter().any(|table| table.native.is_none()) {
        statements.push("-- Tables without imported SQLite metadata include only their stored modeled definitions; additional database-specific properties are not inferred.".into());
    }
    for table in tables {
        statements.push(create_table(&model, table, quoting)?);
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
    Ok(statements.join("\n\n"))
}

/// The table's `CREATE TABLE` statement, rebuilt from the model and its imported metadata.
pub fn create_table(
    model: &Validated<'_>,
    table: &Table,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let quote = |name: &str| quoting.quote(name, SQLITE);
    let metadata = table.native.as_ref();
    if let Some(metadata) = metadata {
        if !metadata.unsupported.is_empty() {
            return Err(format!(
                "Cannot faithfully script '{}': {}.",
                table.name,
                metadata.unsupported.join("; ")
            ));
        }
        if let Some(sql) = &metadata.definition {
            return virtual_table_statement(table, metadata, sql);
        }
        let expressions = metadata
            .columns
            .values()
            .any(|column| column.computed.is_some())
            || !metadata.checks.is_empty()
            || metadata.indexes.iter().any(|index| index.filter.is_some());
        if expressions && !columns_unchanged(table, metadata) {
            return Err(format!(
                "'{}' has imported SQL expressions and renamed/deleted columns. Update those expressions before scripting; this editor cannot rewrite them safely yet.",
                table.name
            ));
        }
    }
    let (primary, saved_primary) = primary_ids(table, metadata);
    let unchanged_primary = primary == saved_primary;
    let primary_index = metadata
        .and_then(|metadata| metadata.indexes.iter().find(|index| index.primary))
        .filter(|_| unchanged_primary);
    let mut has_primary = false;
    let mut definitions = Vec::new();
    for column in &table.columns {
        let saved = metadata.and_then(|metadata| {
            metadata
                .original_columns
                .iter()
                .find(|saved| saved.id == column.id)
        });
        let extra = saved.and_then(|saved| metadata?.columns.get(&saved.name));
        let mut definition = format!(
            "    {} {}",
            quote(&column.name),
            type_declaration(column, SQLITE)?
        );
        if extra.is_some_and(|extra| extra.identity.is_some()) {
            if primary != [column.id]
                || !column.data_type.trim().eq_ignore_ascii_case("INTEGER")
                || column.length.is_some()
            {
                return Err(format!(
                    "AUTOINCREMENT column '{}.{}' must remain the only primary-key column with type INTEGER.",
                    table.name, column.name
                ));
            }
            let name = primary_index.map_or(String::new(), |index| {
                constraint_name(&index.name, index.unnamed, quoting)
            });
            definition.push_str(&format!(" {name}PRIMARY KEY AUTOINCREMENT"));
            has_primary = true;
        }
        if let Some(expression) = extra.and_then(|extra| extra.computed.as_ref()) {
            if !column.nullable {
                definition.push_str(" NOT NULL");
            }
            definition.push_str(&format!(
                " GENERATED ALWAYS AS ({expression}) {}",
                if extra.is_some_and(|extra| extra.persisted) {
                    "STORED"
                } else {
                    "VIRTUAL"
                }
            ));
        } else {
            if !(column.primary_key
                && !column.nullable
                && extra.is_some_and(|extra| extra.nullable_key))
            {
                definition.push_str(if column.nullable {
                    " NULL"
                } else {
                    " NOT NULL"
                });
            }
            if let Some((_, value)) = extra.and_then(|extra| extra.default.as_ref()) {
                definition.push_str(&format!(" {}", default_clause(value)?));
            }
        }
        if let Some(collation) = extra.and_then(|extra| extra.collation.as_ref()) {
            definition.push_str(&format!(" COLLATE {collation}"));
        }
        definitions.push(definition);
    }
    if !has_primary && !primary.is_empty() {
        definitions.push(match primary_index {
            Some(index) => format!("    {}", key_clause(table, index, quoting)?),
            None => format!(
                "    PRIMARY KEY ({})",
                table
                    .columns
                    .iter()
                    .filter(|column| column.primary_key)
                    .map(|column| quote(&column.name))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        });
    }
    if let Some(metadata) = metadata {
        for index in metadata
            .indexes
            .iter()
            .filter(|index| index.constraint && !index.primary)
        {
            definitions.push(format!("    {}", key_clause(table, index, quoting)?));
        }
    }
    if let Some(keys) = model.unique_keys.get(&table.id) {
        for key in keys {
            let represented = metadata.is_some_and(|metadata| {
                metadata.indexes.iter().any(|index| {
                    if !index.unique
                        || index.primary
                        || index.filter.is_some()
                        || index.columns.iter().any(|(name, _)| name.is_empty())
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
            }) || {
                let mut required = key.clone();
                let mut current = primary.clone();
                required.sort_unstable();
                current.sort_unstable();
                required == current
            };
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
            definitions.push(format!("    {}", check_clause(check, quoting)?));
        }
    }
    for group in model
        .foreign_keys
        .iter()
        .filter(|group| group[0].from_table == table.id)
    {
        let extra = metadata.and_then(|metadata| {
            group[0]
                .foreign_key
                .as_ref()
                .and_then(|part| metadata.foreign_keys.get(&part.group))
        });
        definitions.push(format!(
            "    {}",
            foreign_key_clause(model, group, extra, quoting)?
        ));
    }
    let storage = metadata.map_or("", |metadata| metadata.storage.as_str());
    Ok(format!(
        "CREATE TABLE {} (\n{}\n){}{storage};",
        quote(&table.name),
        definitions.join(",\n"),
        if storage.is_empty() { "" } else { " " }
    ))
}
