//! ClickHouse HTTP integration.
pub mod dialect;
pub mod import;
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
        dialect::type_declaration(column)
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
