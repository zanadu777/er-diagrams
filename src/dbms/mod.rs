//! Database-system plug-ins.
//!
//! Each supported database lives in its own submodule and is exposed to the
//! rest of the application only through the [`DatabaseSystem`] trait family.
//! The application builds a [`Registry`] at startup and injects it into the
//! editor; neutral code receives `&dyn DatabaseSystem` (or one of its
//! supertraits) instead of matching on [`Dbms`].
//!
//! Adding a database: add a [`Dbms`] variant, create `dbms/<name>/` with a
//! zero-sized system type implementing the traits below, and register it in
//! [`Registry::builtin`].

pub mod access;
pub mod address_cache;
pub mod clickhouse;
pub mod duckdb;
pub mod firebird;
pub mod gluesql;
pub mod libsql;
pub mod mysql;
pub mod postgres;
pub mod query;
pub mod sql_server;
pub mod sqlite;
pub mod surrealdb;
pub mod syntax;
pub mod turso;
pub mod turso_remote;
mod type_mapping;

use std::{path::PathBuf, sync::Arc};

use crate::ddl::{Validated, identifier_quoting::IdentifierQuoting, object_script::ObjectScript};
use crate::diagram::Column;
use crate::diagram::models::{DatabaseSource, Dbms, Schema};
use crate::import::ImportPreview;
use crate::physical_generation::LogicalKind;
use crate::vault::Profile;

/// Identifier, type and naming rules of a database's SQL dialect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentifierCaseFold {
    Lower,
    Upper,
}

pub type NativeTypeChoice = (&'static str, &'static str);

/// Database-specific creation settings captured when a physical model is generated.
pub type DatabaseCreationOptions = std::collections::BTreeMap<String, String>;

pub struct DatabaseCreationField {
    pub key: &'static str,
    pub label: &'static str,
}

pub struct DatabaseCreationStatusSelector {
    pub key: &'static str,
    pub default_label: &'static str,
    pub choices: &'static [&'static str],
    pub custom_label: Option<&'static str>,
    pub note: &'static str,
    pub custom_multiline: bool,
    pub custom_summary: Option<&'static str>,
}

