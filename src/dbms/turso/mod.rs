//! Local Turso database files.
pub(crate) mod import;
mod indexes;
pub(crate) mod metadata_connection;
pub(crate) mod query;
pub mod remote_protocol;
pub mod remote_transport;

use crate::dbms::{Capabilities, DatabaseSystem, Dialect, SchemaImporter, Scripter};
use crate::ddl::{Validated, identifier_quoting::IdentifierQuoting};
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
    fn create_script(&self, _: &Validated<'_>, _: IdentifierQuoting) -> Result<String, String> {
        Err("Turso schema scripting is not yet supported.".into())
    }
    fn script_tables(
        &self,
        _: &Schema,
        _: Option<u64>,
        _: IdentifierQuoting,
    ) -> Result<String, String> {
        Err("Turso table scripting is not yet supported.".into())
    }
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
