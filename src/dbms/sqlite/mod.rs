//! SQLite.

pub mod dialect;
pub mod import;
mod native_types;
pub mod query;
pub mod script;
pub mod spatialite;
pub mod syntax;

use std::path::PathBuf;

use crate::dbms::{Capabilities, DatabaseSystem, Dialect, SchemaImporter, Scripter};
use crate::ddl::{
    TypeSyntax, Validated, identifier_quoting::IdentifierQuoting, object_script::ObjectScript,
    parse_type, with_length,
};
use crate::diagram::Column;
use crate::diagram::models::{DatabaseSource, Dbms, Schema};
use crate::import::ImportPreview;
use crate::physical_generation::LogicalKind;
use crate::vault::Profile;

pub struct Sqlite;

/// The SQLite dialect for code that is inherently SQLite-specific.
pub const SQLITE: &Sqlite = &Sqlite;

impl Dialect for Sqlite {
    fn dbms(&self) -> Dbms {
        Dbms::Sqlite
    }

    fn native_type_choices(&self) -> &'static [crate::dbms::NativeTypeChoice] {
        native_types::CHOICES
    }

    fn imported_logical_type(&self, native: &str) -> Option<String> {
        Some(import::logical_type(native).0)
    }

    fn reserved_words(&self) -> &'static str {
        dialect::RESERVED
    }

    fn identifier_quotes(&self) -> &'static [u8] {
        b"[\"`"
    }

    fn check_table_name(&self, name: &str) -> Result<(), String> {
        if name.to_ascii_lowercase().starts_with("sqlite_") {
            return Err(format!("Table name '{name}' is reserved by SQLite."));
        }
        Ok(())
    }

    fn implicit_qualifier(&self) -> Option<&'static str> {
        Some("main")
    }

    fn type_declaration(&self, column: &Column) -> Result<String, String> {
        let parsed = parse_type(column, TypeSyntax::default(), self)?;
        Ok(with_length(parsed.raw, column.length))
    }

    fn native_type(
        &self,
        kind: LogicalKind,
        decimal: Option<(u8, u8)>,
        length: Option<u32>,
    ) -> String {
        match kind {
            LogicalKind::Text => length
                .map(|n| format!("VARCHAR({n})"))
                .unwrap_or_else(|| "TEXT".into()),
            LogicalKind::Date | LogicalKind::Time | LogicalKind::DateTime | LogicalKind::Uuid => {
                "TEXT".into()
            }
            LogicalKind::Integer | LogicalKind::Boolean => "INTEGER".into(),
            LogicalKind::Decimal => decimal
                .map(|(precision, scale)| format!("DECIMAL({precision},{scale})"))
                .unwrap_or_else(|| "DECIMAL".into()),
            LogicalKind::Real => "REAL".into(),
            LogicalKind::Binary => length
                .map(|n| format!("BLOB({n})"))
                .unwrap_or_else(|| "BLOB".into()),
        }
    }

    fn sql_parser(&self) -> &'static dyn sqlparser::dialect::Dialect {
        &sqlparser::dialect::SQLiteDialect {}
    }

    fn check_syntax(&self, sql: &str) -> Vec<crate::dbms::syntax::Diagnostic> {
        syntax::check_all(sql)
    }

    fn highlight_functions(&self) -> &'static [&'static str] {
        &dialect::HIGHLIGHT_FUNCTIONS
    }

    fn highlight_keywords(&self) -> &'static [&'static str] {
        &dialect::HIGHLIGHT_KEYWORDS
    }
}

impl Scripter for Sqlite {
    fn create_script(
        &self,
        model: &Validated<'_>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script::model::generate(model, quoting)
    }

