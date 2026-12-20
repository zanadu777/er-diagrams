use super::{procedure::qualify_declaration, table::literal};
use crate::dbms::sql_server::SQL_SERVER;
use crate::ddl::{identifier_quoting::IdentifierQuoting, metadata::UserFunction};
use crate::diagram::models::Schema;

pub fn generate(
    schema: &Schema,
    name: Option<&str>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let mut functions = schema
        .functions
        .iter()
        .filter(|function| name.is_none_or(|name| function.qualified_name() == name))
        .collect::<Vec<_>>();
    functions.sort_by_cached_key(|function| function.qualified_name());
    if functions.is_empty() {
        return Err(if name.is_some() { "The function no longer exists." } else {
            "No imported functions are available. Refresh the database or model to load function metadata."
        }.into());
    }
    let statements = functions
        .into_iter()
        .map(|function| statement(function, quoting))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!(
        "-- Selected functions only; referenced objects and types must already exist.\n-- Function bodies are preserved inside dynamic SQL and are not checked by the local syntax checker.\n{}",
        statements.join("\n\n")
    ))
}

pub fn statement(function: &UserFunction, quoting: IdentifierQuoting) -> Result<String, String> {
    let name = function.qualified_name();
    if function.schema.trim().is_empty() || function.name.trim().is_empty() {
        return Err("Imported function name is missing.".into());
    }
    if !function.unsupported.is_empty() {
        return Err(format!(
            "Cannot faithfully script function '{name}': {}.",
            function.unsupported.join("; ")
        ));
    }
    let sql = function.sql.as_ref().filter(|sql| !sql.trim().is_empty())
        .ok_or_else(|| format!("Function '{name}' is encrypted or inaccessible; a visible T-SQL definition and VIEW DEFINITION permission are required."))?;
    let definition = crate::dbms::sql_server::import::metadata::creation_definition(sql)
        .map_err(|error| format!("Function '{name}': {error}"))?;
    let definition = qualify_declaration(
        &definition,
        &function.schema,
        &function.name,
        &["FUNCTION"],
        "Function",
        quoting,
    )?;
    let schema = quoting.quote(&function.schema, SQL_SERVER);
    Ok(format!(
        "IF SCHEMA_ID({}) IS NULL EXEC({});\nSET ANSI_NULLS {};\nSET QUOTED_IDENTIFIER {};\nEXEC({});\nSET ANSI_NULLS ON;\nSET QUOTED_IDENTIFIER ON;",
        literal(&function.schema),
        literal(&format!("CREATE SCHEMA {schema}")),
        if function.ansi { "ON" } else { "OFF" },
        if function.quoted { "ON" } else { "OFF" },
        literal(&definition)
    ))
}
