//! PostgreSQL scripting for individual imported objects.

use super::{catalog, check, default, foreign_key, function, index, procedure, sequence, trigger};
use crate::dbms::postgres::POSTGRES;
use crate::dbms::unsupported_object;
use crate::ddl::Validated;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::object_script::{ObjectScript, find_table, foreign_key_schema, tables_for};
use crate::diagram::{Table, models::Schema};

const KEY_HEADER: &str =
    "-- Primary-key, UNIQUE and exclusion constraints only; tables must already exist.";
const CHECK_HEADER: &str = "-- Check constraints only; tables and objects referenced by their expressions must already exist.";
const DEFAULT_HEADER: &str = "-- Column defaults only; tables, columns and objects referenced by their expressions must already exist.";

pub fn generate(
    schema: &Schema,
    object: &ObjectScript,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    match object {
        ObjectScript::Function(_) | ObjectScript::Functions => {
            let name = match object {
                ObjectScript::Function(name) => Some(name.as_str()),
                _ => None,
            };
            let mut functions = schema
                .functions
                .iter()
                .filter(|function| name.is_none_or(|name| function.qualified_name() == name))
                .collect::<Vec<_>>();
            functions.sort_by_cached_key(|function| function.qualified_name());
            if functions.is_empty() {
                return Err(if name.is_some() { "The function no longer exists." } else {
                    "No imported functions are available. Refresh the database or model to load function metadata." }.into());
            }
            let statements = functions
                .into_iter()
                .map(|function| function::function_statement(function, quoting))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(format!(
                "-- Selected functions only; referenced objects and types must already exist.\n-- Function bodies are reproduced from pg_get_functiondef and are not checked by the local syntax checker.\n\n{}",
                statements.join("\n\n")
            ))
        }
        ObjectScript::Procedure(_) | ObjectScript::Procedures => {
            let name = match object {
                ObjectScript::Procedure(name) => Some(name.as_str()),
                _ => None,
            };
            let mut procedures = schema
                .procedures
                .iter()
                .filter(|procedure| name.is_none_or(|name| procedure.qualified_name() == name))
                .collect::<Vec<_>>();
            procedures.sort_by_cached_key(|procedure| procedure.qualified_name());
            if procedures.is_empty() {
                return Err(if name.is_some() { "The procedure no longer exists." } else {
                    "No imported procedures are available. Refresh the database or model to load procedure metadata." }.into());
            }
            let statements = procedures
                .into_iter()
                .map(|procedure| procedure::procedure_statement(procedure, quoting))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(format!(
                "-- Selected procedures only; referenced objects and types must already exist.\n-- Procedure bodies are reproduced from pg_get_functiondef and are not checked by the local syntax checker.\n\n{}",
                statements.join("\n\n")
            ))
        }
        ObjectScript::Sequence(_) | ObjectScript::Sequences => {
            let name = match object {
                ObjectScript::Sequence(name) => Some(name.as_str()),
                _ => None,
            };
            let mut sequences = schema
                .sequences
                .iter()
                .filter(|sequence| name.is_none_or(|name| sequence.qualified_name() == name))
                .collect::<Vec<_>>();
            sequences.sort_by_cached_key(|sequence| sequence.qualified_name());
            if sequences.is_empty() {
                return Err(if name.is_some() { "The sequence no longer exists." } else {
                    "No imported sequences are available. Refresh the database or model to load sequence metadata." }.into());
            }
            let statements = sequences
                .into_iter()
                .map(|sequence| sequence::sequence_statement(schema, sequence, quoting))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(format!(
                "-- Configured sequence start values, not current runtime counters. Owning tables must already exist.\n\n{}",
                statements.join("\n\n")
            ))
        }
        ObjectScript::Synonym(_) | ObjectScript::Synonyms => Err(unsupported_object("PostgreSQL")),
        ObjectScript::Catalog(kind, name) => {
            catalog::catalog(schema, *kind, name.as_deref(), quoting)
        }
        ObjectScript::Trigger(id, name) => triggers(schema, Some(*id), Some(name), quoting),
        ObjectScript::Triggers(id) => triggers(schema, *id, None, quoting),
        ObjectScript::Key(id, name) => {
            let table = find_table(schema, *id)?;
            let Some(index) = table.native.as_ref().and_then(|metadata| {
                metadata
                    .indexes
                    .iter()
                    .find(|index| index.name == *name && (index.primary || index.constraint))
            }) else {
                return Err("The primary-key or UNIQUE constraint no longer exists.".into());
            };
            Ok(format!(
                "{KEY_HEADER}\n\n{}",
                index::key_statement(table, index, quoting)?
            ))
        }
        ObjectScript::Keys(id) => {
            let mut statements = Vec::new();
            for table in tables_for(schema, *id)? {
                if let Some(metadata) = &table.native {
                    for index in metadata
                        .indexes
                        .iter()
                        .filter(|index| index.primary || index.constraint)
                    {
                        statements.push(index::key_statement(table, index, quoting)?);
                    }
                }
            }
            if statements.is_empty() {
                return Err(
                    "No imported primary-key or UNIQUE constraints are available to script.".into(),
                );
            }
            Ok(format!("{KEY_HEADER}\n\n{}", statements.join("\n\n")))
        }
        ObjectScript::ForeignKey(id, name) => foreign_keys(schema, Some(*id), Some(name), quoting),
        ObjectScript::ForeignKeys(id) => foreign_keys(schema, *id, None, quoting),
        ObjectScript::Default(id, name) => {
            let table = find_table(schema, *id)?;
            let metadata = table
                .native
                .as_ref()
                .ok_or("Imported default metadata is missing.")?;
            let (column, (_, expression)) = metadata
                .columns
                .iter()
                .find_map(|(column, extra)| {
                    extra
                        .default
                        .as_ref()
                        .filter(|(candidate, _)| candidate == name)
                        .map(|value| (column, value))
                })
                .ok_or("The default constraint no longer exists.")?;
            Ok(format!(
                "{DEFAULT_HEADER}\n\n{}",
                default::default_statement(table, column, expression, quoting)?
            ))
        }
        ObjectScript::Defaults(id) => {
            let mut statements = Vec::new();
            for table in tables_for(schema, *id)? {
                if let Some(metadata) = &table.native {
                    for (column, extra) in &metadata.columns {
                        if let Some((_, expression)) = &extra.default {
                            statements.push(default::default_statement(
                                table, column, expression, quoting,
                            )?);
                        }
                    }
                }
            }
            if statements.is_empty() {
                return Err("No imported default constraints are available to script. Refresh the actual database if necessary.".into());
            }
            Ok(format!("{DEFAULT_HEADER}\n\n{}", statements.join("\n\n")))
        }
        ObjectScript::Check(id, name) => {
            let table = find_table(schema, *id)?;
            let check = table
                .native
                .as_ref()
                .ok_or("Imported check metadata is missing.")?
                .checks
                .iter()
                .find(|check| check.name == *name)
                .ok_or("The check constraint no longer exists.")?;
            Ok(format!(
                "{CHECK_HEADER}\n\n{}",
                check::check_statement(table, check, quoting)?
            ))
        }
        ObjectScript::Checks(id) => {
            let mut statements = Vec::new();
            for table in tables_for(schema, *id)? {
                if let Some(metadata) = &table.native {
                    for check in &metadata.checks {
                        statements.push(check::check_statement(table, check, quoting)?);
                    }
                }
            }
            if statements.is_empty() {
                return Err("No imported check constraints are available to script. Refresh the actual database if necessary.".into());
            }
            Ok(format!("{CHECK_HEADER}\n\n{}", statements.join("\n\n")))
        }
        ObjectScript::Index(id, name) => {
            indexes(find_table(schema, *id)?, Some(name.as_deref()), quoting)
        }
        ObjectScript::Indexes(id) => {
            let script = tables_for(schema, *id)?
                .into_iter()
                .map(|table| indexes(table, None, quoting))
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .filter(|script| !script.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
            if script.is_empty() {
                return Err("No imported indexes are available to script. Refresh the actual database if necessary.".into());
            }
            Ok(script)
        }
        ObjectScript::Table(_) | ObjectScript::Views => {
            crate::ddl::object_script::generate(schema, POSTGRES, object, quoting)
        }
    }
}

fn triggers(
    schema: &Schema,
    id: Option<u64>,
    name: Option<&str>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let mut statements = Vec::new();
    for table in tables_for(schema, id)? {
        if let Some(metadata) = &table.native {
            for trigger in metadata.triggers.iter().filter(|trigger| {
                name.is_none_or(|name| format!("{}.{}", trigger.schema, trigger.name) == name)
            }) {
                statements.extend(trigger::trigger_statements(table, trigger, quoting)?);
            }
        }
    }
    if statements.is_empty() {
        return Err("No matching imported table triggers are available. Refresh the actual database if necessary.".into());
    }
    Ok(format!(
        "-- Table triggers only; target tables and trigger functions must already exist.\n\n{}",
        statements.join("\n\n")
    ))
}

fn foreign_keys(
    schema: &Schema,
    table_id: Option<u64>,
    selected: Option<&str>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let mut statements = Vec::new();
    for table in tables_for(schema, table_id)? {
        if let Some(metadata) = &table.native {
            for (key, extra) in metadata
                .foreign_keys
                .iter()
                .filter(|(_, extra)| selected.is_none_or(|name| extra.name == name))
            {
                let subset = foreign_key_schema(schema, table, key, &extra.name)?;
                let model = Validated::new(&subset, POSTGRES)?;
                let group = model
                    .foreign_keys
                    .first()
                    .ok_or("Foreign key has no validated column mappings.")?;
                statements.push(foreign_key::foreign_key_statement(
                    &model,
                    group,
                    Some(extra),
                    quoting,
                )?);
            }
        }
    }
    if statements.is_empty() {
        return Err(if selected.is_some() { "The foreign key no longer exists." } else {
            "No imported foreign keys are available to script. Refresh the actual database if necessary."
        }.into());
    }
    Ok(format!(
        "-- Foreign keys only; source/referenced tables and referenced primary or unique keys must already exist.\n\n{}",
        statements.join("\n\n")
    ))
}

fn indexes(
    table: &Table,
    selected: Option<Option<&str>>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let Some(metadata) = &table.native else {
        return if selected.is_some() {
            Err("Imported PostgreSQL index metadata is missing.".into())
        } else {
            Ok(String::new())
        };
    };
    let statements = metadata
        .indexes
        .iter()
        .filter(|index| selected.is_none_or(|name| name == Some(index.name.as_str())))
        .map(|index| index::index_statement(table, index, quoting))
        .collect::<Result<Vec<_>, _>>()?;
    if statements.is_empty() {
        return if selected.is_some() {
            Err("The index no longer exists.".into())
        } else {
            Ok(String::new())
        };
    }
    Ok(format!(
        "-- Index definitions only; the table must already exist.\n\n{}",
        statements.join("\n\n")
    ))
}
