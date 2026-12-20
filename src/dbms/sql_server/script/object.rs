//! SQL Server scripting for individual imported objects.

use crate::dbms::sql_server::SQL_SERVER;
use crate::ddl::Validated;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::object_script::{ObjectScript, find_table, foreign_key_schema, tables_for};
use crate::diagram::{Table, models::Schema};

const SET_OPTIONS: &str = "SET ANSI_NULLS ON;\nSET QUOTED_IDENTIFIER ON;";

pub fn generate(
    schema: &Schema,
    object: &ObjectScript,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    match object {
        ObjectScript::Function(name) => super::function::generate(schema, Some(name), quoting),
        ObjectScript::Functions => super::function::generate(schema, None, quoting),
        ObjectScript::Procedure(name) => super::procedure::generate(schema, Some(name), quoting),
        ObjectScript::Procedures => super::procedure::generate(schema, None, quoting),
        ObjectScript::Sequence(name) => super::sequence::generate(schema, Some(name), quoting),
        ObjectScript::Sequences => super::sequence::generate(schema, None, quoting),
        ObjectScript::Synonym(name) => super::synonym::generate(schema, Some(name), quoting),
        ObjectScript::Synonyms => super::synonym::generate(schema, None, quoting),
        ObjectScript::Catalog(kind, name) => {
            super::catalog::generate_for(schema, *kind, name.as_deref(), quoting)
        }
        ObjectScript::Trigger(id, name) => triggers(schema, Some(*id), Some(name), quoting),
        ObjectScript::Triggers(id) => triggers(schema, *id, None, quoting),
        ObjectScript::Key(id, name) => {
            let table = find_table(schema, *id)?;
            if !table.native.as_ref().is_some_and(|metadata| {
                metadata
                    .indexes
                    .iter()
                    .any(|index| index.name == *name && (index.primary || index.constraint))
            }) {
                return Err("The primary-key or UNIQUE constraint no longer exists.".into());
            }
            indexes(table, Some(Some(name)), quoting)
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
                        statements.push(indexes(table, Some(Some(&index.name)), quoting)?);
                    }
                }
            }
            if statements.is_empty() {
                return Err(
                    "No imported primary-key or UNIQUE constraints are available to script.".into(),
                );
            }
            Ok(statements.join("\n\n"))
        }
        ObjectScript::ForeignKey(id, name) => foreign_keys(schema, Some(*id), Some(name), quoting),
        ObjectScript::ForeignKeys(id) => foreign_keys(schema, *id, None, quoting),
        ObjectScript::Default(id, name) => {
            let table = find_table(schema, *id)?;
            let metadata = table
                .native
                .as_ref()
                .ok_or("Imported default metadata is missing.")?;
            let (column, (name, expression)) = metadata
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
            Ok(default_header(super::default::statement(
                table, column, name, expression, quoting,
            )?))
        }
        ObjectScript::Defaults(id) => {
            let mut statements = Vec::new();
            for table in tables_for(schema, *id)? {
                if let Some(metadata) = &table.native {
                    for (column, extra) in &metadata.columns {
                        if let Some((name, expression)) = &extra.default {
                            statements.push(super::default::statement(
                                table, column, name, expression, quoting,
                            )?);
                        }
                    }
                }
            }
            if statements.is_empty() {
                return Err("No imported default constraints are available to script. Refresh the actual database if necessary.".into());
            }
            Ok(default_header(statements.join("\n\n")))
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
            Ok(check_header(
                super::check::statements(table, check, quoting)?.join("\n\n"),
            ))
        }
        ObjectScript::Checks(id) => {
            let mut statements = Vec::new();
            for table in tables_for(schema, *id)? {
                if let Some(metadata) = &table.native {
                    for check in &metadata.checks {
                        statements.extend(super::check::statements(table, check, quoting)?);
                    }
                }
            }
            if statements.is_empty() {
                return Err("No imported check constraints are available to script. Refresh the actual database if necessary.".into());
            }
            Ok(check_header(statements.join("\n\n")))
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
            crate::ddl::object_script::generate(schema, SQL_SERVER, object, quoting)
        }
    }
}

fn check_header(text: String) -> String {
    format!(
        "-- Check constraints only; tables and objects referenced by their expressions must already exist.\n{SET_OPTIONS}\n\n{text}"
    )
}

fn default_header(text: String) -> String {
    format!(
        "-- Default constraints only; tables, columns and objects referenced by their expressions must already exist.\n{SET_OPTIONS}\n\n{text}"
    )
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
                statements.extend(super::trigger::statements(table, trigger, quoting)?);
            }
        }
    }
    if statements.is_empty() {
        return Err("No matching imported table triggers are available. Refresh the actual database if necessary.".into());
    }
    Ok(format!(
        "-- Table triggers only; target tables and all objects referenced by trigger bodies must already exist.\n-- Stored trigger bodies are preserved, not validated by the local SQL checker.\n\n{}",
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
                let model = Validated::new(&subset, SQL_SERVER)?;
                let group = model
                    .foreign_keys
                    .first()
                    .ok_or("Foreign key has no validated column mappings.")?;
                statements.extend(super::foreign_key::statements(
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
        "-- Foreign keys only; source/referenced tables and referenced primary or unique keys must already exist.\n{SET_OPTIONS}\n\n{}",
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
            Err("Imported SQL Server index metadata is missing.".into())
        } else {
            Ok(String::new())
        };
    };
    let mut statements = Vec::new();
    let mut disabled = Vec::new();
    let mut indexes = metadata
        .indexes
        .iter()
        .filter(|index| selected.is_none_or(|name| name == Some(index.name.as_str())))
        .collect::<Vec<_>>();
    // Primary XML indexes must precede their secondary indexes.
    indexes.sort_by_key(|index| index.xml_parent.is_some());
    for index in indexes {
        statements.push(super::index::statement(table, index, quoting)?);
        if index.disabled {
            disabled.push(super::index::disable(table, index, quoting)?);
        }
    }
    if metadata.fulltext.is_some() && selected.is_none_or(|name| name.is_none()) {
        statements.extend(super::fulltext::statements(table, quoting)?);
    }
    statements.extend(disabled);
    if selected.is_some() && statements.is_empty() {
        return Err("The index no longer exists.".into());
    }
    if statements.is_empty() {
        return Ok(String::new());
    }
    Ok(format!(
        "-- Index definitions only; table, referenced key/XML indexes, catalogs and filegroups must already exist.\n{SET_OPTIONS}\nSET ANSI_PADDING ON;\n\n{}",
        statements.join("\n\n")
    ))
}
