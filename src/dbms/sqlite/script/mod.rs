//! SQLite scripts for physical models imported with native SQLite metadata.
//!
//! SQLite cannot add constraints to an existing table, so tables are always rebuilt as one
//! `CREATE TABLE` statement holding their keys, checks, defaults and foreign keys. Stored
//! index, trigger and virtual-table SQL is reproduced verbatim while the table and its columns
//! keep their imported names.

pub mod check;
pub mod default;
pub mod foreign_key;
pub mod index;
pub mod model;
pub mod object;
pub mod table;
pub mod trigger;
pub mod virtual_table;

use crate::dbms::sqlite::import::metadata::DIALECT;
use crate::ddl::metadata::TableDefinition;
use crate::diagram::{Table, models::Schema};
use std::borrow::Cow;

/// The schema with metadata imported from other database systems removed, so it is
/// scripted from its modeled definition instead of foreign native properties.
pub fn native(schema: &Schema) -> Cow<'_, Schema> {
    if schema.tables.iter().all(|table| {
        table.native.as_ref().is_none_or(|metadata| {
            matches!(metadata.dialect.as_str(), DIALECT | "turso" | "libsql")
        })
    }) {
        return Cow::Borrowed(schema);
    }
    let mut schema = schema.clone();
    for table in &mut schema.tables {
        if table
            .native
            .as_ref()
            .is_some_and(|metadata| {
                !matches!(metadata.dialect.as_str(), DIALECT | "turso" | "libsql")
            })
        {
            table.native = None;
        }
    }
    Cow::Owned(schema)
}

fn metadata(table: &Table) -> Result<&TableDefinition, String> {
    table.native.as_ref().ok_or_else(|| {
        format!(
            "Imported SQLite metadata for '{}' is missing; refresh the database.",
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
