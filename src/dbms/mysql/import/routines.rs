use crate::ddl::metadata::{MySqlRoutine, ProcedureDefinition, UserFunction};
use mysql_async::{Conn, prelude::Queryable};

pub(super) async fn read(
    conn: &mut Conn,
    database: &str,
) -> Result<(Vec<ProcedureDefinition>, Vec<UserFunction>), String> {
    let rows: Vec<(String, String)> = conn
        .exec(
            "SELECT ROUTINE_NAME,ROUTINE_TYPE FROM information_schema.ROUTINES \
         WHERE ROUTINE_SCHEMA=? ORDER BY ROUTINE_TYPE,ROUTINE_NAME",
            (database,),
        )
        .await
        .map_err(|error| format!("Could not read MySQL/MariaDB routines: {error}"))?;
    let mut procedures = Vec::new();
    let mut functions = Vec::new();
    for (name, kind) in rows {
        let column = match kind.as_str() {
            "PROCEDURE" => "Create Procedure",
            "FUNCTION" => "Create Function",
            _ => return Err(format!("Unsupported MySQL/MariaDB routine kind '{kind}'.")),
        };
        let row: mysql_async::Row = conn
            .query_first(format!(
                "SHOW CREATE {kind} `{}`.`{}`",
                database.replace('`', "``"),
                name.replace('`', "``"),
            ))
            .await
            .map_err(|error| format!("Could not read routine '{name}': {error}"))?
            .ok_or_else(|| format!("Missing definition of routine '{name}'."))?;
        let sql: Option<String> = row
            .get(column)
            .ok_or_else(|| format!("Missing native definition column for routine '{name}'."))?;
        let get = |column| {
            row.get::<String, _>(column)
                .ok_or_else(|| format!("Missing {column} for routine '{name}'."))
        };
        let context = MySqlRoutine {
            sql_mode: get("sql_mode")?,
            character_set_client: get("character_set_client")?,
            collation_connection: get("collation_connection")?,
            database_collation: get("Database Collation")?,
        };
        let unsupported = if sql.is_none() {
            vec!["The login cannot access the native routine definition; additional server privileges are required.".into()]
        } else {
            Vec::new()
        };
        if kind == "PROCEDURE" {
            procedures.push(ProcedureDefinition {
                schema: String::new(),
                name,
                sql,
                ansi: false,
                quoted: false,
                startup: false,
                unsupported,
                mysql: Some(context),
            });
        } else {
            functions.push(UserFunction {
                schema: String::new(),
                name,
                kind: "MYSQL_FUNCTION".into(),
                sql,
                ansi: false,
                quoted: false,
                unsupported,
                mysql: Some(context),
            });
        }
    }
    Ok((procedures, functions))
}
