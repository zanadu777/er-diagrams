use super::{Validated, identifier_quoting::IdentifierQuoting};
use crate::diagram::{
    Table,
    models::{Dbms, Schema},
};

#[derive(Clone, Debug)]
pub enum ObjectScript {
    Table(u64),
    Index(u64, Option<String>),
    Indexes(Option<u64>),
    Views,
}

pub fn generate(
    schema: &Schema,
    dbms: Dbms,
    object: &ObjectScript,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    match object {
        ObjectScript::Table(id) => {
            find_table(schema, *id)?;
            let text = match dbms {
                Dbms::SqlServer => {
                    super::table_script::generate_selected(schema, quoting, Some(*id))
                }
                Dbms::Sqlite => super::sqlite::generate_selected(
                    &Validated::new(schema, dbms)?,
                    quoting,
                    Some(*id),
                ),
            }?;
            Ok(format!(
                "-- Selected table only; referenced tables must already exist with their required keys.\n{text}"
            ))
        }
        ObjectScript::Index(id, name) => {
            require_sql_server(dbms)?;
            let table = find_table(schema, *id)?;
            script_indexes(table, Some(name.as_deref()), quoting)
        }
        ObjectScript::Indexes(id) => {
            require_sql_server(dbms)?;
            if let Some(id) = id {
                find_table(schema, *id)?;
            }
            let scripts = schema
                .tables
                .iter()
                .filter(|table| id.is_none_or(|id| table.id == id))
                .map(|table| script_indexes(table, None, quoting))
                .collect::<Result<Vec<_>, _>>()?;
            let script = scripts
                .into_iter()
                .filter(|script| !script.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
            if script.is_empty() {
                return Err("No imported indexes are available to script. Refresh the actual database if necessary.".into());
            }
            Ok(script)
        }
        ObjectScript::Views => {
            if schema.views.is_empty() {
                return Err("There are no views to script.".into());
            }
            let definitions = schema
                .views
                .iter()
                .map(|view| {
                    view.definition.clone().ok_or_else(|| {
                        format!(
                            "The definition of view '{}' is encrypted or inaccessible.",
                            view.name
                        )
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            let text = if dbms == Dbms::SqlServer {
                definitions
                    .iter()
                    .map(|definition| {
                        format!("EXEC({});", super::table_script::literal(definition))
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n")
            } else {
                definitions.join(";\n\n")
            };
            Ok(format!(
                "-- Stored view definitions; referenced objects must exist. Review dependency order before executing.\n{text}"
            ))
        }
    }
}

fn require_sql_server(dbms: Dbms) -> Result<(), String> {
    if dbms != Dbms::SqlServer {
        return Err("Detailed index scripting is currently available only for SQL Server.".into());
    }
    Ok(())
}

fn find_table(schema: &Schema, id: u64) -> Result<&Table, String> {
    schema
        .tables
        .iter()
        .find(|table| table.id == id)
        .ok_or_else(|| "The table no longer exists.".into())
}

fn script_indexes(
    table: &Table,
    selected: Option<Option<&str>>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let Some(metadata) = &table.sql_server else {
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
        statements.push(super::index_script::statement(table, index, quoting)?);
        if index.disabled {
            disabled.push(super::index_script::disable(table, index, quoting)?);
        }
    }
    if metadata.fulltext.is_some() && selected.is_none_or(|name| name.is_none()) {
        statements.extend(super::fulltext_script::statements(table, quoting)?);
    }
    statements.extend(disabled);
    if selected.is_some() && statements.is_empty() {
        return Err("The index no longer exists.".into());
    }
    if statements.is_empty() {
        return Ok(String::new());
    }
    Ok(format!(
        "-- Index definitions only; table, referenced key/XML indexes, catalogs and filegroups must already exist.\nSET ANSI_NULLS ON;\nSET QUOTED_IDENTIFIER ON;\nSET ANSI_PADDING ON;\n\n{}",
        statements.join("\n\n")
    ))
}
