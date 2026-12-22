pub mod clauses;
mod constraints;
pub mod indexes;
mod triggers;

use crate::ddl::metadata::TableDefinition;
use crate::import::csv::InferredTable;
use mysql_async::{Conn, prelude::Queryable};

pub async fn read(
    conn: &mut Conn,
    database: &str,
    tables: &[InferredTable],
    expected: crate::diagram::models::Dbms,
) -> Result<Vec<TableDefinition>, String> {
    let (sql_mode, character_set_client, collation_connection, database_collation): (String, String, String, String) =
        conn.query_first("SELECT @@SESSION.sql_mode, @@SESSION.character_set_client, @@SESSION.collation_connection, @@SESSION.collation_database")
            .await.map_err(|error| format!("Could not read default-expression context: {error}"))?
            .ok_or("Missing MySQL/MariaDB default-expression context.")?;
    let context = crate::ddl::metadata::MySqlRoutine {
        sql_mode,
        character_set_client,
        collation_connection,
        database_collation,
    };
    let mut result = Vec::with_capacity(tables.len());
    for table in tables {
        if let Some(schema) = &table.schema_name {
            result.push(TableDefinition {
                original_name: table.name.clone(),
                original_schema: Some(schema.clone()),
                unsupported: vec![
                    "Referenced tables from another database are dependencies and are not recreated by table scripts.".into(),
                ],
                dialect: "mysql".into(),
                ..Default::default()
            });
            continue;
        }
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
        let columns: std::collections::BTreeMap<_, _> = clauses::stored_defaults(&sql)?
            .into_iter()
            .map(|(name, expression)| {
                (
                    name.clone(),
                    crate::ddl::metadata::ColumnDefinition {
                        default: Some((name, expression)),
                        ..Default::default()
                    },
                )
            })
            .collect();
        result.push(TableDefinition {
            mysql_default_context: (!columns.is_empty()).then(|| context.clone()),
            columns,
            original_name: table.name.clone(),
            definition: Some(sql),
            dialect: "mysql".into(),
            ..Default::default()
        });
    }
    indexes::read(conn, database, tables, &mut result).await?;
    constraints::read(conn, database, tables, &mut result, expected).await?;
    triggers::read(conn, database, tables, &mut result).await?;
    Ok(result)
}