    fn database_creation_fields(&self) -> &'static [crate::dbms::DatabaseCreationField] {
        &[crate::dbms::DatabaseCreationField { key: "encoding", label: "Encoding" }]
    }

    fn database_creation_choices(&self, key: &str) -> &'static [&'static str] {
        if key == "encoding" {
            &["UTF-8", "UTF-16", "UTF-16le", "UTF-16be"]
        } else {
            &[]
        }
    }

    fn database_creation_note(&self) -> Option<&'static str> {
        Some("SQLite encoding is fixed when the database is first created. Collation is selected per column or expression, not per database.")
    }

    fn database_creation_status_extras(&self) -> &'static [(&'static str, &'static str)] {
        &[("Collation", "Per column or expression")]
    }

    fn validate_database_creation_options(&self, options: &crate::dbms::DatabaseCreationOptions) -> Result<(), String> {
        for (key, value) in options {
            if key != "encoding" {
                return Err(format!("Unknown SQLite database creation option '{key}'."));
            }
            if !self.database_creation_choices(key).contains(&value.as_str()) {
                return Err("SQLite encoding must be UTF-8, UTF-16, UTF-16le or UTF-16be.".into());
            }
        }
        Ok(())
    }

    fn database_creation_script(
        &self,
        _name: &str,
        options: &crate::dbms::DatabaseCreationOptions,
        schema: &Schema,
        objects: &str,
    ) -> Result<Option<String>, String> {
        self.validate_database_creation_options(options)?;
        if !schema.views.is_empty() || !schema.procedures.is_empty() || !schema.functions.is_empty()
            || !schema.sequences.is_empty() || !schema.synonyms.is_empty() || !schema.catalog.is_empty()
            || schema.tables.iter().any(|table| table.native.is_some())
        {
            return Err("Full SQLite database creation for models with imported tables, views, routines, sequences or catalog objects is not yet supported.".into());
        }
        if schema.tables.iter().any(|table| table.schema_name.as_deref().is_some_and(|name| !name.eq_ignore_ascii_case("main"))) {
            return Err("Full SQLite database creation cannot script tables in an attached database.".into());
        }
        let mut statements = String::new();
        if let Some(encoding) = options.get("encoding") {
            statements.push_str(&format!("PRAGMA encoding = '{encoding}';\n\n"));
        }
        statements.push_str(objects);
        let commented = statements.split(['\r', '\n'])
            .map(|line| format!("-- {line}"))
            .collect::<Vec<_>>().join("\n");
        Ok(Some(format!(
            "-- Create and connect to a new, uninitialized SQLite database file before running this script.\n\
             -- The filename must be chosen separately; SQLite does not create database files with CREATE DATABASE.\n\
             -- Remove the '-- ' prefix below and execute the statements in order on that connection.\n\
             -- Encoding cannot be changed after database initialization; SQLite silently ignores later changes.\n{commented}",
        )))
    }

    fn script_tables(
        &self,
        schema: &Schema,
        selected: Option<u64>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script::table::generate_selected(&script::native(schema), quoting, selected)
    }

    fn script_object(
        &self,
        schema: &Schema,
        object: &ObjectScript,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script::object::generate(&script::native(schema), object, quoting)
    }
}

impl SchemaImporter for Sqlite {
    fn import(
        &self,
        source: &DatabaseSource,
        _profile: Option<&Profile>,
    ) -> Result<ImportPreview, String> {
        match source {
            DatabaseSource::Sqlite { path } => import::infer_file(path),
            _ => Err("The source is not a SQLite database.".into()),
        }
    }
}

impl DatabaseSystem for Sqlite {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            file_extensions: &["db", "sqlite", "sqlite3"],
            detailed_metadata: true,
            query_tabs: true,
            ..Capabilities::default()
        }
    }

    fn query_backend(
        &self,
        source: &DatabaseSource,
        _profile: Option<Profile>,
    ) -> Option<Box<dyn crate::dbms::query::QueryBackend>> {
        match source {
            DatabaseSource::Sqlite { path } => {
                Some(Box::new(query::SqliteBackend::new(path.clone())))
            }
            _ => None,
        }
    }

    fn row_count_backend(
        &self,
        source: &DatabaseSource,
        _profile: Option<Profile>,
    ) -> Option<Box<dyn crate::dbms::query::QueryBackend>> {
        match source {
            DatabaseSource::Sqlite { path } => {
                Some(Box::new(query::SqliteBackend::read_only(path.clone())))
            }
            _ => None,
        }
    }

    fn file_source(&self, path: PathBuf) -> Option<DatabaseSource> {
        Some(DatabaseSource::Sqlite { path })
    }
}
