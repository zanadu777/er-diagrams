//! Shared MySQL and MariaDB implementation.

pub mod dialect;
pub mod import;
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
                dialect::type_declaration(column)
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
                script::table::generate(model.schema, quoting, self, None)
            }
            fn script_tables(
                &self,
                schema: &Schema,
                selected: Option<u64>,
                quoting: IdentifierQuoting,
            ) -> Result<String, String> {
                script::table::generate(schema, quoting, self, selected)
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
