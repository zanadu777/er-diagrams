use super::{schema_prefix, two_part};
use crate::dbms::postgres::POSTGRES;
use crate::dbms::postgres::dialect::table_name;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::metadata::{SequenceDefinition, current_column};
use crate::diagram::models::Schema;

fn integer(value: &str) -> bool {
    let digits = value.strip_prefix('-').unwrap_or(value);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

pub fn sequence_create(sequence: &SequenceDefinition, quoting: IdentifierQuoting) -> Result<String, String> {
    let name = sequence.qualified_name();
    if sequence.schema.trim().is_empty() || sequence.name.trim().is_empty()
        || ![&sequence.start, &sequence.increment, &sequence.minimum, &sequence.maximum].iter().all(|value| integer(value))
        || sequence.cache.as_ref().is_some_and(|cache| !integer(cache))
        || !matches!(sequence.data_type.as_str(), "smallint" | "integer" | "bigint") {
        return Err(format!("Sequence '{name}' has invalid imported metadata."));
    }
    Ok(format!("{}CREATE SEQUENCE IF NOT EXISTS {} AS {} INCREMENT BY {} MINVALUE {} MAXVALUE {} START WITH {} CACHE {} {};",
        schema_prefix(&sequence.schema, quoting), two_part(&sequence.schema, &sequence.name, quoting), sequence.data_type,
        sequence.increment, sequence.minimum, sequence.maximum, sequence.start,
        sequence.cache.as_deref().unwrap_or("1"), if sequence.cycle { "CYCLE" } else { "NO CYCLE" }))
}

/// `ALTER SEQUENCE ... OWNED BY` against the owning table's current name, if it is in the model.
pub fn sequence_owner(schema: &Schema, sequence: &SequenceDefinition, quoting: IdentifierQuoting) -> Result<Option<String>, String> {
    let Some((owner, column)) = &sequence.owned_by else { return Ok(None) };
    let name = two_part(&sequence.schema, &sequence.name, quoting);
    let Some(table) = schema.tables.iter().find(|table| table.native.as_ref().is_some_and(|metadata| metadata.original_name == *owner)) else {
        return Ok(Some(format!("-- {name} was owned by {owner}.{column}, which is not in this model.")));
    };
    let column = current_column(table, column)?;
    Ok(Some(format!("ALTER SEQUENCE {name} OWNED BY {}.{};", table_name(&table.name, quoting)?, quoting.quote(&column.name, POSTGRES))))
}

pub fn sequence_statement(schema: &Schema, sequence: &SequenceDefinition, quoting: IdentifierQuoting) -> Result<String, String> {
    let mut statement = sequence_create(sequence, quoting)?;
    if let Some(owner) = sequence_owner(schema, sequence, quoting)? {
        statement.push('\n');
        statement.push_str(&owner);
    }
    Ok(statement)
}
