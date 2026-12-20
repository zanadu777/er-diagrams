use super::table::literal;
use crate::dbms::sql_server::SQL_SERVER;
use crate::ddl::{identifier_quoting::IdentifierQuoting, metadata::SequenceDefinition};
use crate::diagram::models::Schema;

pub fn generate(
    schema: &Schema,
    name: Option<&str>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let mut sequences = schema
        .sequences
        .iter()
        .filter(|sequence| name.is_none_or(|name| sequence.qualified_name() == name))
        .collect::<Vec<_>>();
    sequences.sort_by_cached_key(|sequence| sequence.qualified_name());
    if sequences.is_empty() {
        return Err(if name.is_some() { "The sequence no longer exists." } else {
            "No imported sequences are available. Refresh the database or model to load sequence metadata."
        }.into());
    }
    let mut statements = Vec::new();
    for sequence in sequences {
        statements.push(statement(sequence, quoting)?);
    }
    Ok(format!(
        "-- Configured sequence start values, not current runtime counters. Existing schemas are preserved.\n{}",
        statements.join("\n\n")
    ))
}

pub fn statement(
    sequence: &SequenceDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let invalid = || {
        format!(
            "Sequence '{}' has invalid imported metadata.",
            sequence.qualified_name()
        )
    };
    if sequence.schema.trim().is_empty() || sequence.name.trim().is_empty() {
        return Err(invalid());
    }
    let bounds = match sequence.data_type.as_str() {
        "tinyint" => (0, 255),
        "smallint" => (i16::MIN as i128, i16::MAX as i128),
        "int" => (i32::MIN as i128, i32::MAX as i128),
        "bigint" => (i64::MIN as i128, i64::MAX as i128),
        data_type => {
            let precision = data_type
                .strip_prefix("decimal(")
                .or_else(|| data_type.strip_prefix("numeric("))
                .and_then(|value| value.strip_suffix(",0)"))
                .and_then(|value| value.parse::<u32>().ok())
                .filter(|value| (1..=38).contains(value))
                .ok_or_else(invalid)?;
            let maximum = 10_i128.pow(precision) - 1;
            (-maximum, maximum)
        }
    };
    let number = |value: &str| -> Result<i128, String> {
        let digits = value.strip_prefix('-').unwrap_or(value);
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(invalid());
        }
        value.parse().map_err(|_| invalid())
    };
    let (start, increment, minimum, maximum) = (
        number(&sequence.start)?,
        number(&sequence.increment)?,
        number(&sequence.minimum)?,
        number(&sequence.maximum)?,
    );
    if minimum < bounds.0
        || maximum > bounds.1
        || minimum >= maximum
        || !(minimum..=maximum).contains(&start)
        || increment == 0
    {
        return Err(invalid());
    }
    let cache = match &sequence.cache {
        Some(value) => {
            let value = number(value)?;
            if value <= 0 {
                return Err(invalid());
            }
            format!("CACHE {value}")
        }
        None => "NO CACHE".into(),
    };
    let schema = quoting.quote(&sequence.schema, SQL_SERVER);
    let name = quoting.quote(&sequence.name, SQL_SERVER);
    let create_schema = literal(&format!("CREATE SCHEMA {schema}"));
    Ok(format!(
        "IF SCHEMA_ID({}) IS NULL EXEC({create_schema});\nCREATE SEQUENCE {schema}.{name} AS {} START WITH {start} INCREMENT BY {increment} MINVALUE {minimum} MAXVALUE {maximum} {} {cache};",
        literal(&sequence.schema),
        sequence.data_type,
        if sequence.cycle { "CYCLE" } else { "NO CYCLE" }
    ))
}
