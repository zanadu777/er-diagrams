use super::identifier_quoting::IdentifierQuoting;
use crate::dbms::DatabaseSystem;
use crate::diagram::{Table, models::Schema};

#[derive(Clone, Debug)]
pub enum ObjectScript {
    Table(u64),
    Index(u64, Option<String>),
    Indexes(Option<u64>),
    Views,
    Check(u64, String),
    Checks(Option<u64>),
    Default(u64, String),
    Defaults(Option<u64>),
    ForeignKey(u64, String),
    ForeignKeys(Option<u64>),
    Key(u64, String),
    Keys(Option<u64>),
    Trigger(u64, String),
    Triggers(Option<u64>),
    Sequence(String),
    Sequences,
    Synonym(String),
    Synonyms,
    Catalog(crate::ddl::metadata::CatalogKind, Option<String>),
    Procedure(String),
    Procedures,
    Function(String),
    Functions,
}

/// Scripts an imported object. Table and view scripts are shared; every other object
/// type is delegated to the database system's own [`crate::dbms::Scripter::script_object`].
pub fn generate(
    schema: &Schema,
    system: &dyn DatabaseSystem,
    object: &ObjectScript,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    match object {
        ObjectScript::Table(id) => {
            find_table(schema, *id)?;
            super::check_lookup_values_support(schema, system, Some(*id))?;
            super::check_identity_support(schema, system, Some(*id))?;
            super::check_row_version_support(schema, system, Some(*id))?;
            let text = system.script_tables(schema, Some(*id), quoting)?;
            Ok(format!(
                "-- Selected table only; referenced tables must already exist with their required keys.\n{text}"
            ))
        }
        ObjectScript::Views => {
            if schema.views.is_empty() {
                return Err("There are no views to script.".into());
            }
            let text = system
                .ordered_views(schema)?
                .into_iter()
                .map(|view| {
                    let mut statements = vec![system.script_stored_view(view, quoting)?];
                    for trigger in &view.triggers {
                        if !trigger.unsupported.is_empty() {
                            return Err(format!(
                                "Cannot faithfully script trigger '{}' on view '{}': {}.",
                                trigger.name,
                                view.name,
                                trigger.unsupported.join("; ")
                            ));
                        }
                        let sql = trigger
                            .sql
                            .as_deref()
                            .filter(|sql| !sql.trim().is_empty())
                            .ok_or_else(|| {
                                format!(
                                    "The definition of trigger '{}' on view '{}' is unavailable.",
                                    trigger.name, view.name
                                )
                            })?;
                        statements.push(format!("{};", sql.trim_end().trim_end_matches(';')));
                    }
                    Ok::<String, String>(statements.join("\n\n"))
                })
                .collect::<Result<Vec<_>, _>>()?
                .join("\n\n");
            Ok(format!(
                "-- Stored view definitions; referenced objects must exist. Review dependency order before executing.\n{text}"
            ))
        }
        _ => system.script_object(schema, object, quoting),
    }
}

pub fn find_table(schema: &Schema, id: u64) -> Result<&Table, String> {
    schema
        .tables
        .iter()
        .find(|table| table.id == id)
        .ok_or_else(|| "The table no longer exists.".into())
}

/// The selected table, or every table when no id is given.
pub fn tables_for(schema: &Schema, id: Option<u64>) -> Result<Vec<&Table>, String> {
    match id {
        Some(id) => Ok(vec![find_table(schema, id)?]),
        None => Ok(schema.tables.iter().collect()),
    }
}

/// A schema containing only one imported foreign key and the tables it connects.
pub fn foreign_key_schema(
    schema: &Schema,
    table: &Table,
    key: &str,
    name: &str,
) -> Result<Schema, String> {
    let links = schema
        .relationships
        .iter()
        .filter(|link| {
            link.from_table == table.id
                && link
                    .foreign_key
                    .as_ref()
                    .is_some_and(|part| part.group == key)
        })
        .cloned()
        .collect::<Vec<_>>();
    if links.is_empty() {
        return Err(format!(
            "Foreign key '{name}' has missing column mappings; refresh the database."
        ));
    }
    Ok(Schema {
        tables: schema
            .tables
            .iter()
            .filter(|entry| {
                entry.id == table.id || links.iter().any(|link| link.to_table == entry.id)
            })
            .cloned()
            .collect(),
        relationships: links,
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        views: Vec::new(),
        refresh_baseline: None,
        island_names: Vec::new(),
    })
}
