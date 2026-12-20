//! SQLite scripting for individual imported objects.
//!
//! SQLite has no `ALTER TABLE ... ADD CONSTRAINT`; keys, checks, defaults and foreign keys
//! are scripted as the `CREATE TABLE` statement that declares them.

use super::{index, table, trigger};
use crate::dbms::sqlite::SQLITE;
use crate::dbms::unsupported_object;
use crate::ddl::Validated;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::metadata::TableDefinition;
use crate::ddl::object_script::{ObjectScript, find_table, tables_for};
use crate::diagram::{Table, models::Schema};

fn owning_tables(
    schema: &Schema,
    tables: Vec<&Table>,
    what: &str,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let model = Validated::new(schema, SQLITE)?;
    let statements = tables
        .into_iter()
        .map(|table| table::create_table(&model, table, quoting))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!(
        "-- SQLite declares {what} inside CREATE TABLE and cannot add them to an existing table.\n-- The declaring table definition follows; applying a change requires rebuilding the table and copying its data.\n\n{}",
        statements.join("\n\n")
    ))
}

/// Tables that own a matching object, or an error naming what is missing.
fn declaring<'a>(
    schema: &'a Schema,
    id: Option<u64>,
    owns: impl Fn(&TableDefinition) -> bool,
    missing: &str,
) -> Result<Vec<&'a Table>, String> {
    let tables = tables_for(schema, id)?
        .into_iter()
        .filter(|table| table.native.as_ref().is_some_and(&owns))
        .collect::<Vec<_>>();
    if tables.is_empty() {
        Err(missing.into())
    } else {
        Ok(tables)
    }
}

const KEYS: &str = "primary-key and UNIQUE constraints";
const CHECKS: &str = "check constraints";
const DEFAULTS: &str = "column defaults";
const FOREIGN_KEYS: &str = "foreign keys";

pub fn generate(
    schema: &Schema,
    object: &ObjectScript,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    match object {
        ObjectScript::Key(id, name) => {
            let tables = declaring(
                schema,
                Some(*id),
                |metadata| {
                    metadata
                        .indexes
                        .iter()
                        .any(|index| index.name == *name && (index.primary || index.constraint))
                },
                "The primary-key or UNIQUE constraint no longer exists.",
            )?;
            owning_tables(schema, tables, KEYS, quoting)
        }
        ObjectScript::Keys(id) => {
            let tables = declaring(
                schema,
                *id,
                |metadata| {
                    metadata
                        .indexes
                        .iter()
                        .any(|index| index.primary || index.constraint)
                },
                "No imported primary-key or UNIQUE constraints are available to script.",
            )?;
            owning_tables(schema, tables, KEYS, quoting)
        }
        ObjectScript::Check(id, name) => {
            let tables = declaring(
                schema,
                Some(*id),
                |metadata| metadata.checks.iter().any(|check| check.name == *name),
                "The check constraint no longer exists.",
            )?;
            owning_tables(schema, tables, CHECKS, quoting)
        }
        ObjectScript::Checks(id) => {
            let tables = declaring(
                schema,
                *id,
                |metadata| !metadata.checks.is_empty(),
                "No imported check constraints are available to script. Refresh the actual database if necessary.",
            )?;
            owning_tables(schema, tables, CHECKS, quoting)
        }
        ObjectScript::Default(id, name) => {
            let tables = declaring(
                schema,
                Some(*id),
                |metadata| {
                    metadata.columns.values().any(|extra| {
                        extra
                            .default
                            .as_ref()
                            .is_some_and(|(candidate, _)| candidate == name)
                    })
                },
                "The default constraint no longer exists.",
            )?;
            owning_tables(schema, tables, DEFAULTS, quoting)
        }
        ObjectScript::Defaults(id) => {
            let tables = declaring(
                schema,
                *id,
                |metadata| {
                    metadata
                        .columns
                        .values()
                        .any(|extra| extra.default.is_some())
                },
                "No imported default constraints are available to script. Refresh the actual database if necessary.",
            )?;
            owning_tables(schema, tables, DEFAULTS, quoting)
        }
        ObjectScript::ForeignKey(id, name) => {
            let tables = declaring(
                schema,
                Some(*id),
                |metadata| metadata.foreign_keys.values().any(|key| key.name == *name),
                "The foreign key no longer exists.",
            )?;
            owning_tables(schema, tables, FOREIGN_KEYS, quoting)
        }
        ObjectScript::ForeignKeys(id) => {
            let tables = declaring(
                schema,
                *id,
                |metadata| !metadata.foreign_keys.is_empty(),
                "No imported foreign keys are available to script. Refresh the actual database if necessary.",
            )?;
            owning_tables(schema, tables, FOREIGN_KEYS, quoting)
        }
        ObjectScript::Index(id, Some(name)) => {
            let table = find_table(schema, *id)?;
            let index = super::metadata(table)?
                .indexes
                .iter()
                .find(|index| index.name == *name)
                .ok_or("The index no longer exists.")?;
            if index.primary || index.constraint {
                return owning_tables(schema, vec![table], KEYS, quoting);
            }
            Ok(format!(
                "-- Index definitions only; the table must already exist.\n\n{}",
                index::index_statement(table, index, quoting)?
            ))
        }
        ObjectScript::Indexes(id) => {
            let mut statements = Vec::new();
            for table in tables_for(schema, *id)? {
                if let Some(metadata) = &table.native {
                    for entry in metadata
                        .indexes
                        .iter()
                        .filter(|index| !index.primary && !index.constraint)
                    {
                        statements.push(index::index_statement(table, entry, quoting)?);
                    }
                }
            }
            if statements.is_empty() {
                return Err("No imported indexes are available to script. Primary-key and UNIQUE constraints are part of their CREATE TABLE statements.".into());
            }
            Ok(format!(
                "-- Index definitions only; the tables must already exist.\n\n{}",
                statements.join("\n\n")
            ))
        }
        ObjectScript::Trigger(id, name) => triggers(schema, Some(*id), Some(name), quoting),
        ObjectScript::Triggers(id) => triggers(schema, *id, None, quoting),
        ObjectScript::Index(_, None)
        | ObjectScript::Sequence(_)
        | ObjectScript::Sequences
        | ObjectScript::Synonym(_)
        | ObjectScript::Synonyms
        | ObjectScript::Catalog(..)
        | ObjectScript::Procedure(_)
        | ObjectScript::Procedures
        | ObjectScript::Function(_)
        | ObjectScript::Functions => Err(unsupported_object("SQLite")),
        ObjectScript::Table(_) | ObjectScript::Views => {
            crate::ddl::object_script::generate(schema, SQLITE, object, quoting)
        }
    }
}

fn triggers(
    schema: &Schema,
    id: Option<u64>,
    name: Option<&str>,
    _quoting: IdentifierQuoting,
) -> Result<String, String> {
    let mut statements = Vec::new();
    for table in tables_for(schema, id)? {
        if let Some(metadata) = &table.native {
            for entry in metadata.triggers.iter().filter(|trigger| {
                name.is_none_or(|name| format!("{}.{}", trigger.schema, trigger.name) == name)
            }) {
                statements.push(trigger::trigger_statement(table, entry)?);
            }
        }
    }
    if statements.is_empty() {
        return Err("No matching imported table triggers are available. Refresh the actual database if necessary.".into());
    }
    Ok(format!(
        "-- Table triggers only; target tables and referenced objects must already exist.\n\n{}",
        statements.join("\n\n")
    ))
}
