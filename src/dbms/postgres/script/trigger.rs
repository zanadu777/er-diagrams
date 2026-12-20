use super::{columns_unchanged, metadata};
use crate::dbms::postgres::POSTGRES;
use crate::dbms::postgres::dialect::table_name;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::metadata::TriggerDefinition;
use crate::diagram::Table;

pub fn trigger_statements(
    table: &Table,
    trigger: &TriggerDefinition,
    quoting: IdentifierQuoting,
) -> Result<Vec<String>, String> {
    let metadata = metadata(table)?;
    if metadata.original_name != table.name || metadata.original_schema != table.schema_name || !columns_unchanged(table, metadata) {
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
    let target = table_name(table, quoting)?;
    let name = quoting.quote(&trigger.name, POSTGRES);
    let mut statements = vec![format!("{};", sql.trim_end().trim_end_matches(';'))];
    for (event, mode) in &trigger.orders {
        if event != "PG_ENABLE" || !matches!(mode.as_str(), "REPLICA" | "ALWAYS") {
            return Err(format!(
                "Trigger '{}' has invalid firing metadata.",
                trigger.name
            ));
        }
        statements.push(format!(
            "ALTER TABLE {target} ENABLE {mode} TRIGGER {name};"
        ));
    }
    if trigger.disabled {
        statements.push(format!("ALTER TABLE {target} DISABLE TRIGGER {name};"));
    }
    Ok(statements)
}
