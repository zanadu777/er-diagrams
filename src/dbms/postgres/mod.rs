//! PostgreSQL.

pub mod dialect;
pub mod import;
mod native_types;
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
        let declaration = with_length(raw, column.length);
        super::type_mapping::validate_single_precision(self, &declaration)?;
        Ok(declaration)
    }

    fn native_type_choices(&self) -> &'static [crate::dbms::NativeTypeChoice] {
        native_types::CHOICES
    }

    fn imported_logical_type(&self, native: &str) -> Option<String> {
        let upper = native.split('(').next().unwrap_or(native).trim().to_ascii_uppercase();
        let base = match upper.as_str() {
            "SMALLINT" => "int2", "INTEGER" => "int4", "BIGINT" => "int8",
            "BOOLEAN" => "bool", "REAL" => "float4", "DOUBLE PRECISION" => "float8",
            "CHAR" | "CHARACTER" => "bpchar", "CHARACTER VARYING" => "varchar",
            "TIME WITH TIME ZONE" => "timetz", "TIMESTAMP WITH TIME ZONE" => "timestamptz",
            other => other,
        }.to_ascii_lowercase();
        Some(import::logical_type(&base, -1, false, false).0)
    }

    fn validate_mapped_type(&self, native: &str, base: &str) -> Result<(), String> {
        if matches!(base, "CHAR" | "CHARACTER" | "VARCHAR" | "CHARACTER VARYING")
            && let Some((_, parameters)) = native.split_once('(')
            && let Some(parameters) = parameters.strip_suffix(')')
            && !parameters.trim().parse::<u32>().is_ok_and(|n| (1..=10_485_760).contains(&n))
        {
            return Err(format!("'{native}' must have a positive PostgreSQL character length no greater than 10485760."));
        }
        Ok(())
    }

    fn mapped_length_limit(&self, kind: LogicalKind, base: &str) -> Option<u32> {
        (kind == LogicalKind::Text && matches!(base, "CHAR" | "CHARACTER" | "VARCHAR" | "CHARACTER VARYING"))
            .then_some(10_485_760)
    }

    fn supports_mapped_decimal(&self, base: &str) -> bool {
        matches!(base, "DECIMAL" | "NUMERIC")
    }

    fn mapped_precision(&self, base: &str) -> Option<(std::ops::RangeInclusive<u8>, Option<u8>)> {
        matches!(base, "TIME" | "TIME WITH TIME ZONE" | "TIME WITHOUT TIME ZONE" | "TIMETZ"
            | "TIMESTAMP" | "TIMESTAMP WITH TIME ZONE" | "TIMESTAMP WITHOUT TIME ZONE" | "TIMESTAMPTZ" | "INTERVAL")
            .then_some((0..=6, None))
    }

    fn format_mapped_precision(&self, base: &str, precision: u8) -> String {
        let upper = base.to_ascii_uppercase();
        for suffix in [" WITH TIME ZONE", " WITHOUT TIME ZONE"] {
            if upper.ends_with(suffix) {
                let split = base.len() - suffix.len();
                return format!("{}({precision}){}", &base[..split], &base[split..]);
            }
        }
        format!("{base}({precision})")
    }

    fn row_version(&self) -> crate::dbms::RowVersion {
        crate::dbms::RowVersion::Trigger { data_type: "bigint" }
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
        let ddl = script::table::generate_selected(model.schema, quoting, None)?;
        let ddl = script::row_version::append(ddl, model.schema, None, quoting)?;
        script::specified_values::append(ddl, model.schema, None, quoting)
    }

    fn database_creation_fields(&self) -> &'static [crate::dbms::DatabaseCreationField] {
        &[
            crate::dbms::DatabaseCreationField { key: "encoding", label: "Encoding" },
            crate::dbms::DatabaseCreationField { key: "lc_collate", label: "LC_COLLATE" },
            crate::dbms::DatabaseCreationField { key: "lc_ctype", label: "LC_CTYPE" },
            crate::dbms::DatabaseCreationField { key: "locale_provider", label: "Locale provider" },
            crate::dbms::DatabaseCreationField { key: "provider_locale", label: "Provider locale" },
            crate::dbms::DatabaseCreationField { key: "icu_rules", label: "ICU rules" },
        ]
    }

    fn database_creation_choices(&self, key: &str) -> &'static [&'static str] {
        if key == "locale_provider" { &["libc", "icu", "builtin"] } else { &[] }
    }

    fn database_creation_multiline(&self, key: &str) -> bool {
        key == "icu_rules"
    }

    fn database_creation_status_selector(&self, key: &str) -> Option<crate::dbms::DatabaseCreationStatusSelector> {
        let (key, choices, custom_label): (_, &'static [&'static str], _) = match key {
            "encoding" => ("encoding", &["UTF8", "LATIN1", "SQL_ASCII", "WIN1252"], Some("Custom encoding:")),
            "lc_collate" => ("lc_collate", &["C", "POSIX", "C.UTF-8"], Some("Custom locale:")),
            "lc_ctype" => ("lc_ctype", &["C", "POSIX", "C.UTF-8"], Some("Custom locale:")),
            "locale_provider" => ("locale_provider", &["libc", "icu", "builtin"], None),
            "provider_locale" => ("provider_locale", &["C", "C.UTF-8", "und", "en-US"], Some("Custom provider locale:")),
            "icu_rules" => ("icu_rules", &[], Some("Custom ICU rules:")),
            _ => return None,
        };
        Some(crate::dbms::DatabaseCreationStatusSelector {
            key, choices, default_label: "Template default", custom_label,
            note: "Common choices; availability and compatibility depend on the target server.",
            custom_multiline: key == "icu_rules",
            custom_summary: (key == "icu_rules").then_some("Custom rules"),
        })
    }

    fn database_observed_fields(&self) -> &'static [crate::dbms::DatabaseCreationField] {
        &[
            crate::dbms::DatabaseCreationField { key: "observed_locale_provider", label: "Imported locale provider" },
            crate::dbms::DatabaseCreationField { key: "observed_locale", label: "Imported provider locale" },
        ]
    }

    fn database_creation_observed_value(&self, key: &str, observed: &crate::dbms::DatabaseCreationOptions) -> Option<String> {
        match key {
            "locale_provider" => observed.get("observed_locale_provider").map(|value| value.to_ascii_lowercase()),
            "provider_locale" => observed.get("observed_locale").cloned(),
            "icu_rules" => observed.get("observed_locale_rules").cloned(),
            _ => observed.get(key).cloned(),
        }
    }

    fn database_creation_from_observed(&self, observed: Option<&crate::dbms::DatabaseCreationOptions>) -> Result<crate::dbms::DatabaseCreationOptions, String> {
        let mut options = observed.cloned().unwrap_or_default();
        let provider = options.remove("observed_locale_provider");
        let locale = options.remove("observed_locale");
        let rules = options.remove("observed_locale_rules");
        let provider_supported = options.remove("observed_has_locale_provider");
        if let Some(provider) = provider {
            let provider = provider.to_ascii_lowercase();
            if !matches!(provider.as_str(), "libc" | "icu" | "builtin") {
                return Err(format!("Unknown imported PostgreSQL locale provider '{provider}'."));
            }
            if provider != "libc" || provider_supported.as_deref() != Some("false") {
                options.insert("locale_provider".into(), provider.clone());
            }
            if provider == "icu" || provider == "builtin" {
                options.insert("provider_locale".into(), locale.ok_or_else(|| format!("Imported PostgreSQL {provider} locale is missing."))?);
            } else if locale.is_some() {
                return Err("Imported PostgreSQL libc metadata unexpectedly contains a provider locale.".into());
            }
            if let Some(rules) = rules {
                if provider != "icu" {
                    return Err("Imported PostgreSQL ICU rules require the ICU provider.".into());
                }
                options.insert("icu_rules".into(), rules);
            }
        } else if locale.is_some() || rules.is_some() {
            return Err("Imported PostgreSQL locale metadata is missing its provider.".into());
        }
        self.validate_database_creation_options(&options)?;
        Ok(options)
    }

    fn validate_database_creation_options(&self, options: &crate::dbms::DatabaseCreationOptions) -> Result<(), String> {
        for (key, value) in options {
            if !matches!(key.as_str(), "encoding" | "lc_collate" | "lc_ctype" | "locale_provider" | "provider_locale" | "icu_rules") {
                return Err(format!("Unknown PostgreSQL database creation option '{key}'."));
            }
            if (value.trim().is_empty() && key != "icu_rules") || value.contains('\0') {
                return Err(format!("PostgreSQL database creation option '{key}' is empty or contains NUL."));
            }
        }
        if let Some(provider) = options.get("locale_provider") {
            if !matches!(provider.as_str(), "libc" | "icu" | "builtin") {
                return Err("PostgreSQL locale provider must be libc, icu, or builtin.".into());
            }
            if provider == "libc" && options.contains_key("provider_locale") {
                return Err("Clear the provider locale before selecting libc; libc uses LC_COLLATE and LC_CTYPE.".into());
            }
            if provider != "icu" && options.contains_key("icu_rules") {
                return Err("Clear ICU rules before selecting a non-ICU locale provider.".into());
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
        let provider = options.get("locale_provider").map(String::as_str);
        let locale = options.get("provider_locale");
        if matches!(provider, Some("icu" | "builtin")) && locale.is_none() {
            return Err("A PostgreSQL ICU or builtin provider requires a provider locale.".into());
        }
        if locale.is_some() && !matches!(provider, Some("icu" | "builtin")) {
            return Err("Choose the PostgreSQL ICU or builtin locale provider for the provider locale.".into());
        }
        if options.contains_key("icu_rules") && provider != Some("icu") {
            return Err("PostgreSQL ICU rules require the ICU locale provider.".into());
        }
        if !schema.views.is_empty() || !schema.procedures.is_empty() || !schema.functions.is_empty()
            || !schema.sequences.is_empty() || !schema.synonyms.is_empty() || !schema.catalog.is_empty()
            || schema.tables.iter().any(|table| table.native.as_ref().is_some_and(|native| !native.triggers.is_empty()))
        {
            return Err("Full PostgreSQL database creation for models with views, routines, sequences, catalog objects or imported triggers is not yet supported.".into());
        }
        if name.trim().is_empty() || name.contains('\0') {
            return Err("PostgreSQL database name is empty or contains NUL.".into());
        }
        self.check_identifier(name)?;
        let literal = |value: &str| format!("E'{}'", value.replace('\\', "\\\\").replace('\'', "''")
            .replace('\r', "\\r").replace('\n', "\\n").replace('\t', "\\t"));
        let mut creation = format!("CREATE DATABASE {}", self.quote_identifier(name));
        if !options.is_empty() {
            creation.push_str(" WITH TEMPLATE template0");
            for (key, keyword) in [("encoding", "ENCODING"), ("lc_collate", "LC_COLLATE"), ("lc_ctype", "LC_CTYPE")] {
                if let Some(value) = options.get(key) {
                    creation.push_str(&format!(" {keyword} = {}", literal(value)));
                }
            }
            if let Some(provider) = provider {
                creation.push_str(&format!(" LOCALE_PROVIDER = {provider}"));
            }
            if let Some(locale) = locale {
                let keyword = if provider == Some("icu") { "ICU_LOCALE" } else { "BUILTIN_LOCALE" };
                creation.push_str(&format!(" {keyword} = {}", literal(locale)));
            }
            if let Some(rules) = options.get("icu_rules") {
                creation.push_str(&format!(" ICU_RULES = {}", literal(rules)));
            }
        }
        creation.push(';');
        let commented_objects = objects.split(['\r', '\n'])
            .map(|line| format!("-- {line}"))
            .collect::<Vec<_>>().join("\n");
        let version_note = if provider == Some("builtin") {
            "-- The builtin locale provider requires PostgreSQL 17 or later.\n"
        } else if options.contains_key("icu_rules") {
            "-- ICU rules require PostgreSQL 16 or later.\n"
        } else if provider.is_some() {
            "-- Explicit locale providers require PostgreSQL 15 or later.\n"
        } else if options.contains_key("lc_collate") || options.contains_key("lc_ctype") {
            "-- The locale provider follows the target template; select libc explicitly on PostgreSQL 15+ if required.\n"
        } else { "" };
        Ok(Some(format!(
            "{version_note}-- Step 1: execute this statement outside a transaction.\n{creation}\n\n\
             -- Step 2: connect to the new database, then remove the '-- ' prefix from each line below and execute it.\n{commented_objects}",
        )))
    }

    fn script_tables(
        &self,
        schema: &Schema,
        selected: Option<u64>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        let ddl = script::table::generate_selected(schema, quoting, selected)?;
        let ddl = script::row_version::append(ddl, schema, selected, quoting)?;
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
