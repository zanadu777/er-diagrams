//! Microsoft SQL Server.

pub mod dialect;
pub mod import;
mod native_types;
pub mod query;
pub mod script;
pub mod syntax;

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

pub struct SqlServer;

/// The SQL Server dialect for code that is inherently SQL Server-specific.
pub const SQL_SERVER: &SqlServer = &SqlServer;

impl Dialect for SqlServer {
    fn dbms(&self) -> Dbms {
        Dbms::SqlServer
    }

    fn quote_identifier(&self, name: &str) -> String {
        format!("[{}]", name.replace(']', "]]"))
    }

    fn row_count_expression(&self) -> &'static str {
        "COUNT_BIG(*)"
    }

    fn reserved_words(&self) -> &'static str {
        dialect::RESERVED
    }

    fn unquoted_identifier_char(&self, c: char) -> bool {
        c.is_ascii_alphanumeric() || matches!(c, '_' | '$' | '#')
    }

    fn identifier_quotes(&self) -> &'static [u8] {
        b"["
    }

    fn qualified_type_names(&self) -> bool {
        true
    }

    fn check_identifier(&self, name: &str) -> Result<(), String> {
        if name.encode_utf16().count() > 128 {
            return Err(format!(
                "SQL Server identifier '{name}' exceeds 128 characters."
            ));
        }
        Ok(())
    }

    fn schema_qualified_tables(&self) -> bool {
        true
    }

    fn default_schema(&self) -> Option<&'static str> {
        Some("dbo")
    }

    fn type_declaration(&self, column: &Column) -> Result<String, String> {
        let parsed = parse_type(
            column,
            TypeSyntax {
                bracketed_names: true,
                quoted_names: false,
                integer_parameters: true,
            },
            self,
        )?;
        dialect::validate_type(
            parsed.raw,
            &parsed.words,
            parsed.params.as_deref(),
            column.length,
        )?;
        Ok(with_length(parsed.raw, column.length))
    }

    fn validate_key_type(&self, column: &Column) -> Result<(), String> {
        dialect::validate_key_type(column)
    }

    fn compatible_key_types(&self, source: &Column, target: &Column) -> Result<bool, String> {
        dialect::compatible_types(source, target)
    }

    fn native_type(
        &self,
        kind: LogicalKind,
        decimal: Option<(u8, u8)>,
        length: Option<u32>,
    ) -> String {
        match kind {
            LogicalKind::Text => match length {
                Some(length @ 1..=4000) => format!("nvarchar({length})"),
                _ => "nvarchar(max)".into(),
            },
            LogicalKind::Integer => "int".into(),
            LogicalKind::Decimal => decimal
                .map(|(precision, scale)| format!("decimal({precision},{scale})"))
                .unwrap_or_else(|| "decimal".into()),
            LogicalKind::Real => "float".into(),
            LogicalKind::Boolean => "bit".into(),
            LogicalKind::Date => "date".into(),
            LogicalKind::Time => "time".into(),
            LogicalKind::DateTime => "datetime2".into(),
            LogicalKind::Binary => match length {
                Some(length @ 1..=8000) => format!("varbinary({length})"),
                _ => "varbinary(max)".into(),
            },
            LogicalKind::Uuid => "uniqueidentifier".into(),
        }
    }

    fn supports_logical_length(&self, kind: LogicalKind, length: u32) -> bool {
        match kind {
            LogicalKind::Text => length <= 4000,
            LogicalKind::Binary => length <= 8000,
            _ => true,
        }
    }

    fn native_type_choices(&self) -> &'static [crate::dbms::NativeTypeChoice] {
        native_types::CHOICES
    }

    fn imported_logical_type(&self, native: &str) -> Option<String> {
        let base = native.split('(').next().unwrap_or(native).trim();
        let mapped = import::logical_type(base, -1, 0, 0).0;
        (crate::logical_types::validate_definition(&mapped, None).is_ok()).then_some(mapped)
    }

    fn mapped_length_limit(&self, kind: LogicalKind, base: &str) -> Option<u32> {
        match kind {
            LogicalKind::Text if matches!(base, "CHAR" | "VARCHAR" | "NCHAR" | "NVARCHAR") => Some(u32::MAX),
            LogicalKind::Binary if matches!(base, "BINARY" | "VARBINARY") => Some(u32::MAX),
            _ => None,
        }
    }

    fn supports_mapped_decimal(&self, base: &str) -> bool {
        matches!(base, "DECIMAL" | "NUMERIC")
    }

    fn mapped_precision(&self, base: &str) -> Option<(std::ops::RangeInclusive<u8>, Option<u8>)> {
        match base {
            "TIME" | "DATETIME2" | "DATETIMEOFFSET" => Some((0..=7, Some(7))),
            "FLOAT" => Some((1..=53, Some(53))),
            _ => None,
        }
    }

    fn row_version(&self) -> crate::dbms::RowVersion {
        crate::dbms::RowVersion::Native { data_type: "rowversion", max_per_table: Some(1) }
    }

    fn native_length_parts(&self, data_type: &str, length: Option<u32>) -> Option<(String, String)> {
        native_types::length_parts(data_type, length)
    }

    fn native_length_base<'a>(&self, data_type: &'a str) -> Option<&'a str> {
        native_types::length_base(data_type)
    }

    fn native_length_hint(&self) -> Option<&'static str> {
        Some("SQL Server maximum length; variable-length types also accept `max`.")
    }

    fn default_column_type(&self) -> &'static str {
        "nvarchar(max)"
    }

    fn default_key_type(&self) -> Option<&'static str> {
        Some("int")
    }

    fn sql_parser(&self) -> &'static dyn sqlparser::dialect::Dialect {
        &sqlparser::dialect::MsSqlDialect {}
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

    fn definition_access_hint(&self) -> Option<&'static str> {
        Some(
            "SQL Server definitions may be encrypted or CLR-based, or require VIEW DEFINITION permission.",
        )
    }

    fn module_settings(&self, ansi_nulls: bool, quoted_identifier: bool) -> Option<String> {
        let on = |value: bool| if value { "ON" } else { "OFF" };
        Some(format!(
            "ANSI_NULLS: {}; QUOTED_IDENTIFIER: {}",
            on(ansi_nulls),
            on(quoted_identifier)
        ))
    }

    fn query_tab_note(&self) -> Option<&'static str> {
        Some("GO batch separators are not supported.")
    }
}

