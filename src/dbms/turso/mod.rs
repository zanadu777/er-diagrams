//! Local Turso database files.
pub(crate) mod import;
mod indexes;
pub(crate) mod metadata_connection;
pub(crate) mod query;
pub mod remote_protocol;
pub mod remote_transport;

use crate::dbms::{Capabilities, DatabaseSystem, Dialect, SchemaImporter, Scripter};
use crate::ddl::{Validated, identifier_quoting::IdentifierQuoting, object_script::ObjectScript};
use crate::diagram::{
    Column,
    models::{DatabaseSource, Dbms, Schema},
};
use crate::import::ImportPreview;
use crate::physical_generation::LogicalKind;
use crate::vault::Profile;
use std::path::{Path, PathBuf};

pub struct Turso;

impl Dialect for Turso {
    fn dbms(&self) -> Dbms {
        Dbms::Turso
    }
    fn native_type_choices(&self) -> &'static [crate::dbms::NativeTypeChoice] {
        super::sqlite::SQLITE.native_type_choices()
    }
    fn imported_logical_type(&self, native: &str) -> Option<String> {
        super::sqlite::SQLITE.imported_logical_type(native)
    }
    fn reserved_words(&self) -> &'static str {
        super::sqlite::SQLITE.reserved_words()
    }
    fn identifier_quotes(&self) -> &'static [u8] {
        b"[\"`"
    }
    fn type_declaration(&self, column: &Column) -> Result<String, String> {
        super::sqlite::SQLITE.type_declaration(column)
    }
    fn native_type(
        &self,
        kind: LogicalKind,
        decimal: Option<(u8, u8)>,
        length: Option<u32>,
    ) -> String {
        super::sqlite::SQLITE.native_type(kind, decimal, length)
    }
    fn sql_parser(&self) -> &'static dyn sqlparser::dialect::Dialect {
        &sqlparser::dialect::SQLiteDialect {}
    }
    fn check_syntax(&self, _: &str) -> Vec<crate::dbms::syntax::Diagnostic> {
        Vec::new()
    }
    fn highlight_functions(&self) -> &'static [&'static str] {
        &[]
    }
    fn highlight_keywords(&self) -> &'static [&'static str] {
        &[]
    }
    fn query_tab_note(&self) -> Option<&'static str> {
        Some("Local Turso queries can modify the database; execute one statement at a time.")
    }
}
impl Scripter for Turso {
    fn create_script(
        &self,
        model: &Validated<'_>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script_schema(model.schema, None, quoting, "turso")
    }
    fn database_creation_note(&self) -> Option<&'static str> {
        Some("Turso uses UTF-8 for text; collation is selected per column or expression, not per database.")
    }
    fn database_creation_status_extras(&self) -> &'static [(&'static str, &'static str)] {
        &[("Encoding", "UTF-8"), ("Collation", "Per column or expression")]
    }
    fn database_creation_script(
        &self,
        _name: &str,
        options: &crate::dbms::DatabaseCreationOptions,
        schema: &Schema,
        objects: &str,
    ) -> Result<Option<String>, String> {
        self.validate_database_creation_options(options)?;
        validate_modeled_database_creation(schema, "local Turso")?;
        let commented = objects.split(['\r', '\n'])
            .map(|line| format!("-- {line}"))
            .collect::<Vec<_>>().join("\n");
        Ok(Some(format!(
            "-- Create and connect to a new local Turso database file using a compatible tool.\n\
             -- The filename must be chosen separately; Turso does not create database files with CREATE DATABASE.\n\
             -- Remove the '-- ' prefix below and execute each statement separately on that connection.\n{commented}",
        )))
    }
    fn script_tables(
        &self,
        schema: &Schema,
        selected: Option<u64>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script_schema(schema, selected, quoting, "turso")
    }
    fn script_object(
        &self,
        schema: &Schema,
        object: &ObjectScript,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script_object_schema(schema, object, quoting, "turso")
    }
}

pub(crate) fn validate_modeled_database_creation(schema: &Schema, label: &str) -> Result<(), String> {
    crate::dbms::validate_modeled_creation(schema, label)?;
    if schema.tables.iter().any(|table| table.schema_name.as_deref().is_some_and(|name| !name.eq_ignore_ascii_case("main"))) {
        return Err(format!("Full {label} database creation cannot script tables in an attached database."));
    }
    Ok(())
}

