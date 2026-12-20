use super::table::literal;
use crate::dbms::sql_server::SQL_SERVER;
use crate::ddl::{identifier_quoting::IdentifierQuoting, metadata::TriggerDefinition};
use crate::diagram::Table;

pub fn statements(
    table: &Table,
    trigger: &TriggerDefinition,
    quoting: IdentifierQuoting,
) -> Result<Vec<String>, String> {
    let metadata = table
        .native
        .as_ref()
        .ok_or("Imported SQL Server trigger metadata is missing.")?;
    if metadata.original_schema != table.schema_name
        || metadata.original_name != table.name
        || metadata.original_columns.iter().any(|saved| {
            !table
                .columns
                .iter()
                .any(|column| column.id == saved.id && column.name == saved.name)
        })
    {
        return Err(format!(
            "'{}' has a renamed table or renamed/deleted columns. Update imported trigger SQL before scripting; it cannot be rewritten safely.",
            table.name
        ));
    }
    let sql = trigger.sql.as_ref().filter(|sql| !sql.trim().is_empty())
        .ok_or_else(|| format!("Trigger '{}.{}' is encrypted, CLR-based or inaccessible; a visible T-SQL definition is required.", trigger.schema, trigger.name))?;
    let definition = crate::dbms::sql_server::import::metadata::creation_definition(sql)?;
    let target = crate::dbms::sql_server::dialect::table_name(table, quoting)?;
    let name = format!(
        "{}.{}",
        quoting.quote(&trigger.schema, SQL_SERVER),
        quoting.quote(&trigger.name, SQL_SERVER)
    );
    let mut statements = vec![format!(
        "SET ANSI_NULLS {};\nSET QUOTED_IDENTIFIER {};\nEXEC({});\nSET ANSI_NULLS ON;\nSET QUOTED_IDENTIFIER ON;",
        if trigger.ansi { "ON" } else { "OFF" },
        if trigger.quoted { "ON" } else { "OFF" },
        literal(&definition)
    )];
    for (event, order) in &trigger.orders {
        if !matches!(event.as_str(), "INSERT" | "UPDATE" | "DELETE")
            || !matches!(order.as_str(), "First" | "Last")
        {
            return Err(format!(
                "Trigger '{}' has invalid execution-order metadata.",
                trigger.name
            ));
        }
        let qualified = format!(
            "{}.{}",
            crate::dbms::sql_server::dialect::quote(&trigger.schema),
            crate::dbms::sql_server::dialect::quote(&trigger.name)
        );
        statements.push(format!(
            "EXEC sys.sp_settriggerorder @triggername = {}, @order = {}, @stmttype = {};",
            literal(&qualified),
            literal(order),
            literal(event)
        ));
    }
    if trigger.disabled {
        statements.push(format!("DISABLE TRIGGER {name} ON {target};"));
    }
    Ok(statements)
}
