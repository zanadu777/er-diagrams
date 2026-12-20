pub mod indexes;

use crate::ddl::metadata::TableDefinition;
use crate::import::csv::InferredTable;
use mysql_async::{Conn, prelude::Queryable};

pub async fn read(
    conn: &mut Conn,
    database: &str,
    tables: &[InferredTable],
) -> Result<Vec<TableDefinition>, String> {
    let mut result = Vec::with_capacity(tables.len());
    for table in tables {
        let name = table.name.replace('`', "``");
        let db = database.replace('`', "``");
        let row: Option<mysql_async::Row> = conn
            .query_first(format!("SHOW CREATE TABLE `{db}`.`{name}`"))
            .await
            .map_err(|e| format!("Could not read definition of '{}': {e}", table.name))?;
        let row = row.ok_or_else(|| format!("Missing definition of '{}'.", table.name))?;
        let sql: String = row
            .get(1)
            .ok_or_else(|| format!("Missing CREATE TABLE for '{}'.", table.name))?;
        result.push(TableDefinition {
            original_name: table.name.clone(),
            definition: Some(sql),
            dialect: "mysql".into(),
            ..Default::default()
        });
    }
    indexes::read(conn, database, tables, &mut result).await?;
    Ok(result)
}
