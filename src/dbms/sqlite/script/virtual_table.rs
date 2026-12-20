use super::columns_unchanged;
use crate::ddl::metadata::TableDefinition;
use crate::diagram::Table;

/// Stored `CREATE VIRTUAL TABLE` SQL (FTS, R*Tree, ...), reproduced verbatim. Module
/// arguments are module-specific, so renamed tables or columns cannot be rewritten.
pub fn virtual_table_statement(
    table: &Table,
    metadata: &TableDefinition,
    sql: &str,
) -> Result<String, String> {
    if metadata.original_name != table.name
        || !columns_unchanged(table, metadata)
        || table.columns.len() != metadata.original_columns.len()
    {
        return Err(format!(
            "Virtual table '{}' was renamed or its columns changed; its module arguments cannot be rewritten.",
            table.name
        ));
    }
    Ok(format!(
        "{};",
        sql.trim_end().trim_end_matches(';').trim_end()
    ))
}
