//! Remote libSQL integration.
mod metadata_connection;
mod query;
mod transport;

/// Exercise the shared schema reader against a libSQL connection.
#[cfg(feature = "test-support")]
pub async fn import_connection(
    connection: &::libsql::Connection,
) -> Result<crate::import::ImportPreview, String> {
    super::turso::import::read(connection).await
}

#[cfg(feature = "test-support")]
pub fn test_query_backend(
    profile: crate::vault::Profile,
    timeout: std::time::Duration,
) -> Box<dyn crate::dbms::query::QueryBackend> {
    Box::new(query::Backend::new(profile).with_query_timeout(timeout))
}

#[cfg(feature = "test-support")]
pub fn test_import_with_timeout(
    profile: &crate::vault::Profile,
    timeout: std::time::Duration,
) -> Result<crate::import::ImportPreview, String> {
    import_with_timeout(profile, timeout)
}

use crate::dbms::{Capabilities, DatabaseSystem, Dialect, SchemaImporter, Scripter};
use crate::ddl::{Validated, identifier_quoting::IdentifierQuoting, object_script::ObjectScript};
use crate::diagram::{
    Column,
    models::{DatabaseSource, Dbms, Schema},
};
use crate::import::ImportPreview;
use crate::physical_generation::LogicalKind;
use crate::vault::Profile;

pub struct LibSql;

pub fn validate_profile(profile: &Profile) -> Result<(), String> {
    transport::validate(profile)
}

impl Dialect for LibSql {
    fn dbms(&self) -> Dbms {
        Dbms::LibSql
    }
    fn native_type_choices(&self) -> &'static [crate::dbms::NativeTypeChoice] {
        super::sqlite::SQLITE.native_type_choices()
    }
    fn imported_logical_type(&self, native: &str) -> Option<String> {
        super::sqlite::SQLITE.imported_logical_type(native)
    }
    fn reserved_words(&self) -> &'static str {
        super::sqlite::SQLITE.reserved_words()
    }
    fn identifier_quotes(&self) -> &'static [u8] {
        b"[\"`"
    }
    fn type_declaration(&self, column: &Column) -> Result<String, String> {
        super::sqlite::SQLITE.type_declaration(column)
    }
    fn native_type(
        &self,
        kind: LogicalKind,
        decimal: Option<(u8, u8)>,
        length: Option<u32>,
    ) -> String {
        super::sqlite::SQLITE.native_type(kind, decimal, length)
    }
    fn sql_parser(&self) -> &'static dyn sqlparser::dialect::Dialect {
        &sqlparser::dialect::SQLiteDialect {}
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
        Some(
            "Remote libSQL: one statement at a time; writes require a write-enabled token. Transaction state may be unknown after queries.",
        )
    }
}

impl Scripter for LibSql {
    fn create_script(
        &self,
        model: &Validated<'_>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        super::turso::script_schema(model.schema, None, quoting, "libsql")
    }
    fn database_creation_note(&self) -> Option<&'static str> {
        Some("Remote libSQL database provisioning and encoding depend on the provider; collations are specified per column or expression.")
    }
    fn database_creation_status_extras(&self) -> &'static [(&'static str, &'static str)] {
        &[("Encoding", "Provider dependent"), ("Collation", "Per column or expression")]
    }
    fn database_creation_script(
        &self, name: &str, options: &crate::dbms::DatabaseCreationOptions, schema: &Schema, objects: &str,
    ) -> Result<Option<String>, String> {
        self.validate_database_creation_options(options)?;
        crate::dbms::creation_name(name, "libSQL")?;
        super::turso::validate_modeled_database_creation(schema, "remote libSQL")?;
        let commented = crate::dbms::comment_creation_statements(objects);
        Ok(Some(format!(
            "-- Provision a new libSQL database through the provider or server administration tools.\n\
             -- Suggested database name: {name}; choose a name accepted by the provider.\n\
             -- If using Turso Cloud, use its CLI or dashboard to create a libSQL database.\n\
             -- Connect to the new database with a write-enabled token, remove the '-- ' prefix below,\n\
             -- and execute each statement separately. Do not include credentials in this script.\n{commented}"
        )))
    }
    fn script_tables(
        &self,
        schema: &Schema,
        selected: Option<u64>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        super::turso::script_schema(schema, selected, quoting, "libsql")
    }
    fn script_object(
        &self,
        schema: &Schema,
        object: &ObjectScript,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        super::turso::script_object_schema(schema, object, quoting, "libsql")
    }
}

impl SchemaImporter for LibSql {
    fn import(
        &self,
        source: &DatabaseSource,
        profile: Option<&Profile>,
    ) -> Result<ImportPreview, String> {
        if !matches!(source, DatabaseSource::LibSql { .. }) {
            return Err("The source is not a remote libSQL database.".into());
        }
        let profile = profile.ok_or("The libSQL connection profile is missing.")?;
        if DatabaseSource::from_profile(profile) != *source {
            return Err("The libSQL connection profile does not match the database source.".into());
        }
        import_with_timeout(profile, std::time::Duration::from_secs(120))
    }
}

fn import_with_timeout(
    profile: &Profile,
    timeout: std::time::Duration,
) -> Result<ImportPreview, String> {
    transport::runtime()?.block_on(async {
        let connection = transport::open(profile).await?;
        let mut preview = tokio::time::timeout(timeout, super::turso::import::read(&connection))
            .await
            .map_err(|_| {
                "libSQL metadata import timed out; its server-side transaction may remain open until the session expires.".to_owned()
            })?
            .map_err(|error| transport::redact(error, &profile.password))?;
        for definition in &mut preview.table_definitions {
            definition.dialect = "libsql".into();
        }
        for warning in &mut preview.warnings {
            *warning = warning.replace("Turso", "libSQL");
        }
        Ok(preview)
    })
}

impl DatabaseSystem for LibSql {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            server: true,
            detailed_metadata: true,
            query_tabs: true,
            ..Default::default()
        }
    }
    fn list_databases(&self, profile: &Profile) -> Result<Vec<String>, String> {
        transport::runtime()?.block_on(async {
            let connection = transport::open(profile).await?;
            tokio::time::timeout(std::time::Duration::from_secs(30), async {
                let mut rows = connection
                    .query("SELECT 1", ())
                    .await
                    .map_err(|error| transport::redact(error.to_string(), &profile.password))?;
                rows.next()
                    .await
                    .map_err(|error| transport::redact(error.to_string(), &profile.password))?
                    .ok_or("libSQL connection check returned no rows.")?;
                Ok::<(), String>(())
            })
            .await
            .map_err(|_| "libSQL connection check timed out.".to_owned())??;
            Ok(vec![profile.database.clone()])
        })
    }
    fn query_backend(
        &self,
        source: &DatabaseSource,
        profile: Option<Profile>,
    ) -> Option<Box<dyn crate::dbms::query::QueryBackend>> {
        if matches!(source, DatabaseSource::LibSql { .. }) {
            let profile = profile?;
            if DatabaseSource::from_profile(&profile) != *source {
                return None;
            }
            Some(Box::new(query::Backend::new(profile)))
        } else {
            None
        }
    }
}
