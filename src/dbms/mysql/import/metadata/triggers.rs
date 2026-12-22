use crate::{
    ddl::metadata::{MySqlTrigger, TableDefinition, TriggerDefinition},
    import::csv::InferredTable,
};
use mysql_async::{Conn, prelude::Queryable};

pub(super) async fn read(
    conn: &mut Conn,
    database: &str,
    tables: &[InferredTable],
    definitions: &mut [TableDefinition],
) -> Result<(), String> {
    let rows: Vec<mysql_async::Row> = conn
        .exec(
            "SELECT EVENT_OBJECT_TABLE,TRIGGER_NAME,ACTION_TIMING,EVENT_MANIPULATION,ACTION_ORDER,\
         ACTION_STATEMENT,SQL_MODE,CHARACTER_SET_CLIENT,COLLATION_CONNECTION,DATABASE_COLLATION \
         FROM information_schema.TRIGGERS WHERE TRIGGER_SCHEMA=? \
         ORDER BY EVENT_OBJECT_TABLE,ACTION_TIMING,EVENT_MANIPULATION,ACTION_ORDER,TRIGGER_NAME",
            (database,),
        )
        .await
        .map_err(|error| format!("Could not read MySQL/MariaDB triggers: {error}"))?;
    for row in rows {
        let (
            table,
            name,
            timing,
            event,
            action_order,
            statement,
            sql_mode,
            character_set_client,
            collation_connection,
            database_collation,
        ): (
            String,
            String,
            String,
            String,
            u64,
            String,
            String,
            String,
            String,
            String,
        ) = mysql_async::from_row_opt(row)
            .map_err(|error| format!("Unexpected MySQL/MariaDB trigger metadata: {error}"))?;
        let index = tables
            .iter()
            .position(|saved| saved.schema_name.is_none() && saved.name == table)
            .ok_or_else(|| {
                format!("Trigger table '{table}' is missing from the imported snapshot.")
            })?;
        let row: mysql_async::Row = conn
            .query_first(format!(
                "SHOW CREATE TRIGGER `{}`.`{}`",
                database.replace('`', "``"),
                name.replace('`', "``"),
            ))
            .await
            .map_err(|error| format!("Could not read trigger '{name}': {error}"))?
            .ok_or_else(|| format!("Missing definition of trigger '{name}'."))?;
        let sql: String = row
            .get("SQL Original Statement")
            .ok_or_else(|| format!("Missing CREATE TRIGGER for '{name}'."))?;
        definitions[index].triggers.push(TriggerDefinition {
            name,
            sql: Some(sql),
            mysql: Some(MySqlTrigger {
                timing,
                event,
                action_order,
                statement,
                sql_mode,
                character_set_client,
                collation_connection,
                database_collation,
            }),
            ..Default::default()
        });
    }
    Ok(())
}
