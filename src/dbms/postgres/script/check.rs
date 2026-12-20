use super::{columns_unchanged, metadata, renamed_columns_error};
use crate::dbms::postgres::POSTGRES;
use crate::dbms::postgres::dialect::table_name;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::metadata::CheckDefinition;
use crate::diagram::Table;

pub(super) fn check_clause(check: &CheckDefinition) -> Result<String, String> {
    if check.expression.trim().is_empty() {
        return Err(format!(
            "The definition of check constraint '{}' is missing.",
            check.name
        ));
    }
    Ok(format!(
        "CHECK ({}){}",
        check.expression,
        if check.no_inherit { " NO INHERIT" } else { "" }
    ))
}

pub fn check_statement(
    table: &Table,
    check: &CheckDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if !columns_unchanged(table, metadata(table)?) {
        return Err(renamed_columns_error(table, "check expressions"));
    }
    Ok(format!(
        "ALTER TABLE {} ADD CONSTRAINT {} {}{};",
        table_name(table, quoting)?,
        quoting.quote(&check.name, POSTGRES),
        check_clause(check)?,
        if check.untrusted { " NOT VALID" } else { "" }
    ))
}
