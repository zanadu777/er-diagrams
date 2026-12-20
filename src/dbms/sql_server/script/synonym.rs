use super::table::literal;
use crate::dbms::sql_server::SQL_SERVER;
use crate::ddl::{identifier_quoting::IdentifierQuoting, metadata::SynonymDefinition};
use crate::diagram::models::Schema;

pub fn generate(
    schema: &Schema,
    name: Option<&str>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let mut synonyms = schema
        .synonyms
        .iter()
        .filter(|synonym| name.is_none_or(|name| synonym.qualified_name() == name))
        .collect::<Vec<_>>();
    synonyms.sort_by_cached_key(|synonym| synonym.qualified_name());
    if synonyms.is_empty() {
        return Err(if name.is_some() { "The synonym no longer exists." } else {
            "No imported synonyms are available. Refresh the database or model to load synonym metadata."
        }.into());
    }
    let mut statements = Vec::new();
    for synonym in synonyms {
        statements.push(statement(synonym, quoting)?);
    }
    Ok(format!(
        "-- Synonym targets are resolved when used; the referenced objects are not created. Existing schemas are preserved.\n{}",
        statements.join("\n\n")
    ))
}

pub fn target(synonym: &SynonymDefinition, quoting: IdentifierQuoting) -> Result<String, String> {
    let invalid = || {
        format!(
            "Synonym '{}' has an unsupported target '{}'.",
            synonym.qualified_name(),
            synonym.base_object_name
        )
    };
    let parts = [
        &synonym.server,
        &synonym.database,
        &synonym.base_schema,
        &synonym.object,
    ];
    if parts
        .iter()
        .any(|part| part.as_ref().is_some_and(|part| part.trim().is_empty()))
        || synonym.object.is_none()
        || (synonym.server.is_some() && synonym.database.is_none())
    {
        return Err(invalid());
    }
    let first = parts
        .iter()
        .position(|part| part.is_some())
        .ok_or_else(invalid)?;
    Ok(parts[first..]
        .iter()
        .map(|part| {
            part.as_ref()
                .map_or_else(String::new, |part| quoting.quote(part, SQL_SERVER))
        })
        .collect::<Vec<_>>()
        .join("."))
}

pub fn statement(
    synonym: &SynonymDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if synonym.schema.trim().is_empty() || synonym.name.trim().is_empty() {
        return Err(format!(
            "Synonym '{}' has invalid imported metadata.",
            synonym.qualified_name()
        ));
    }
    let target = target(synonym, quoting)?;
    let schema = quoting.quote(&synonym.schema, SQL_SERVER);
    let name = quoting.quote(&synonym.name, SQL_SERVER);
    let create_schema = literal(&format!("CREATE SCHEMA {schema}"));
    Ok(format!(
        "IF SCHEMA_ID({}) IS NULL EXEC({create_schema});\nCREATE SYNONYM {schema}.{name} FOR {target};",
        literal(&synonym.schema)
    ))
}