fn validate_script_snapshot(schema: &Schema, native_dialect: &str) -> Result<(), String> {
    let has_imported_tables = schema.tables.iter().any(|table| {
        table.native.as_ref().is_some_and(|metadata| {
            matches!(metadata.dialect.as_str(), "sqlite" | "turso" | "libsql")
                && (metadata.dialect == native_dialect
                    || matches!(native_dialect, "turso" | "libsql"))
        })
    });
    if has_imported_tables
        && schema.refresh_baseline.as_deref() != Some(schema.definition_key(true).as_str())
    {
        return Err(format!(
            "Imported {native_dialect} tables have been edited; their stored definitions cannot be rewritten safely."
        ));
    }
    if let Some((table, metadata)) = schema.tables.iter().filter_map(|table| {
        table.native.as_ref().filter(|metadata| {
            matches!(metadata.dialect.as_str(), "sqlite" | "turso" | "libsql")
                && !metadata.unsupported.is_empty()
        }).map(|metadata| (table, metadata))
    }).next() {
        return Err(format!(
            "Cannot faithfully script '{}': {}.",
            table.name,
            metadata.unsupported.join("; ")
        ));
    }
    Ok(())
}

pub(crate) fn script_schema(
    schema: &Schema,
    selected: Option<u64>,
    quoting: IdentifierQuoting,
    native_dialect: &str,
) -> Result<String, String> {
    validate_script_snapshot(schema, native_dialect)?;
    let schema = super::sqlite::script::native(schema);
    super::sqlite::script::table::generate_selected(&schema, quoting, selected)
}

pub(crate) fn script_object_schema(
    schema: &Schema,
    object: &ObjectScript,
    quoting: IdentifierQuoting,
    native_dialect: &str,
) -> Result<String, String> {
    validate_script_snapshot(schema, native_dialect)?;
    let schema = super::sqlite::script::native(schema);
    super::sqlite::script::object::generate(&schema, object, quoting)
}
impl SchemaImporter for Turso {
    fn import(
        &self,
        source: &DatabaseSource,
        _: Option<&Profile>,
    ) -> Result<ImportPreview, String> {
        match source {
            DatabaseSource::Turso { path } => import::infer_file(path),
            _ => Err("The source is not a local Turso database.".into()),
        }
    }
}
impl DatabaseSystem for Turso {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            file_extensions: &["turso", "db", "sqlite", "sqlite3"],
            detailed_metadata: true,
            query_tabs: true,
            ..Default::default()
        }
    }
    fn file_source(&self, path: PathBuf) -> Option<DatabaseSource> {
        Some(DatabaseSource::Turso { path })
    }
    fn query_backend(
        &self,
        source: &DatabaseSource,
        _: Option<Profile>,
    ) -> Option<Box<dyn crate::dbms::query::QueryBackend>> {
        match source {
            DatabaseSource::Turso { path } => Some(Box::new(query::Backend::new(path.clone()))),
            _ => None,
        }
    }
    fn row_count_backend(
        &self,
        source: &DatabaseSource,
        _: Option<Profile>,
    ) -> Option<Box<dyn crate::dbms::query::QueryBackend>> {
        match source {
            DatabaseSource::Turso { path } => {
                Some(Box::new(query::Backend::read_only(path.clone())))
            }
            _ => None,
        }
    }
}

fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())
}

fn sqlite_quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

async fn open(path: &Path) -> Result<::turso::Connection, String> {
    open_with_mode(path, true).await
}

async fn open_with_mode(path: &Path, read_only: bool) -> Result<::turso::Connection, String> {
    if !path.is_file() {
        return Err(format!(
            "Turso database '{}' does not exist.",
            path.display()
        ));
    }
    let path_str = path.to_str().ok_or("Turso requires a Unicode file path.")?;
    let db = ::turso::Builder::new_local(path_str)
        .read_only(read_only)
        .build()
        .await
        .map_err(|error| {
            format!(
                "Could not open Turso database '{}': {error}",
                path.display()
            )
        })?;
    db.connect().map_err(|error| error.to_string())
}
