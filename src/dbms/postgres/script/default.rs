use super::metadata;
use crate::dbms::postgres::POSTGRES;
use crate::dbms::postgres::dialect::table_name;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::metadata::current_column;
use crate::diagram::Table;

pub fn default_statement(
    table: &Table,
    original: &str,
    expression: &str,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if expression.trim().is_empty() {
        return Err(format!(
            "The default expression of '{}.{original}' is missing.",
            table.name
        ));
    }
    let column = current_column(table, original)?;
    if metadata(table)?
        .columns
        .get(original)
        .is_some_and(|extra| extra.computed.is_some() || extra.identity.is_some())
    {
        return Err(format!(
            "Column '{}.{}' is generated or an identity column.",
            table.name, column.name
        ));
    }
    Ok(format!(
        "ALTER TABLE {} ALTER COLUMN {} SET DEFAULT {expression};",
        table_name(table, quoting)?,
        quoting.quote(&column.name, POSTGRES)
    ))
}
