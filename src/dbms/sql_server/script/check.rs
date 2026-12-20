use crate::dbms::sql_server::SQL_SERVER;
use crate::ddl::{identifier_quoting::IdentifierQuoting, metadata::CheckDefinition};
use crate::diagram::Table;

pub fn statements(
    table: &Table,
    check: &CheckDefinition,
    quoting: IdentifierQuoting,
) -> Result<Vec<String>, String> {
    if check.expression.trim().is_empty() {
        return Err(format!(
            "The definition of check constraint '{}' is missing; refresh with VIEW DEFINITION permission.",
            check.name
        ));
    }
    let metadata = table
        .native
        .as_ref()
        .ok_or("Imported SQL Server check metadata is missing.")?;
    if metadata.original_columns.iter().any(|saved| {
        !table
            .columns
            .iter()
            .any(|column| column.id == saved.id && column.name == saved.name)
    }) {
        return Err(format!(
            "'{}' has renamed/deleted columns. Update imported check expressions before scripting; they cannot be rewritten safely.",
            table.name
        ));
    }
    let target = crate::dbms::sql_server::dialect::table_name(table, quoting)?;
    let name = quoting.quote(&check.name, SQL_SERVER);
    Ok(vec![
        format!(
            "ALTER TABLE {target} WITH {} ADD CONSTRAINT {name} CHECK {}({});",
            if check.untrusted || check.disabled {
                "NOCHECK"
            } else {
                "CHECK"
            },
            if check.not_for_replication {
                "NOT FOR REPLICATION "
            } else {
                ""
            },
            check.expression
        ),
        format!(
            "ALTER TABLE {target} {} CONSTRAINT {name};",
            if check.disabled { "NOCHECK" } else { "CHECK" }
        ),
    ])
}
