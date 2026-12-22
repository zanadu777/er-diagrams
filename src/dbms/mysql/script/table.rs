use crate::dbms::Dialect;
use crate::ddl::{Validated, identifier_quoting::IdentifierQuoting};
use crate::diagram::models::Schema;

pub fn generate(
    schema: &Schema,
    quoting: IdentifierQuoting,
    dialect: &dyn Dialect,
    selected: Option<u64>,
) -> Result<String, String> {
    let mut tables = schema
        .tables
        .iter()
        .filter(|table| selected.is_none_or(|id| table.id == id))
        .collect::<Vec<_>>();
    if selected.is_some_and(|id| {
        tables.iter().any(|table| {
            table.id == id
                && table
                    .native
                    .as_ref()
                    .is_some_and(|metadata| metadata.original_schema.is_some())
        })
    }) {
        return Err(
            "Referenced tables from another database cannot be recreated by this script.".into(),
        );
    }
    if selected.is_none() {
        tables.retain(|table| {
            !table
                .native
                .as_ref()
                .is_some_and(|metadata| metadata.original_schema.is_some())
        });
    }
    if tables.is_empty() {
        return Err(if selected.is_some() {
            "The selected table no longer exists.".into()
        } else {
            "No local tables are available to script.".into()
        });
    }
    if tables.iter().any(|table| table.native.is_some()) {
        if schema.refresh_baseline.as_deref() != Some(schema.definition_key(true).as_str()) {
            return Err("Imported MySQL/MariaDB tables have been edited; their stored definitions cannot be rewritten safely yet.".into());
        }
        let mut pending = tables;
        let mut ordered = Vec::new();
        while !pending.is_empty() {
            let next = pending.iter().position(|table| {
                !schema.relationships.iter().any(|link| {
                    link.from_table == table.id
                        && link.to_table != table.id
                        && pending.iter().any(|other| other.id == link.to_table)
                })
            });
            let index = next.ok_or("These tables have circular foreign keys; their stored definitions cannot be ordered safely.")?;
            let table = pending.remove(index);
            let metadata = table
                .native
                .as_ref()
                .filter(|metadata| metadata.dialect == "mysql")
                .ok_or_else(|| format!("Missing MySQL/MariaDB metadata for '{}'.", table.name))?;
            let sql = metadata
                .definition
                .as_deref()
                .filter(|sql| !sql.trim().is_empty())
                .ok_or_else(|| format!("Missing CREATE TABLE definition for '{}'.", table.name))?;
            ordered.push(format!("{};", sql.trim_end().trim_end_matches(';')));
        }
        return Ok(format!(
            "-- Imported table definitions; review server-specific options and referenced databases before running.\n\n{}",
            ordered.join("\n\n")
        ));
    }
    let model = Validated::new(schema, dialect)?;
    super::model::generate(&model, quoting, dialect, selected)
}
