//! DuckDB file databases.
pub mod import;
mod native_types;
mod parser;
pub mod query;
pub mod round_trip;
mod script;

use crate::dbms::{Capabilities, DatabaseSystem, Dialect, SchemaImporter, Scripter};
use crate::ddl::{Validated, identifier_quoting::IdentifierQuoting, object_script::ObjectScript};
use crate::diagram::{
    Column,
    models::{DatabaseSource, Dbms, Schema},
};
use crate::import::ImportPreview;
use crate::physical_generation::LogicalKind;
use crate::vault::Profile;
use std::path::PathBuf;

pub struct DuckDb;

impl Dialect for DuckDb {
    fn dbms(&self) -> Dbms {
        Dbms::DuckDb
    }
    fn native_type_choices(&self) -> &'static [crate::dbms::NativeTypeChoice] {
        native_types::CHOICES
    }
    fn imported_logical_type(&self, native: &str) -> Option<String> {
        Some(import::logical_type(native))
    }
    fn supports_mapped_decimal(&self, base: &str) -> bool {
        matches!(base, "DECIMAL" | "NUMERIC")
    }
    fn schema_qualified_tables(&self) -> bool {
        true
    }
    fn default_schema(&self) -> Option<&'static str> {
        Some("main")
    }
    fn reserved_words(&self) -> &'static str {
        "SELECT FROM WHERE TABLE ORDER GROUP BY USER INDEX PRIMARY KEY"
    }
    fn type_declaration(&self, column: &Column) -> Result<String, String> {
        if column.data_type.trim().is_empty() || column.data_type.contains('\0') {
            return Err("Invalid DuckDB column type.".into());
        }
        Ok(column.data_type.clone())
    }
    fn native_type(
        &self,
        kind: LogicalKind,
        decimal: Option<(u8, u8)>,
        _length: Option<u32>,
    ) -> String {
        match kind {
            LogicalKind::Text => "VARCHAR".into(),
            LogicalKind::Date => "DATE".into(),
            LogicalKind::Time => "TIME".into(),
            LogicalKind::DateTime => "TIMESTAMP".into(),
            LogicalKind::Uuid => "UUID".into(),
            LogicalKind::Integer => "BIGINT".into(),
            LogicalKind::Boolean => "BOOLEAN".into(),
            LogicalKind::Real => "DOUBLE".into(),
            LogicalKind::Binary => "BLOB".into(),
            LogicalKind::Decimal => decimal
                .map(|(p, s)| format!("DECIMAL({p},{s})"))
                .unwrap_or_else(|| "DECIMAL".into()),
        }
    }
    fn sql_parser(&self) -> &'static dyn sqlparser::dialect::Dialect {
        &sqlparser::dialect::DuckDbDialect {}
    }
    fn check_syntax(&self, _sql: &str) -> Vec<crate::dbms::syntax::Diagnostic> {
        Vec::new()
    }
    fn highlight_functions(&self) -> &'static [&'static str] {
        &[]
    }
    fn highlight_keywords(&self) -> &'static [&'static str] {
        &[]
    }
    fn query_tab_note(&self) -> Option<&'static str> {
        Some("Execute one DuckDB statement at a time.")
    }
}
impl Scripter for DuckDb {
    fn create_script(
        &self,
        model: &Validated<'_>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script::generate(model, quoting)
    }
    fn database_creation_note(&self) -> Option<&'static str> {
        Some("DuckDB stores text as UTF-8. Default collation is a running database-instance setting, not a persistent database-file setting; collations can also be specified per column.")
    }
    fn database_creation_status_extras(&self) -> &'static [(&'static str, &'static str)] {
        &[("Encoding", "UTF-8"), ("Collation", "Instance or column setting")]
    }
    fn database_creation_script(
        &self, name: &str, options: &crate::dbms::DatabaseCreationOptions, schema: &Schema, objects: &str,
    ) -> Result<Option<String>, String> {
        self.validate_database_creation_options(options)?;
        crate::dbms::creation_name(name, "DuckDB")?;
        crate::dbms::validate_modeled_creation(schema, "DuckDB")?;
        let commented = crate::dbms::comment_creation_statements(objects);
        Ok(Some(format!(
            "-- Create a new DuckDB file with a DuckDB client, then connect to that file.\n\
             -- Suggested database name: {name} (choose an appropriate .duckdb filename).\n\
             -- The application opens existing files only; do not select an existing database for creation.\n\
             -- Remove the '-- ' prefix below and execute each statement separately.\n{commented}"
        )))
    }
    fn script_tables(
        &self,
        schema: &Schema,
        selected: Option<u64>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script::generate_selected(schema, quoting, selected)
    }
    fn ordered_views<'a>(
        &self,
        schema: &'a Schema,
    ) -> Result<Vec<&'a crate::diagram::models::DatabaseView>, String> {
        script::ordered_views(schema)
    }
    fn script_object(
        &self,
        schema: &Schema,
        object: &ObjectScript,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script::generate_object(schema, object, quoting)
    }
}
impl SchemaImporter for DuckDb {
    fn import(
        &self,
        source: &DatabaseSource,
        _: Option<&Profile>,
    ) -> Result<ImportPreview, String> {
        match source {
            DatabaseSource::DuckDb { path } => import::infer_file(path),
            _ => Err("The source is not a DuckDB database.".into()),
        }
    }
}
impl DatabaseSystem for DuckDb {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            file_extensions: &["duckdb", "ddb", "db"],
            query_tabs: true,
            ..Default::default()
        }
    }
    fn file_source(&self, path: PathBuf) -> Option<DatabaseSource> {
        Some(DatabaseSource::DuckDb { path })
    }
    fn query_backend(
        &self,
        source: &DatabaseSource,
        _: Option<Profile>,
    ) -> Option<Box<dyn crate::dbms::query::QueryBackend>> {
        match source {
            DatabaseSource::DuckDb { path } => Some(Box::new(query::Backend::new(path.clone()))),
            _ => None,
        }
    }
}
