//! GlueSQL databases using the Redb storage backend.
mod import;
mod native_types;
mod query;
mod script;

use crate::dbms::{Capabilities, DatabaseSystem, Dialect, SchemaImporter, Scripter};
use crate::ddl::{Validated, identifier_quoting::IdentifierQuoting};
use crate::diagram::{
    Column,
    models::{DatabaseSource, Dbms, Schema},
};
use crate::import::ImportPreview;
use crate::physical_generation::LogicalKind;
use crate::vault::Profile;
use std::path::PathBuf;

pub struct GlueSql;

impl Dialect for GlueSql {
    fn dbms(&self) -> Dbms {
        Dbms::GlueSql
    }
    fn native_type_choices(&self) -> &'static [crate::dbms::NativeTypeChoice] {
        native_types::CHOICES
    }
    fn imported_logical_type(&self, native: &str) -> Option<String> {
        native.trim().eq_ignore_ascii_case("INET").then(|| "TEXT".into())
    }
    fn reserved_words(&self) -> &'static str {
        "SELECT FROM WHERE TABLE ORDER GROUP BY USER INDEX PRIMARY KEY"
    }
    fn type_declaration(&self, column: &Column) -> Result<String, String> {
        if column.data_type.trim().is_empty() || column.data_type.contains('\0') {
            return Err("Invalid GlueSQL column type.".into());
        }
        Ok(column.data_type.clone())
    }
    fn native_type(&self, kind: LogicalKind, _: Option<(u8, u8)>, _: Option<u32>) -> String {
        match kind {
            LogicalKind::Text => "TEXT",
            LogicalKind::Date => "DATE",
            LogicalKind::Time => "TIME",
            LogicalKind::DateTime => "TIMESTAMP",
            LogicalKind::Uuid => "UUID",
            LogicalKind::Integer => "INT",
            LogicalKind::Boolean => "BOOLEAN",
            LogicalKind::Real => "FLOAT",
            LogicalKind::Binary => "BYTEA",
            LogicalKind::Decimal => "DECIMAL",
        }
        .into()
    }
    fn sql_parser(&self) -> &'static dyn sqlparser::dialect::Dialect {
        &sqlparser::dialect::GenericDialect {}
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
        Some("SQL can change the database. Transactions must begin and end in the same execution.")
    }
}

impl Scripter for GlueSql {
    fn create_script(
        &self,
        model: &Validated<'_>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script::generate(model, quoting, None)
    }
    fn database_creation_note(&self) -> Option<&'static str> {
        Some("GlueSQL Redb does not expose database-wide encoding or collation creation settings.")
    }
    fn database_creation_status_extras(&self) -> &'static [(&'static str, &'static str)] {
        &[("Encoding", "Not configurable"), ("Collation", "Not configurable")]
    }
    fn database_creation_script(
        &self, name: &str, options: &crate::dbms::DatabaseCreationOptions, schema: &Schema, objects: &str,
    ) -> Result<Option<String>, String> {
        self.validate_database_creation_options(options)?;
        crate::dbms::creation_name(name, "GlueSQL")?;
        crate::dbms::validate_modeled_creation(schema, "GlueSQL")?;
        if schema.tables.iter().any(|table| table.schema_name.as_deref().is_some_and(|name| !name.is_empty())) {
            return Err("Full GlueSQL database creation cannot script schema-qualified tables.".into());
        }
        let commented = crate::dbms::comment_creation_statements(objects);
        Ok(Some(format!(
            "-- Create a new GlueSQL 0.21 Redb file using RedbStorage::new with a non-existing file path.\n\
             -- Suggested database name: {name} (choose an appropriate .redb filename).\n\
             -- The application opens existing files only. Do not initialize or overwrite an existing file.\n\
             -- Connect to the new file, remove the '-- ' prefix below, and execute the statements in order.\n{commented}"
        )))
    }
    fn script_tables(
        &self,
        schema: &Schema,
        selected: Option<u64>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        let model = Validated::new(schema, self)?;
        script::generate(&model, quoting, selected)
    }
}

impl SchemaImporter for GlueSql {
    fn import(
        &self,
        source: &DatabaseSource,
        _: Option<&Profile>,
    ) -> Result<ImportPreview, String> {
        match source {
            DatabaseSource::GlueSql { path } => import::infer_file(path),
            _ => Err("The source is not a GlueSQL Redb database.".into()),
        }
    }
}

impl DatabaseSystem for GlueSql {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            file_extensions: &["redb"],
            query_tabs: true,
            ..Default::default()
        }
    }
    fn file_source(&self, path: PathBuf) -> Option<DatabaseSource> {
        Some(DatabaseSource::GlueSql { path })
    }
    fn query_backend(
        &self,
        source: &DatabaseSource,
        _: Option<Profile>,
    ) -> Option<Box<dyn crate::dbms::query::QueryBackend>> {
        match source {
            DatabaseSource::GlueSql { path } => Some(Box::new(query::Backend::new(path.clone()))),
            _ => None,
        }
    }
}
