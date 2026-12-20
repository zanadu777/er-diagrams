use crate::dbms::sql_server::SQL_SERVER;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::diagram::Table;

pub fn statement(
    table: &Table,
    original: &str,
    name: &str,
    expression: &str,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if expression.trim().is_empty() {
        return Err(format!(
            "The definition of default constraint '{name}' is missing; refresh with VIEW DEFINITION permission."
        ));
    }
    let column = crate::ddl::metadata::current_column(table, original)?;
    let metadata = table
        .native
        .as_ref()
        .ok_or("Imported SQL Server default metadata is missing.")?;
    if metadata.original_columns.iter().any(|saved| {
        !table
            .columns
            .iter()
            .any(|current| current.id == saved.id && current.name == saved.name)
    }) {
        return Err(format!(
            "'{}' has renamed/deleted columns. Update imported default expressions before scripting; they cannot be rewritten safely.",
            table.name
        ));
    }
    if metadata
        .columns
        .get(original)
        .is_some_and(|extra| extra.computed.is_some() || extra.identity.is_some())
    {
        return Err(format!(
            "Default constraint '{name}' targets a computed or identity column."
        ));
    }
    Ok(format!(
        "ALTER TABLE {} ADD CONSTRAINT {} DEFAULT {expression} FOR {};",
        crate::dbms::sql_server::dialect::table_name(table, quoting)?,
        quoting.quote(name, SQL_SERVER),
        quoting.quote(&column.name, SQL_SERVER)
    ))
}
