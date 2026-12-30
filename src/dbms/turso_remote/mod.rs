//! Remote Turso Database (SQL over HTTP).
mod metadata_connection;
mod query;

use crate::dbms::{Capabilities, DatabaseSystem, Dialect, SchemaImporter, Scripter};
use crate::ddl::{Validated, identifier_quoting::IdentifierQuoting, object_script::ObjectScript};
use crate::diagram::{
    Column,
    models::{DatabaseSource, Dbms, Schema},
};
use crate::import::ImportPreview;
use crate::physical_generation::LogicalKind;
use crate::vault::Profile;
use std::cell::RefCell;

pub struct TursoRemote;

pub fn validate_profile(profile: &Profile) -> Result<(), String> {
    if profile.database.trim().is_empty() {
        return Err("Enter a display name for the Turso database.".into());
    }
    open(profile).map(|_| ())
}

fn open(profile: &Profile) -> Result<crate::dbms::turso::remote_transport::Connection, String> {
    crate::dbms::turso::remote_transport::Connection::new(&profile.host, profile.password.clone())
}

fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())
}

impl Dialect for TursoRemote {
    fn dbms(&self) -> Dbms {
        Dbms::TursoRemote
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
            "Remote Turso: one statement at a time; writes require a write-enabled token. Transactions persist across executions.",
        )
    }
}

impl Scripter for TursoRemote {
    fn create_script(
        &self,
        model: &Validated<'_>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        super::turso::script_schema(model.schema, None, quoting, "turso")
    }
    fn database_creation_note(&self) -> Option<&'static str> {
        Some("Turso uses UTF-8 for text; collation is selected per column or expression, not per database. Remote databases are provisioned separately.")
    }
    fn database_creation_status_extras(&self) -> &'static [(&'static str, &'static str)] {
        &[("Encoding", "UTF-8"), ("Collation", "Per column or expression")]
    }
    fn database_creation_script(
        &self, name: &str, options: &crate::dbms::DatabaseCreationOptions, schema: &Schema, objects: &str,
    ) -> Result<Option<String>, String> {
        self.validate_database_creation_options(options)?;
        crate::dbms::creation_name(name, "Turso")?;
        super::turso::validate_modeled_database_creation(schema, "remote Turso")?;
        let commented = crate::dbms::comment_creation_statements(objects);
        Ok(Some(format!(
            "-- Provision a new remote Turso database through the provider or server administration tools.\n\
             -- Suggested database name: {name}; choose a name accepted by the provider.\n\
             -- For Turso Cloud, use 'turso db create <database-name> --tursodb' or its dashboard.\n\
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
        super::turso::script_schema(schema, selected, quoting, "turso")
    }
    fn script_object(
        &self,
        schema: &Schema,
        object: &ObjectScript,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        super::turso::script_object_schema(schema, object, quoting, "turso")
    }
}

impl SchemaImporter for TursoRemote {
    fn import(
        &self,
        source: &DatabaseSource,
        profile: Option<&Profile>,
    ) -> Result<ImportPreview, String> {
        if !matches!(source, DatabaseSource::TursoRemote { .. }) {
            return Err("The source is not a remote Turso database.".into());
        }
        let profile = profile.ok_or("The Turso connection profile is missing.")?;
        if DatabaseSource::from_profile(profile) != *source {
            return Err("The Turso connection profile does not match the database source.".into());
        }
        validate_profile(profile)?;
        runtime()?.block_on(async {
            let connection = metadata_connection::MetadataConnection(RefCell::new(open(profile)?));
            tokio::time::timeout(std::time::Duration::from_secs(120), async {
                let result = super::turso::import::read(&connection).await;
                let close = connection.0.borrow_mut().close().await;
                match (result, close) {
                    (Ok(preview), Ok(())) => Ok(preview),
                    (Err(error), Ok(())) => Err(error),
                    (Ok(_), Err(error)) => Err(format!("Could not close the Turso metadata session: {error}; server resources may remain allocated until the session expires.")),
                    (Err(error), Err(close)) => Err(format!("{error}; could not close the Turso metadata session: {close}; its server-side transaction may remain open until the session expires.")),
                }
            }).await.map_err(|_| "Turso metadata import timed out; its server-side transaction may remain open until the session expires.".to_owned())?
        })
    }
}

impl DatabaseSystem for TursoRemote {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            server: true,
            detailed_metadata: true,
            query_tabs: true,
            ..Default::default()
        }
    }
    fn list_databases(&self, profile: &Profile) -> Result<Vec<String>, String> {
        validate_profile(profile)?;
        let mut backend = query::Backend::new(profile.clone());
        use crate::dbms::query::QueryBackend;
        backend.connect()?;
        backend.close();
        Ok(vec![profile.database.clone()])
    }
    fn query_backend(
        &self,
        source: &DatabaseSource,
        profile: Option<Profile>,
    ) -> Option<Box<dyn crate::dbms::query::QueryBackend>> {
        if !matches!(source, DatabaseSource::TursoRemote { .. }) {
            return None;
        }
        let profile = profile?;
        if DatabaseSource::from_profile(&profile) != *source {
            return None;
        }
        Some(Box::new(query::Backend::new(profile)))
    }
}
