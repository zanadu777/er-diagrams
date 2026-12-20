//! PostgreSQL scripts for physical models imported with native PostgreSQL metadata.
//!
//! Imported metadata is stored in the shared `TableDefinition` structures used for SQL Server.
//! Stored server definitions are reproduced verbatim while the table and its columns keep their
//! imported names; otherwise statements are rebuilt from the edited model when that is safe.

pub mod catalog;
pub mod check;
pub mod default;
pub mod foreign_key;
pub mod function;
pub mod index;
pub mod model;
pub mod object;
pub mod procedure;
pub mod sequence;
pub mod table;
pub mod trigger;
pub mod view;
mod view_acl;

use crate::dbms::postgres::POSTGRES;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::metadata::TableDefinition;
use crate::diagram::Table;

pub fn literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn two_part(schema: &str, name: &str, quoting: IdentifierQuoting) -> String {
    format!(
        "{}.{}",
        quoting.quote(schema, POSTGRES),
        quoting.quote(name, POSTGRES)
    )
}

fn schema_prefix(schema: &str, quoting: IdentifierQuoting) -> String {
    if schema == "public" {
        String::new()
    } else {
        format!(
            "CREATE SCHEMA IF NOT EXISTS {};\n",
            quoting.quote(schema, POSTGRES)
        )
    }
}

fn metadata(table: &Table) -> Result<&TableDefinition, String> {
    table.native.as_ref().ok_or_else(|| {
        format!(
            "Imported PostgreSQL metadata for '{}' is missing; refresh the database.",
            table.name
        )
    })
}

/// Every imported column still exists with its imported name.
pub fn columns_unchanged(table: &Table, metadata: &TableDefinition) -> bool {
    metadata.original_columns.iter().all(|saved| {
        table
            .columns
            .iter()
            .any(|column| column.id == saved.id && column.name == saved.name)
    })
}

fn renamed_columns_error(table: &Table, what: &str) -> String {
    format!(
        "'{}' has renamed/deleted columns. Update imported {what} before scripting; stored PostgreSQL SQL cannot be rewritten safely.",
        table.name
    )
}

fn primary_ids(table: &Table, metadata: Option<&TableDefinition>) -> (Vec<u64>, Vec<u64>) {
    let current = table
        .columns
        .iter()
        .filter(|column| column.primary_key)
        .map(|column| column.id)
        .collect();
    let saved = metadata
        .map(|metadata| {
            metadata
                .original_columns
                .iter()
                .filter(|column| column.primary_key)
                .map(|column| column.id)
                .collect()
        })
        .unwrap_or_default();
    (current, saved)
}

fn routine(
    schema: &str,
    name: &str,
    label: &str,
    sql: Option<&String>,
    unsupported: &[String],
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let qualified = format!("{schema}.{name}");
    if schema.trim().is_empty() || name.trim().is_empty() {
        return Err(format!("Imported {label} name is missing."));
    }
    if !unsupported.is_empty() {
        return Err(format!(
            "Cannot faithfully script {label} '{qualified}': {}.",
            unsupported.join("; ")
        ));
    }
    let sql = sql
        .filter(|sql| !sql.trim().is_empty())
        .ok_or_else(|| format!("The definition of {label} '{qualified}' is unavailable."))?;
    Ok(format!(
        "{}{};",
        schema_prefix(schema, quoting),
        sql.trim_end().trim_end_matches(';').trim_end()
    ))
}
