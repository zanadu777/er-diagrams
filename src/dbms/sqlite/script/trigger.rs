use super::{columns_unchanged, metadata};
use crate::ddl::metadata::TriggerDefinition;
use crate::diagram::Table;

/// Stored trigger SQL, reproduced verbatim.
pub fn trigger_statement(table: &Table, trigger: &TriggerDefinition) -> Result<String, String> {
    let metadata = metadata(table)?;
    if metadata.original_name != table.name || !columns_unchanged(table, metadata) {
        return Err(format!(
            "'{}' has a renamed table or renamed/deleted columns. Update imported trigger SQL before scripting; it cannot be rewritten safely.",
            table.name
        ));
    }
    let sql = trigger
        .sql
        .as_ref()
        .filter(|sql| !sql.trim().is_empty())
        .ok_or_else(|| format!("The definition of trigger '{}' is missing.", trigger.name))?;
    Ok(format!(
        "{};",
        sql.trim_end().trim_end_matches(';').trim_end()
    ))
}
