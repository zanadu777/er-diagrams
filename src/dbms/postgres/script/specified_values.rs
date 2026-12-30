use crate::dbms::postgres::{POSTGRES, dialect::table_name};
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::diagram::models::Schema;
use std::collections::HashSet;

pub fn append(
    mut ddl: String,
    schema: &Schema,
    selected: Option<u64>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let mut remaining = schema
        .tables
        .iter()
        .filter(|table| {
            selected.is_none_or(|id| table.id == id)
                && table.specified_values
                && !table.lookup_rows.is_empty()
        })
        .collect::<Vec<_>>();
    if remaining.is_empty() {
        return Ok(ddl);
    }
    let header = super::table::TABLE_HEADER;
    ddl = ddl.replacen(header, "-- Table definitions, dependencies, and specified lookup values; no database creation or unrelated programmable objects.", 1);
    let mut completed = HashSet::new();
    let mut statements = Vec::new();
    while !remaining.is_empty() {
        let index = remaining.iter().position(|table| {
            !schema.relationships.iter().any(|link| {
                link.from_table == table.id && link.to_table != table.id
                    && remaining.iter().any(|target| target.id == link.to_table)
                    && !completed.contains(&link.to_table)
            })
        }).ok_or("Cannot script specified lookup values: lookup tables have cyclic foreign-key dependencies.")?;
        let table = remaining.remove(index);
        if !table.is_lookup {
            return Err(format!(
                "Specified values are enabled on non-lookup table '{}'.",
                table.qualified_name()
            ));
        }
        if table.columns.is_empty()
            || table
                .lookup_rows
                .iter()
                .any(|row| row.len() != table.columns.len())
        {
            return Err(format!(
                "Specified rows in '{}' do not match its columns.",
                table.qualified_name()
            ));
        }
        for column in &table.columns {
            let extra = table.native.as_ref().and_then(|native| {
                native
                    .original_columns
                    .iter()
                    .find(|saved| saved.id == column.id)
                    .and_then(|saved| native.columns.get(&saved.name))
            });
            let serial = matches!(
                column.data_type.trim().to_ascii_lowercase().as_str(),
                "serial" | "serial2" | "serial4" | "serial8" | "smallserial" | "bigserial"
            );
            if serial
                || extra.is_some_and(|extra| {
                    extra.computed.is_some()
                        || extra.default.as_ref().is_some_and(|(_, expression)| {
                            expression
                                .to_ascii_lowercase()
                                .split_whitespace()
                                .collect::<String>()
                                .contains("nextval(")
                        })
                })
            {
                return Err(format!(
                    "Cannot script specified values for '{}.{}': generated and sequence-backed columns are not supported.",
                    table.qualified_name(),
                    column.name
                ));
            }
        }
        let columns = table
            .columns
            .iter()
            .filter(|column| !table.column_is_identity(column) && !table.row_version_columns.contains(&column.id))
            .map(|column| quoting.quote(&column.name, POSTGRES))
            .collect::<Vec<_>>()
            .join(", ");
        let target = table_name(table, quoting)?;
        for (index, row) in table.lookup_rows.iter().enumerate() {
            let mut values = Vec::new();
            for (column, value) in table.columns.iter().zip(row) {
                if table.row_version_columns.contains(&column.id) && value.is_some() {
                    return Err(format!("Cannot script a specified value for generated row version '{}.{}'.", table.qualified_name(), column.name));
                }
                if table.column_is_identity(column) || table.row_version_columns.contains(&column.id) {
                    continue;
                }
                match value {
                    None if !column.nullable || column.primary_key => {
                        return Err(format!(
                            "Specified row {} in '{}' has NULL for required column '{}'.",
                            index + 1,
                            table.qualified_name(),
                            column.name
                        ));
                    }
                    None => values.push("NULL".to_owned()),
                    Some(value) if value.contains('\0') => {
                        return Err(format!(
                            "Specified row {} in '{}' contains a NUL character in column '{}', which PostgreSQL text values cannot contain.",
                            index + 1,
                            table.qualified_name(),
                            column.name
                        ));
                    }
                    Some(value) => values.push(format!(
                        "E'{}'",
                        value.replace('\\', "\\\\").replace('\'', "''")
                    )),
                }
            }
            if values.is_empty() {
                statements.push(format!("INSERT INTO {target} DEFAULT VALUES;"));
            } else {
                statements.push(format!(
                    "INSERT INTO {target} ({columns}) VALUES ({});",
                    values.join(", ")
                ));
            }
        }
        completed.insert(table.id);
    }
    ddl.push_str("\n\n-- Specified lookup values\n");
    ddl.push_str(&statements.join("\n"));
    Ok(ddl)
}
