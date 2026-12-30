//! Shared MySQL and MariaDB implementation.

pub mod dialect;
pub mod import;
mod native_types;
pub mod query;
pub mod script;
pub mod syntax;

use crate::dbms::{Capabilities, DatabaseSystem, Dialect, SchemaImporter, Scripter};
use crate::ddl::{Validated, identifier_quoting::IdentifierQuoting, object_script::ObjectScript};
use crate::diagram::{
    Column,
    models::{DatabaseSource, Dbms, Schema},
};
use crate::import::ImportPreview;
use crate::physical_generation::LogicalKind;
use crate::vault::Profile;

pub struct MySql;
pub struct MariaDb;

fn validate_creation_options(
    dialect: &dyn Dialect,
    options: &crate::dbms::DatabaseCreationOptions,
) -> Result<(), String> {
    for (key, value) in options {
        if !matches!(key.as_str(), "character_set" | "collation") {
            return Err(format!("Unknown {} database creation option '{key}'.", dialect.label()));
        }
        if value.is_empty() || !value.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(format!("{} database creation option '{key}' must contain only ASCII letters, digits and underscores.", dialect.label()));
        }
    }
    Ok(())
}

fn creation_script(
    dialect: &dyn Dialect,
    name: &str,
    options: &crate::dbms::DatabaseCreationOptions,
    schema: &Schema,
    objects: &str,
) -> Result<Option<String>, String> {
    validate_creation_options(dialect, options)?;
    if name.trim().is_empty() || name.ends_with(' ') || name.chars().count() > 64
        || name.chars().any(|c| c.is_control() || c == '\\' || u32::from(c) > 0xffff)
    {
        return Err(format!("{} database name must be at most 64 BMP characters, cannot end in a space, and cannot contain control characters or backslashes.", dialect.label()));
    }
    if !schema.views.is_empty() || !schema.procedures.is_empty() || !schema.functions.is_empty()
        || !schema.sequences.is_empty() || !schema.synonyms.is_empty() || !schema.catalog.is_empty()
        || schema.tables.iter().any(|table| table.native.is_some())
    {
        return Err(format!("Full {} database creation for models with imported tables, views, routines, sequences or catalog objects is not yet supported.", dialect.label()));
    }
    if schema.tables.iter().any(|table| table.schema_name.as_deref().is_some_and(|schema| schema != name)) {
        return Err(format!("Full {} database creation cannot target tables qualified with a different database name.", dialect.label()));
    }
    let mut creation = format!("CREATE DATABASE {}", dialect.quote_identifier(name));
    for (key, keyword) in [("character_set", "CHARACTER SET"), ("collation", "COLLATE")] {
        if let Some(value) = options.get(key) {
            creation.push_str(&format!(" {keyword} = {value}"));
        }
    }
    creation.push(';');
    let commented_objects = objects.split(['\r', '\n'])
        .map(|line| format!("-- {line}"))
        .collect::<Vec<_>>().join("\n");
    Ok(Some(format!(
        "-- Step 1: execute this statement to create the database.\n{creation}\n\n\
         -- Step 2: connect to the new database, then remove the '-- ' prefix from each line below and execute it.\n{commented_objects}",
    )))
}

