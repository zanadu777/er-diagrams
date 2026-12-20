use crate::dbms::sqlite::import::metadata::parse::literal_default;

/// The column `DEFAULT` clause. SQLite requires parentheses around non-literal expressions.
pub fn default_clause(value: &str) -> Result<String, String> {
    if value.trim().is_empty() {
        return Err("A default expression is missing.".into());
    }
    Ok(if literal_default(value) {
        format!("DEFAULT {value}")
    } else {
        format!("DEFAULT ({value})")
    })
}
