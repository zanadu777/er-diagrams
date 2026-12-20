use super::check::constraint_name;
use super::{columns_unchanged, metadata};
use crate::dbms::sqlite::SQLITE;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::metadata::{IndexDefinition, current_column};
use crate::diagram::Table;

/// The table-level `PRIMARY KEY` or `UNIQUE` clause of an imported key constraint.
pub fn key_clause(
    table: &Table,
    index: &IndexDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if index.custom {
        return Err(format!(
            "The constraint '{}' on '{}' uses collations or expressions that cannot be rebuilt.",
            index.name, table.name
        ));
    }
    let columns = index
        .columns
        .iter()
        .map(|(name, descending)| {
            current_column(table, name).map(|column| {
                format!(
                    "{}{}",
                    quoting.quote(&column.name, SQLITE),
                    if *descending { " DESC" } else { "" }
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()?
        .join(", ");
    Ok(format!(
        "{}{} ({columns})",
        constraint_name(&index.name, index.unnamed, quoting),
        if index.primary {
            "PRIMARY KEY"
        } else {
            "UNIQUE"
        }
    ))
}

/// `CREATE INDEX` for an imported index that is not a table constraint.
pub fn index_statement(
    table: &Table,
    index: &IndexDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if index.primary || index.constraint {
        return Err(format!(
            "'{}' is a constraint declared inside CREATE TABLE '{}'.",
            index.name, table.name
        ));
    }
    let metadata = metadata(table)?;
    let unchanged = columns_unchanged(table, metadata);
    if unchanged && metadata.original_name == table.name {
        if let Some(definition) = &index.definition {
            return Ok(format!(
                "{};",
                definition.trim_end().trim_end_matches(';').trim_end()
            ));
        }
    }
    if index.custom {
        return Err(format!(
            "Index '{}' on '{}' uses expressions or collations that cannot be rewritten after renaming the table or its columns.",
            index.name, table.name
        ));
    }
    if index.filter.is_some() && !unchanged {
        return Err(format!(
            "Partial index '{}' references renamed/deleted columns of '{}'; update its predicate before scripting.",
            index.name, table.name
        ));
    }
    let columns = index
        .columns
        .iter()
        .map(|(name, descending)| {
            current_column(table, name).map(|column| {
                format!(
                    "{}{}",
                    quoting.quote(&column.name, SQLITE),
                    if *descending { " DESC" } else { "" }
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if columns.is_empty() {
        return Err(format!(
            "Index '{}' on '{}' has no columns.",
            index.name, table.name
        ));
    }
    Ok(format!(
        "CREATE {}INDEX {} ON {} ({}){};",
        if index.unique { "UNIQUE " } else { "" },
        quoting.quote(&index.name, SQLITE),
        quoting.quote(&table.name, SQLITE),
        columns.join(", "),
        index
            .filter
            .as_ref()
            .map_or(String::new(), |filter| format!(" WHERE {filter}"))
    ))
}