macro_rules! system {
    ($system:ty, $dbms:expr) => {
        impl Dialect for $system {
            fn dbms(&self) -> Dbms {
                $dbms
            }
            fn quote_identifier(&self, name: &str) -> String {
                format!("`{}`", name.replace('`', "``"))
            }
            fn identifier_quotes(&self) -> &'static [u8] {
                b"`"
            }
            fn reserved_words(&self) -> &'static str {
                dialect::RESERVED
            }
            fn schema_qualified_tables(&self) -> bool {
                true
            }
            fn check_identifier(&self, name: &str) -> Result<(), String> {
                if name.chars().count() > 64 {
                    Err(format!("Identifier '{name}' exceeds 64 characters."))
                } else {
                    Ok(())
                }
            }
            fn type_declaration(&self, column: &Column) -> Result<String, String> {
                let declaration = dialect::type_declaration(column)?;
                super::type_mapping::validate_single_precision(self, &declaration)?;
                let base = declaration.split('(').next().unwrap_or(&declaration).trim().to_ascii_uppercase();
                self.validate_mapped_type(&declaration, &base)?;
                Ok(declaration)
            }
            fn native_type_choices(&self) -> &'static [crate::dbms::NativeTypeChoice] {
                native_types::CHOICES
            }
            fn imported_logical_type(&self, native: &str) -> Option<String> {
                let base = native.split('(').next().unwrap_or(native)
                    .split_whitespace().next().unwrap_or("");
                Some(import::logical_type(base, None).0)
            }
            fn validate_mapped_type(&self, native: &str, base: &str) -> Result<(), String> {
                if matches!(base, "VARCHAR" | "VARBINARY") && !native.contains('(') {
                    return Err(format!("'{native}' requires a length in {}.", self.label()));
                }
                Ok(())
            }
            fn mapped_length_limit(&self, kind: LogicalKind, base: &str) -> Option<u32> {
                match (kind, base) {
                    (LogicalKind::Text, "CHAR") | (LogicalKind::Binary, "BINARY") => Some(255),
                    (LogicalKind::Text, "VARCHAR") | (LogicalKind::Binary, "VARBINARY") => Some(65_535),
                    _ => None,
                }
            }
            fn supports_mapped_decimal(&self, base: &str) -> bool {
                matches!(base, "DECIMAL" | "NUMERIC")
            }
            fn mapped_precision(&self, base: &str) -> Option<(std::ops::RangeInclusive<u8>, Option<u8>)> {
                matches!(base, "TIME" | "DATETIME" | "TIMESTAMP").then_some((0..=6, Some(0)))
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
                dialect::native_type(kind, decimal, length)
            }
            fn default_column_type(&self) -> &'static str {
                "TEXT"
            }
            fn default_key_type(&self) -> Option<&'static str> {
                Some("INT")
            }
            fn sql_parser(&self) -> &'static dyn sqlparser::dialect::Dialect {
                &sqlparser::dialect::MySqlDialect {}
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
        }
        impl Scripter for $system {
            fn ordered_views<'a>(
                &self,
                schema: &'a Schema,
            ) -> Result<Vec<&'a crate::diagram::models::DatabaseView>, String> {
                script::view::ordered(schema, self)
            }
            fn script_stored_view(
                &self,
                view: &crate::diagram::models::DatabaseView,
                _quoting: IdentifierQuoting,
            ) -> Result<String, String> {
                script::view::statement(view, self)
            }
            fn create_script(
                &self,
                model: &Validated<'_>,
                quoting: IdentifierQuoting,
            ) -> Result<String, String> {
                let ddl = script::table::generate(model.schema, quoting, self, None)?;
                script::row_version::append(ddl, model.schema, None, quoting, self)
            }
            fn database_creation_fields(&self) -> &'static [crate::dbms::DatabaseCreationField] {
                &[
                    crate::dbms::DatabaseCreationField { key: "character_set", label: "Character set" },
                    crate::dbms::DatabaseCreationField { key: "collation", label: "Collation" },
                ]
            }
            fn database_creation_status_selector(&self, key: &str) -> Option<crate::dbms::DatabaseCreationStatusSelector> {
                let (key, choices, label): (_, &'static [&'static str], _) = match key {
                    "character_set" => ("character_set", &["utf8mb4", "utf8mb3", "latin1", "ascii"], "Custom character set:"),
                    "collation" => ("collation", &["utf8mb4_unicode_ci", "utf8mb4_general_ci", "utf8mb4_bin", "latin1_swedish_ci"], "Custom collation name:"),
                    _ => return None,
                };
                Some(crate::dbms::DatabaseCreationStatusSelector {
                    key, choices, custom_label: Some(label), default_label: "Automatic default",
                    note: "Common choices; character set and collation must be compatible on the target server.",
                    custom_multiline: false, custom_summary: None,
                })
            }
            fn validate_database_creation_options(&self, options: &crate::dbms::DatabaseCreationOptions) -> Result<(), String> {
                validate_creation_options(self, options)
            }
            fn database_creation_script(
                &self,
                name: &str,
                options: &crate::dbms::DatabaseCreationOptions,
                schema: &Schema,
                objects: &str,
            ) -> Result<Option<String>, String> {
                creation_script(self, name, options, schema, objects)
            }
            fn script_tables(
                &self,
                schema: &Schema,
                selected: Option<u64>,
                quoting: IdentifierQuoting,
            ) -> Result<String, String> {
                let ddl = script::table::generate(schema, quoting, self, selected)?;
                script::row_version::append(ddl, schema, selected, quoting, self)
            }
            fn script_object(
                &self,
                schema: &Schema,
                object: &ObjectScript,
                quoting: IdentifierQuoting,
            ) -> Result<String, String> {
                script::object::generate(schema, object, quoting, self)
            }
        }
        impl SchemaImporter for $system {
            fn import(
                &self,
                source: &DatabaseSource,
                profile: Option<&Profile>,
            ) -> Result<ImportPreview, String> {
                if !matches!(source, DatabaseSource::MySql { .. }) || source.dbms() != $dbms {
                    return Err(format!("The source is not a {} database.", self.label()));
                }
                import::import(
                    profile.ok_or_else(|| {
                        format!("The {} connection profile is missing.", self.label())
                    })?,
                    $dbms,
                )
            }
        }
        impl DatabaseSystem for $system {
            fn is_system_database(&self, name: &str) -> bool {
                matches!(
                    name,
                    "information_schema" | "mysql" | "performance_schema" | "sys"
                )
            }

            fn list_databases(&self, profile: &Profile) -> Result<Vec<String>, String> {
                import::list_databases(profile, $dbms)
            }

            fn capabilities(&self) -> Capabilities {
                Capabilities {
                    server: true,
                    table_triggers: true,
                    column_defaults: true,
                    table_constraints: true,
                    key_constraints: true,
                    relation_grants: true,
                    routine_grants: true,
                    database_grants: true,
                    routines: true,
                    sequences: $dbms == Dbms::MariaDb,
                    query_tabs: true,
                    ssl_modes: true,
                    ..Default::default()
                }
            }
            fn query_backend(
                &self,
                source: &DatabaseSource,
                profile: Option<Profile>,
            ) -> Option<Box<dyn crate::dbms::query::QueryBackend>> {
                if !matches!(source, DatabaseSource::MySql { .. }) || source.dbms() != $dbms {
                    return None;
                }
                Some(Box::new(query::MySqlBackend::new(profile?, $dbms)))
            }
        }
    };
}

system!(MySql, Dbms::MySql);
system!(MariaDb, Dbms::MariaDb);
