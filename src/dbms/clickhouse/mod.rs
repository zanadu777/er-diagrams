//! ClickHouse HTTP integration.
pub mod dialect;
pub mod import;
mod native_types;
pub mod query;
pub mod script;
pub mod syntax;
pub mod transport;

use crate::dbms::{Capabilities, DatabaseSystem, Dialect, SchemaImporter, Scripter};
use crate::ddl::{Validated, identifier_quoting::IdentifierQuoting};
use crate::diagram::{
    Column,
    models::{DatabaseSource, Dbms, Schema},
};
use crate::import::ImportPreview;
use crate::physical_generation::LogicalKind;
use crate::vault::Profile;

pub struct ClickHouse;

impl Dialect for ClickHouse {
    fn dbms(&self) -> Dbms {
        Dbms::ClickHouse
    }
    fn native_type_choices(&self) -> &'static [crate::dbms::NativeTypeChoice] {
        native_types::CHOICES
    }
    fn imported_logical_type(&self, native: &str) -> Option<String> {
        Some(import::metadata::logical_type(native).into())
    }
    fn supports_mapped_decimal(&self, base: &str) -> bool {
        matches!(base, "DECIMAL" | "NUMERIC")
    }
    fn validate_mapped_type(&self, native: &str, base: &str) -> Result<(), String> {
        if matches!(base, "DECIMAL" | "NUMERIC") {
            let parameters = native.split_once('(').and_then(|(_, value)| value.strip_suffix(')'));
            let values = parameters.and_then(|value| value.split_once(','));
            let valid = values.and_then(|(precision, scale)| {
                let precision = precision.trim().parse::<u8>().ok()?;
                let scale = scale.trim().parse::<u8>().ok()?;
                Some((1..=76).contains(&precision) && scale <= precision)
            }).unwrap_or(false);
            if !valid {
                return Err(format!("'{native}' requires precision and scale in ClickHouse."));
            }
        } else if base == "FIXEDSTRING" {
            let valid = native.split_once('(').and_then(|(_, value)| value.strip_suffix(')'))
                .and_then(|value| value.trim().parse::<u32>().ok()).is_some_and(|size| size > 0);
            if !valid {
                return Err(format!("'{native}' requires a positive size in ClickHouse."));
            }
        }
        Ok(())
    }
    fn mapped_length_limit(&self, kind: LogicalKind, base: &str) -> Option<u32> {
        (matches!(kind, LogicalKind::Text | LogicalKind::Binary) && base == "FIXEDSTRING").then_some(u32::MAX)
    }
    fn reserved_words(&self) -> &'static str {
        dialect::RESERVED
    }
    fn quote_identifier(&self, name: &str) -> String {
        format!("`{}`", name.replace('`', "``"))
    }
    fn identifier_quotes(&self) -> &'static [u8] {
        b"`\""
    }
    fn case_sensitive_names(&self) -> bool {
        true
    }
    fn type_declaration(&self, column: &Column) -> Result<String, String> {
        let declaration = dialect::type_declaration(column)?;
        let base = declaration.split('(').next().unwrap_or(&declaration).trim().to_ascii_uppercase();
        self.validate_mapped_type(&declaration, &base)?;
        Ok(declaration)
    }
    fn native_type(
        &self,
        kind: LogicalKind,
        decimal: Option<(u8, u8)>,
        _length: Option<u32>,
    ) -> String {
        dialect::native_type(kind, decimal)
    }
    fn supports_logical_length(&self, kind: LogicalKind, _length: u32) -> bool {
        !matches!(kind, LogicalKind::Text | LogicalKind::Binary)
    }
    fn default_column_type(&self) -> &'static str {
        "String"
    }
    fn default_key_type(&self) -> Option<&'static str> {
        Some("UInt64")
    }
    fn sql_parser(&self) -> &'static dyn sqlparser::dialect::Dialect {
        &sqlparser::dialect::ClickHouseDialect {}
    }
    fn check_syntax(&self, sql: &str) -> Vec<crate::dbms::syntax::Diagnostic> {
        syntax::check_all(sql)
    }
    fn highlight_functions(&self) -> &'static [&'static str] {
        dialect::FUNCTIONS
    }
    fn highlight_keywords(&self) -> &'static [&'static str] {
        dialect::KEYWORDS
    }
    fn query_tab_note(&self) -> Option<&'static str> {
        Some(
            "ClickHouse HTTP executes one statement per request; transactions and persistent session state are not supported.",
        )
    }
}