pub(crate) fn comment_creation_statements(sql: &str) -> String {
    sql.split(['\r', '\n'])
        .map(|line| format!("-- {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn validate_modeled_creation(schema: &Schema, label: &str) -> Result<(), String> {
    if !schema.views.is_empty() || !schema.procedures.is_empty() || !schema.functions.is_empty()
        || !schema.sequences.is_empty() || !schema.synonyms.is_empty() || !schema.catalog.is_empty()
        || schema.tables.iter().any(|table| table.native.is_some())
    {
        return Err(format!("Full {label} database creation for models with imported tables, views, routines, sequences or catalog objects is not yet supported."));
    }
    Ok(())
}

pub(crate) fn creation_name(name: &str, label: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.chars().any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')) {
        return Err(format!("{label} database name is empty or contains line breaks or control characters."));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowVersion {
    Unsupported,
    Native { data_type: &'static str, max_per_table: Option<usize> },
    Trigger { data_type: &'static str },
}

pub trait Dialect: Send + Sync {
    fn dbms(&self) -> Dbms;

    fn label(&self) -> &'static str {
        self.dbms().label()
    }

    /// Delimits an identifier unconditionally.
    fn quote_identifier(&self, name: &str) -> String {
        format!("\"{}\"", name.replace('"', "\"\""))
    }

    fn row_count_expression(&self) -> &'static str {
        "COUNT(*)"
    }

    /// Whitespace-separated reserved words that always require quoting.
    fn reserved_words(&self) -> &'static str;

    /// Whether `c` may appear after the first character of an unquoted identifier.
    fn unquoted_identifier_char(&self, c: char) -> bool {
        c.is_ascii_alphanumeric() || c == '_'
    }

    /// Direction in which unquoted identifiers are case-folded.
    fn unquoted_identifier_case_fold(&self) -> Option<IdentifierCaseFold> {
        None
    }

    /// Opening delimiters of quoted identifiers inside type fragments.
    fn identifier_quotes(&self) -> &'static [u8] {
        b"[\""
    }

    /// Whether dotted type names (`schema.type`) are identifier paths to quote.
    fn qualified_type_names(&self) -> bool {
        false
    }

    /// Dialect-specific identifier limits; emptiness and NUL are checked by the caller.
    fn check_identifier(&self, _name: &str) -> Result<(), String> {
        Ok(())
    }

    /// Whether table names are stored as `schema.table`.
    fn schema_qualified_tables(&self) -> bool {
        false
    }

    fn check_table_name(&self, _name: &str) -> Result<(), String> {
        Ok(())
    }

    /// Schema used for unqualified object names, if the database has schemas.
    fn default_schema(&self) -> Option<&'static str> {
        None
    }

    /// Qualifier that may prefix names but is not stored (SQLite's `main`).
    fn implicit_qualifier(&self) -> Option<&'static str> {
        None
    }

    /// Whether object names compare case-sensitively once parsed.
    fn case_sensitive_names(&self) -> bool {
        false
    }

    /// Validates a column's native type (already non-empty and NUL-free) and applies its length.
    fn type_declaration(&self, column: &Column) -> Result<String, String>;

    fn validate_key_type(&self, _column: &Column) -> Result<(), String> {
        Ok(())
    }

    fn compatible_key_types(&self, _source: &Column, _target: &Column) -> Result<bool, String> {
        Ok(true)
    }

    /// Native type for a logical type during physical-model generation.
    fn native_type(
        &self,
        kind: LogicalKind,
        decimal: Option<(u8, u8)>,
        length: Option<u32>,
    ) -> String;

    fn supports_logical_length(&self, _kind: LogicalKind, _length: u32) -> bool {
        true
    }

    /// Choices shown in the native type editor, with compatible logical categories.
    fn native_type_choices(&self) -> &'static [NativeTypeChoice] {
        &[]
    }

    /// The logical type normally inferred when importing a native declaration.
    fn imported_logical_type(&self, _native: &str) -> Option<String> {
        None
    }

    /// Validates a configured native type and preserves supported logical parameters.
    fn mapped_type(
        &self, kind: LogicalKind, native: &str, decimal: Option<(u8, u8)>, length: Option<u32>,
    ) -> Result<String, String> {
        type_mapping::mapped_type(self, kind, native, decimal, length)
    }

    fn validate_mapped_type(&self, _native: &str, _base: &str) -> Result<(), String> {
        Ok(())
    }

    fn mapped_length_limit(&self, _kind: LogicalKind, _base: &str) -> Option<u32> {
        None
    }

    fn supports_mapped_decimal(&self, _base: &str) -> bool {
        false
    }

    /// Optional single precision parameter and, when explicit, its database default.
    fn mapped_precision(&self, _base: &str) -> Option<(std::ops::RangeInclusive<u8>, Option<u8>)> {
        None
    }

    fn format_mapped_precision(&self, base: &str, precision: u8) -> String {
        format!("{base}({precision})")
    }

    /// Strategy for translating logical row-version columns.
    fn row_version(&self) -> RowVersion {
        RowVersion::Unsupported
    }

    /// Splits native declarations that expose their length in a separate editor.
    fn native_length_parts(&self, _data_type: &str, _length: Option<u32>) -> Option<(String, String)> {
        None
    }

    fn native_length_base<'a>(&self, _data_type: &'a str) -> Option<&'a str> {
        None
    }

    fn native_length_hint(&self) -> Option<&'static str> {
        None
    }

    /// Type given to new columns in a physical model.
    fn default_column_type(&self) -> &'static str {
        "TEXT"
    }

    /// Type given to the first column of a new physical table, if any.
    fn default_key_type(&self) -> Option<&'static str> {
        None
    }

    fn sql_parser(&self) -> &'static dyn sqlparser::dialect::Dialect;

    /// Built-in function names highlighted as functions in query tabs.
    fn highlight_functions(&self) -> &'static [&'static str];

    /// Native type names and batch words highlighted as keywords in addition
    /// to sqlparser's keyword list.
    fn highlight_keywords(&self) -> &'static [&'static str];

    /// Why an imported module definition may be missing, e.g. a permission.
    fn definition_access_hint(&self) -> Option<&'static str> {
        None
    }

    /// Session settings captured with a module definition, for display.
    fn module_settings(&self, _ansi_nulls: bool, _quoted_identifier: bool) -> Option<String> {
        None
    }

    /// Dialect-specific limitation shown under the query-tab toolbar.
    fn query_tab_note(&self) -> Option<&'static str> {
        None
    }

    /// Syntax diagnostics for query-tab text, implemented in `<dbms>/syntax`.
    fn check_syntax(&self, sql: &str) -> Vec<syntax::Diagnostic>;
}

/// Creation and object scripting.
pub trait Scripter: Dialect {
    /// Full creation script for a validated physical model.
    fn create_script(
        &self,
        model: &Validated<'_>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String>;

    fn database_creation_fields(&self) -> &'static [DatabaseCreationField] {
        &[]
    }

