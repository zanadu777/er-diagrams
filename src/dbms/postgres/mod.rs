//! PostgreSQL.

pub mod dialect;
pub mod import;
pub mod query;
pub mod script;
pub mod syntax;

use crate::dbms::{
    Capabilities, DatabaseSystem, Dialect, IdentifierCaseFold, SchemaImporter, Scripter,
};
use crate::ddl::{
    Validated, identifier_quoting::IdentifierQuoting, object_script::ObjectScript, with_length,
};
use crate::diagram::Column;
use crate::diagram::models::{DatabaseSource, Dbms, Schema};
use crate::import::ImportPreview;
use crate::physical_generation::LogicalKind;
use crate::vault::Profile;

pub struct Postgres;

/// The PostgreSQL dialect for code that is inherently PostgreSQL-specific.
pub const POSTGRES: &Postgres = &Postgres;

impl Dialect for Postgres {
    fn dbms(&self) -> Dbms {
        Dbms::PostgreSql
    }

    fn reserved_words(&self) -> &'static str {
        dialect::RESERVED
    }

    fn unquoted_identifier_case_fold(&self) -> Option<IdentifierCaseFold> {
        Some(IdentifierCaseFold::Lower)
    }

    fn check_identifier(&self, name: &str) -> Result<(), String> {
        if name.len() > 63 {
            return Err(format!("PostgreSQL identifier '{name}' exceeds 63 bytes."));
        }
        Ok(())
    }

    fn schema_qualified_tables(&self) -> bool {
        true
    }

    fn default_schema(&self) -> Option<&'static str> {
        Some("public")
    }

    fn case_sensitive_names(&self) -> bool {
        true
    }

    fn type_declaration(&self, column: &Column) -> Result<String, String> {
        let raw = column.data_type.trim();
        dialect::validate_type(raw)?;
        if column.length == Some(0) {
            return Err("Length must be positive.".into());
        }
        if column.length.is_some() && (raw.contains('(') || raw.contains('[')) {
            return Err("Type already has parameters and also specifies a length.".into());
        }
        Ok(with_length(raw, column.length))
    }

    fn native_type(
        &self,
        kind: LogicalKind,
        decimal: Option<(u8, u8)>,
        length: Option<u32>,
    ) -> String {
        match kind {
            LogicalKind::Text => length
                .map(|n| format!("varchar({n})"))
                .unwrap_or_else(|| "text".into()),
            LogicalKind::Integer => "integer".into(),
            LogicalKind::Decimal => decimal
                .map(|(precision, scale)| format!("numeric({precision},{scale})"))
                .unwrap_or_else(|| "numeric".into()),
            LogicalKind::Real => "double precision".into(),
            LogicalKind::Boolean => "boolean".into(),
            LogicalKind::Date => "date".into(),
            LogicalKind::Time => "time".into(),
            LogicalKind::DateTime => "timestamp".into(),
            LogicalKind::Binary => "bytea".into(),
            LogicalKind::Uuid => "uuid".into(),
        }
    }

    fn default_column_type(&self) -> &'static str {
        "text"
    }

    fn default_key_type(&self) -> Option<&'static str> {
        Some("integer")
    }

    fn sql_parser(&self) -> &'static dyn sqlparser::dialect::Dialect {
        &sqlparser::dialect::PostgreSqlDialect {}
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

impl Scripter for Postgres {
    fn create_script(
        &self,
        model: &Validated<'_>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        let ddl = script::model::generate(model, quoting)?;
        script::specified_values::append(ddl, model.schema, None, quoting)
    }

    fn script_tables(
        &self,
        schema: &Schema,
        selected: Option<u64>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        let ddl = script::table::generate_selected(schema, quoting, selected)?;
        script::specified_values::append(ddl, schema, selected, quoting)
    }

    fn script_stored_view(
        &self,
        view: &crate::diagram::models::DatabaseView,
        _quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script::view::statement(view)
    }

    fn ordered_views<'a>(
        &self,
        schema: &'a Schema,
    ) -> Result<Vec<&'a crate::diagram::models::DatabaseView>, String> {
        script::view::ordered(schema)
    }

    fn script_object(
        &self,
        schema: &Schema,
        object: &ObjectScript,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script::object::generate(schema, object, quoting)
    }
}

impl SchemaImporter for Postgres {
    fn import(
        &self,
        source: &DatabaseSource,
        profile: Option<&Profile>,
    ) -> Result<ImportPreview, String> {
        match source {
            DatabaseSource::PostgreSql { .. } => {
                import::import(profile.ok_or("The PostgreSQL connection profile is missing.")?)
            }
            _ => Err("The source is not a PostgreSQL database.".into()),
        }
    }
}

impl DatabaseSystem for Postgres {
    fn is_system_database(&self, name: &str) -> bool {
        matches!(name, "postgres" | "template0" | "template1")
    }

    fn list_databases(&self, profile: &Profile) -> Result<Vec<String>, String> {
        import::list_databases(profile)
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            server: true,
            detailed_metadata: true,
            sequences: true,
            routines: true,
            query_tabs: true,
            ssl_modes: true,
            ..Capabilities::default()
        }
    }

    fn query_backend(
        &self,
        _source: &DatabaseSource,
        profile: Option<crate::vault::Profile>,
    ) -> Option<Box<dyn crate::dbms::query::QueryBackend>> {
        Some(Box::new(query::PostgresBackend::new(profile?)))
    }
}