impl Scripter for ClickHouse {
    fn create_script(
        &self,
        model: &Validated<'_>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script::tables(model.schema, None, quoting, self)
    }
    fn database_creation_note(&self) -> Option<&'static str> {
        Some("ClickHouse strings are stored as bytes; encoding and collation are not database-wide settings. Collation can be specified for ORDER BY.")
    }
    fn database_creation_status_extras(&self) -> &'static [(&'static str, &'static str)] {
        &[("Encoding", "Bytes"), ("Collation", "Per ORDER BY")]
    }
    fn database_creation_script(
        &self,
        name: &str,
        options: &crate::dbms::DatabaseCreationOptions,
        schema: &Schema,
        objects: &str,
    ) -> Result<Option<String>, String> {
        self.validate_database_creation_options(options)?;
        if name.trim().is_empty() || name.chars().any(|c| c.is_control() || matches!(c, '\\' | '`')) {
            return Err("ClickHouse database name must be nonempty and cannot contain control characters, backslashes or backticks.".into());
        }
        if !schema.views.is_empty() || !schema.procedures.is_empty() || !schema.functions.is_empty()
            || !schema.sequences.is_empty() || !schema.synonyms.is_empty() || !schema.catalog.is_empty()
            || schema.tables.iter().any(|table| table.native.is_some())
        {
            return Err("Full ClickHouse database creation for models with imported tables, views, routines, sequences or catalog objects is not yet supported.".into());
        }
        if schema.tables.iter().any(|table| table.schema_name.is_some()) {
            return Err("Full ClickHouse database creation cannot script tables with database qualifiers.".into());
        }
        let commented_objects = objects.split(['\r', '\n'])
            .map(|line| format!("-- {line}"))
            .collect::<Vec<_>>().join("\n");
        Ok(Some(format!(
            "-- Step 1: execute this statement to create the database.\nCREATE DATABASE {};\n\n\
             -- Step 2: connect using the new database, then remove the '-- ' prefix and execute each statement separately.\n{commented_objects}",
            self.quote_identifier(name),
        )))
    }
    fn script_tables(
        &self,
        schema: &Schema,
        selected: Option<u64>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script::tables(schema, selected, quoting, self)
    }
}
impl SchemaImporter for ClickHouse {
    fn import(
        &self,
        source: &DatabaseSource,
        profile: Option<&Profile>,
    ) -> Result<ImportPreview, String> {
        if !matches!(source, DatabaseSource::ClickHouse { .. }) {
            return Err("The source is not a ClickHouse database.".into());
        }
        import::read(profile.ok_or("The ClickHouse connection profile is missing.")?)
    }
}
impl DatabaseSystem for ClickHouse {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            server: true,
            query_tabs: true,
            ssl_modes: true,
            ..Default::default()
        }
    }
    fn ssl_modes(&self) -> &'static [crate::diagram::models::PgSslMode] {
        &[
            crate::diagram::models::PgSslMode::Require,
            crate::diagram::models::PgSslMode::Disable,
        ]
    }
    fn default_ssl_mode(&self) -> crate::diagram::models::PgSslMode {
        crate::diagram::models::PgSslMode::Require
    }
    fn is_system_database(&self, name: &str) -> bool {
        matches!(name, "system" | "INFORMATION_SCHEMA" | "information_schema")
    }
    fn list_databases(&self, profile: &Profile) -> Result<Vec<String>, String> {
        import::databases(profile)
    }
    fn query_backend(
        &self,
        source: &DatabaseSource,
        profile: Option<Profile>,
    ) -> Option<Box<dyn crate::dbms::query::QueryBackend>> {
        if matches!(source, DatabaseSource::ClickHouse { .. }) {
            Some(Box::new(query::Backend::new(profile?)))
        } else {
            None
        }
    }
}