impl Scripter for SqlServer {
    fn create_script(
        &self,
        model: &Validated<'_>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        if model.schema.tables.iter().any(|table| table.native.is_some()) {
            script::table::generate_selected(model.schema, quoting, None)
        } else {
            script::model::generate(model, quoting)
        }
    }

    fn database_creation_fields(&self) -> &'static [crate::dbms::DatabaseCreationField] {
        &[crate::dbms::DatabaseCreationField { key: "collation", label: "Collation" }]
    }

    fn database_creation_status_extras(&self) -> &'static [(&'static str, &'static str)] {
        &[("Encoding", "Depends on type and collation")]
    }

    fn database_creation_status_selector(&self, key: &str) -> Option<crate::dbms::DatabaseCreationStatusSelector> {
        (key == "collation").then_some(crate::dbms::DatabaseCreationStatusSelector {
            key: "collation",
            default_label: "Server default",
            custom_label: Some("Custom collation name:"),
            note: "Common choices; availability depends on the target server.",
            custom_multiline: false,
            custom_summary: None,
            choices: &[
                "SQL_Latin1_General_CP1_CI_AS",
                "Latin1_General_CI_AS",
                "Latin1_General_100_CI_AS",
                "Latin1_General_100_CI_AS_SC",
                "Latin1_General_100_CI_AS_SC_UTF8",
                "Latin1_General_100_CS_AS_SC_UTF8",
                "Latin1_General_100_BIN2_UTF8",
            ],
        })
    }

    fn validate_database_creation_options(&self, options: &crate::dbms::DatabaseCreationOptions) -> Result<(), String> {
        for (key, value) in options {
            if key != "collation" {
                return Err(format!("Unknown SQL Server database creation option '{key}'."));
            }
            if value.is_empty() || !value.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err("SQL Server collation must be a collation name containing only ASCII letters, digits and underscores.".into());
            }
        }
        Ok(())
    }

    fn database_creation_script(
        &self,
        name: &str,
        options: &crate::dbms::DatabaseCreationOptions,
        schema: &Schema,
        objects: &str,
    ) -> Result<Option<String>, String> {
        self.validate_database_creation_options(options)?;
        if !schema.views.is_empty() || !schema.procedures.is_empty() || !schema.functions.is_empty()
            || !schema.sequences.is_empty() || !schema.synonyms.is_empty() || !schema.catalog.is_empty()
            || schema.tables.iter().any(|table| table.native.as_ref().is_some_and(|native| !native.triggers.is_empty()))
        {
            return Err("Full SQL Server database creation for models with views, routines, sequences, catalog objects or imported triggers is not yet supported.".into());
        }
        if name.trim().is_empty() || name.chars().any(char::is_control) || name.encode_utf16().count() > 123 {
            return Err("SQL Server database name must be nonempty, contain no control characters, and be at most 123 characters when default file names are used.".into());
        }
        let mut creation = format!("CREATE DATABASE {}", self.quote_identifier(name));
        if let Some(collation) = options.get("collation") {
            creation.push_str(&format!(" COLLATE {collation}"));
        }
        creation.push(';');
        let commented_objects = objects.split(['\r', '\n'])
            .map(|line| format!("-- {line}"))
            .collect::<Vec<_>>().join("\n");
        Ok(Some(format!(
            "-- Step 1: execute this statement outside a transaction.\n{creation}\n\n\
             -- Step 2: connect to the new database, then remove the '-- ' prefix from each line below and execute it.\n{commented_objects}",
        )))
    }

    fn script_tables(
        &self,
        schema: &Schema,
        selected: Option<u64>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script::table::generate_selected(schema, quoting, selected)
    }

    fn script_view(&self, definition: &str) -> String {
        format!("EXEC({});", script::table::literal(definition))
    }

    fn ordered_views<'a>(
        &self,
        schema: &'a Schema,
    ) -> Result<Vec<&'a crate::diagram::models::DatabaseView>, String> {
        script::view::ordered(schema)
    }

    fn script_stored_view(
        &self,
        view: &crate::diagram::models::DatabaseView,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script::view::statement(view, quoting)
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

impl SchemaImporter for SqlServer {
    fn import(
        &self,
        source: &DatabaseSource,
        profile: Option<&Profile>,
    ) -> Result<ImportPreview, String> {
        match source {
            DatabaseSource::SqlServer { .. } => {
                import::import(profile.ok_or("The SQL Server connection profile is missing.")?)
            }
            _ => Err("The source is not a SQL Server database.".into()),
        }
    }

    fn import_other_database(
        &self,
        profile: &Profile,
        database: &str,
    ) -> Result<(String, ImportPreview), String> {
        import::import_other_database(profile, database)
    }
}

impl DatabaseSystem for SqlServer {
    fn is_system_database(&self, name: &str) -> bool {
        matches!(name, "master" | "model" | "msdb" | "tempdb")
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
            synonyms: true,
            query_tabs: true,
            cross_database_queries: true,
            integrated_auth: true,
            ..Capabilities::default()
        }
    }

    fn query_backend(
        &self,
        _source: &DatabaseSource,
        profile: Option<crate::vault::Profile>,
    ) -> Option<Box<dyn crate::dbms::query::QueryBackend>> {
        Some(Box::new(query::SqlServerBackend::new(profile?)))
    }
}
