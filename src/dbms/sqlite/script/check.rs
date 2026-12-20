use crate::dbms::sqlite::SQLITE;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::metadata::CheckDefinition;

/// Optional `CONSTRAINT name` prefix; names SQLite generated are left out.
pub(super) fn constraint_name(name: &str, unnamed: bool, quoting: IdentifierQuoting) -> String {
    if unnamed {
        String::new()
    } else {
        format!("CONSTRAINT {} ", quoting.quote(name, SQLITE))
    }
}

/// The table-level `CHECK` clause of an imported check constraint.
pub fn check_clause(check: &CheckDefinition, quoting: IdentifierQuoting) -> Result<String, String> {
    if check.expression.trim().is_empty() {
        return Err(format!(
            "The definition of check constraint '{}' is missing.",
            check.name
        ));
    }
    Ok(format!(
        "{}CHECK ({})",
        constraint_name(&check.name, check.unnamed, quoting),
        check.expression
    ))
}