    fn database_creation_choices(&self, _key: &str) -> &'static [&'static str] {
        &[]
    }

    fn database_creation_multiline(&self, _key: &str) -> bool {
        false
    }

    fn database_creation_note(&self) -> Option<&'static str> {
        None
    }

    fn database_creation_status_extras(&self) -> &'static [(&'static str, &'static str)] {
        &[]
    }

    fn database_creation_status_selector(&self, _key: &str) -> Option<DatabaseCreationStatusSelector> {
        None
    }

    fn database_observed_fields(&self) -> &'static [DatabaseCreationField] {
        &[]
    }

    fn database_creation_observed_value(&self, key: &str, observed: &DatabaseCreationOptions) -> Option<String> {
        observed.get(key).cloned()
    }

    fn database_creation_from_observed(&self, observed: Option<&DatabaseCreationOptions>) -> Result<DatabaseCreationOptions, String> {
        let mut options = observed.cloned().unwrap_or_default();
        for field in self.database_observed_fields() {
            options.remove(field.key);
        }
        Ok(options)
    }

    fn validate_database_creation_options(&self, options: &DatabaseCreationOptions) -> Result<(), String> {
        if options.is_empty() {
            Ok(())
        } else {
            Err(format!("Database creation options are not supported for {}.", self.label()))
        }
    }

    /// Wraps an object script with database creation when supported by the dialect.
    fn database_creation_script(
        &self,
        _name: &str,
        options: &DatabaseCreationOptions,
        _schema: &Schema,
        objects: &str,
    ) -> Result<Option<String>, String> {
        self.validate_database_creation_options(options)?;
        Ok(Some(format!(
            "-- Database creation for {} is not yet implemented. Create or select the intended database before executing.\n\
             -- The following object script may not include every object in the model.\n\n{objects}",
            self.label(),
        )))
    }

    /// Table scripts for all tables or one selected table.
    fn script_tables(
        &self,
        schema: &Schema,
        selected: Option<u64>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String>;

    fn script_view(&self, definition: &str) -> String {
        format!("{};", definition.trim_end().trim_end_matches(';'))
    }

    fn script_stored_view(
        &self,
        view: &crate::diagram::models::DatabaseView,
        _quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        let definition = view
            .definition
            .as_deref()
            .filter(|sql| !sql.trim().is_empty())
            .ok_or_else(|| {
                format!(
                    "The definition of view '{}' is encrypted or inaccessible.",
                    view.qualified_name()
                )
            })?;
        Ok(self.script_view(definition))
    }

    fn ordered_views<'a>(
        &self,
        schema: &'a Schema,
    ) -> Result<Vec<&'a crate::diagram::models::DatabaseView>, String> {
        schema.require_legacy_view_names()?;
        Ok(schema.views.iter().collect())
    }

    /// Scripts objects other than tables and views.
    fn script_object(
        &self,
        _schema: &Schema,
        _object: &ObjectScript,
        _quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        Err(unsupported_object(self.label()))
    }
}

/// Reads an actual database into an import preview.
pub trait SchemaImporter: Send + Sync {
    fn import(
        &self,
        source: &DatabaseSource,
        profile: Option<&Profile>,
    ) -> Result<ImportPreview, String>;

    /// Imports another database on the profile's server; requires
    /// `cross_database_queries`. Returns the database's canonical name.
    fn import_other_database(
        &self,
        _profile: &Profile,
        database: &str,
    ) -> Result<(String, ImportPreview), String> {
        Err(format!(
            "Database '{database}' cannot be referenced from this connection."
        ))
    }
}

/// Feature switches the UI and workers consult instead of matching on [`Dbms`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    /// Connects through a saved server connection profile.
    pub server: bool,
    /// File extensions of file-based databases.
    pub file_extensions: &'static [&'static str],
    /// Imports indexes, constraints, triggers, routines and catalog objects.
    pub detailed_metadata: bool,
    /// Table-trigger import and scripting without the full detailed catalog.
    pub table_triggers: bool,
    /// Column-default import and scripting without the full detailed catalog.
    pub column_defaults: bool,
    /// Check and foreign-key import/scripting without the full detailed catalog.
    pub table_constraints: bool,
    /// Primary/unique-key constraint import and scripting without the full catalog.
    pub key_constraints: bool,
    /// Visible direct table/view and column privileges, without a complete security catalog.
    pub relation_grants: bool,
    /// Direct procedure/function privileges without the complete security catalog.
    pub routine_grants: bool,
    /// Direct privileges scoped to the currently imported database.
    pub database_grants: bool,
    pub sequences: bool,
    /// Stored functions and procedures.
    pub routines: bool,
    pub synonyms: bool,
    /// Query tabs can execute against an attached actual database.
    pub query_tabs: bool,
    /// Queries can reference other databases on the same server, whose
    /// schemas load through [`SchemaImporter::import_other_database`].
    pub cross_database_queries: bool,
    pub integrated_auth: bool,
    pub ssl_modes: bool,
}

pub trait DatabaseSystem: Scripter + SchemaImporter {
    fn capabilities(&self) -> Capabilities;

    fn ssl_modes(&self) -> &'static [crate::diagram::models::PgSslMode] {
        &crate::diagram::models::PgSslMode::ALL
    }

    fn default_ssl_mode(&self) -> crate::diagram::models::PgSslMode {
        crate::diagram::models::PgSslMode::Prefer
    }

    /// Identifies built-in databases hidden by default in Server Explorer.
    fn is_system_database(&self, _name: &str) -> bool {
        false
    }

    /// Lists databases visible to this server connection.
    fn list_databases(&self, _profile: &Profile) -> Result<Vec<String>, String> {
        Err(format!(
            "Database discovery is not available for {}.",
            self.label()
        ))
    }

    /// Source for a chosen database file, for file-based systems.
    fn file_source(&self, _path: PathBuf) -> Option<DatabaseSource> {
        None
    }

    /// Query-tab backend for an attached database; requires `query_tabs`.
    /// Server systems receive the resolved connection profile.
    fn query_backend(
        &self,
        _source: &DatabaseSource,
        _profile: Option<Profile>,
    ) -> Option<Box<dyn query::QueryBackend>> {
        None
    }

    fn row_count_backend(
        &self,
        source: &DatabaseSource,
        profile: Option<Profile>,
    ) -> Option<Box<dyn query::QueryBackend>> {
        self.query_backend(source, profile)
    }
}

pub fn unsupported_object(label: &str) -> String {
    format!("This object type cannot be scripted for {label}.")
}

/// The database systems available to the application, keyed by [`Dbms`].
pub struct Registry {
    systems: Vec<Arc<dyn DatabaseSystem>>,
}

impl Registry {
    /// Requires exactly one system for every [`Dbms`] so lookups cannot fail.
    pub fn new(systems: Vec<Arc<dyn DatabaseSystem>>) -> Result<Self, String> {
        for dbms in Dbms::ALL {
            match systems
                .iter()
                .filter(|system| system.dbms() == dbms)
                .count()
            {
                1 => {}
                0 => {
                    return Err(format!(
                        "No database system is registered for {}.",
                        dbms.label()
                    ));
                }
                _ => {
                    return Err(format!(
                        "More than one database system is registered for {}.",
                        dbms.label()
                    ));
                }
            }
        }
        Ok(Self { systems })
    }

    pub fn builtin() -> Self {
        Self::new(vec![
            Arc::new(sqlite::Sqlite),
            Arc::new(sql_server::SqlServer),
            Arc::new(postgres::Postgres),
            Arc::new(mysql::MySql),
            Arc::new(mysql::MariaDb),
            Arc::new(clickhouse::ClickHouse),
            Arc::new(access::Access),
            Arc::new(duckdb::DuckDb),
            Arc::new(firebird::Firebird),
            Arc::new(gluesql::GlueSql),
            Arc::new(turso::Turso),
            Arc::new(libsql::LibSql),
            Arc::new(turso_remote::TursoRemote),
            Arc::new(surrealdb::SurrealDb),
        ])
        .expect("built-in database systems are complete")
    }

    pub fn get(&self, dbms: Dbms) -> &dyn DatabaseSystem {
        self.shared(dbms).as_ref()
    }

    /// Owned handle for worker threads.
    pub fn shared(&self, dbms: Dbms) -> &Arc<dyn DatabaseSystem> {
        self.systems
            .iter()
            .find(|system| system.dbms() == dbms)
            .expect("registry contains every DBMS")
    }

    pub fn systems(&self) -> impl Iterator<Item = &dyn DatabaseSystem> {
        self.systems.iter().map(|system| system.as_ref())
    }

    /// Reads an attached database. Server sources require the resolved connection profile.
    pub fn read_source(
        &self,
        source: &DatabaseSource,
        profile: Option<&Profile>,
    ) -> Result<ImportPreview, String> {
        self.get(source.dbms()).import(source, profile)
    }

    /// Imports from a connection profile using the driver for its DBMS.
    pub fn import_profile(&self, profile: &Profile) -> Result<ImportPreview, String> {
        self.read_source(&DatabaseSource::from_profile(profile), Some(profile))
    }
}

impl Default for Registry {
    fn default() -> Self {
        Self::builtin()
    }
}
