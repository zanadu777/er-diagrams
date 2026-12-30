//! SurrealDB server schema import using the HTTP SQL endpoint.

mod native_types;
mod query;
mod script;

use crate::dbms::{Capabilities, DatabaseSystem, Dialect, SchemaImporter, Scripter};
use crate::ddl::{Validated, identifier_quoting::IdentifierQuoting};
use crate::diagram::{
    Column,
    models::{DatabaseSource, Dbms, Schema},
};
use crate::import::{
    ImportPreview,
    csv::{InferredColumn, InferredTable},
    json::JsonColumn,
    layout::Layout,
};
use crate::physical_generation::LogicalKind;
use crate::vault::Profile;
use reqwest::{Client, Url, redirect::Policy};
use serde_json::Value;
use std::time::Duration;

const MAX_RESPONSE: usize = 8 * 1024 * 1024;
const MAX_TABLES: usize = 1_000;
const MAX_NAME: usize = 1_024;

pub struct SurrealDb;

pub fn validate_profile(profile: &Profile) -> Result<(), String> {
    if profile.dbms != Dbms::SurrealDb {
        return Err("The connection profile is not for SurrealDB.".into());
    }
    let url = Url::parse(profile.host.trim()).map_err(|_| "Enter a valid SurrealDB server URL.")?;
    let loopback = url.scheme() == "http" && url.host_str() == Some("127.0.0.1");
    if (url.scheme() != "https" && !loopback)
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Use an HTTPS SurrealDB URL without credentials or a path; HTTP is allowed only for 127.0.0.1.".into());
    }
    for (name, value) in [
        ("namespace", &profile.namespace),
        ("database", &profile.database),
    ] {
        if value.trim().is_empty()
            || value != value.trim()
            || reqwest::header::HeaderValue::from_str(value).is_err()
        {
            return Err(format!("Enter a valid SurrealDB {name}."));
        }
    }
    if profile.username.trim().is_empty()
        || profile.username.contains(':')
        || profile.password.is_empty()
    {
        return Err("Enter a SurrealDB username and password.".into());
    }
    Ok(())
}

fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())
}

struct Connection<'a> {
    client: Client,
    endpoint: Url,
    profile: &'a Profile,
}

impl<'a> Connection<'a> {
    fn new(profile: &'a Profile) -> Result<Self, String> {
        validate_profile(profile)?;
        let client = Client::builder()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| "Could not initialize SurrealDB HTTPS transport.")?;
        let mut endpoint = Url::parse(profile.host.trim()).map_err(|_| "Invalid SurrealDB URL.")?;
        endpoint.set_path("/sql");
        Ok(Self {
            client,
            endpoint,
            profile,
        })
    }

    async fn execute(&self, sql: &str) -> Result<Vec<Value>, String> {
        let mut response = self
            .client
            .post(self.endpoint.clone())
            .basic_auth(&self.profile.username, Some(&self.profile.password))
            .header("Accept", "application/json")
            .header("Surreal-NS", &self.profile.namespace)
            .header("Surreal-DB", &self.profile.database)
            .header("Content-Type", "text/plain")
            .body(sql.to_owned())
            .send()
            .await
            .map_err(|_| "SurrealDB request failed or timed out.".to_owned())?;
        if !response.status().is_success() {
            return Err(format!(
                "SurrealDB server returned HTTP {}.",
                response.status()
            ));
        }
        let mut data = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "SurrealDB response failed or timed out.")?
        {
            if data.len().saturating_add(chunk.len()) > MAX_RESPONSE {
                return Err("SurrealDB response exceeds the size limit.".into());
            }
            data.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&data).map_err(|_| "Invalid SurrealDB response.".into())
    }

    async fn info(&self, sql: &str) -> Result<Value, String> {
        let mut results = self.execute(sql).await?;
        if results.len() != 1 {
            return Err("Unexpected SurrealDB response count.".into());
        }
        let result = results.pop().ok_or("Missing SurrealDB response.")?;
        if result.get("status").and_then(Value::as_str) != Some("OK") {
            let message = result
                .get("result")
                .and_then(Value::as_str)
                .unwrap_or("Unknown database error.");
            return Err(format!(
                "SurrealDB query failed: {}",
                message.replace(&self.profile.password, "[redacted]")
            ));
        }
        result
            .get("result")
            .cloned()
            .ok_or_else(|| "Missing SurrealDB query result.".into())
    }
}

impl Dialect for SurrealDb {
    fn dbms(&self) -> Dbms {
        Dbms::SurrealDb
    }
    fn native_type_choices(&self) -> &'static [crate::dbms::NativeTypeChoice] {
        native_types::CHOICES
    }
    fn imported_logical_type(&self, native: &str) -> Option<String> {
        Some(logical_field_type(native).into())
    }
    fn reserved_words(&self) -> &'static str {
        "SELECT FROM WHERE DEFINE TABLE FIELD INFO"
    }
    fn identifier_quotes(&self) -> &'static [u8] {
        b"`"
    }
    fn type_declaration(&self, column: &Column) -> Result<String, String> {
        if column.data_type.trim().is_empty() || column.data_type.contains('\0') {
            return Err("Invalid SurrealDB field type.".into());
        }
        Ok(column.data_type.clone())
    }
    fn native_type(&self, kind: LogicalKind, _: Option<(u8, u8)>, _: Option<u32>) -> String {
        match kind {
            LogicalKind::Text => "string",
            LogicalKind::Integer => "int",
            LogicalKind::Boolean => "bool",
            LogicalKind::Real => "float",
            LogicalKind::Decimal => "decimal",
            LogicalKind::Uuid => "uuid",
            LogicalKind::Date => "date",
            LogicalKind::Time => "time",
            LogicalKind::DateTime => "datetime",
            LogicalKind::Binary => "bytes",
        }
        .into()
    }
    fn sql_parser(&self) -> &'static dyn sqlparser::dialect::Dialect {
        &sqlparser::dialect::GenericDialect {}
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
            "SurrealQL can change data and schema. HTTP requests are stateless; transactions and variables do not persist between executions.",
        )
    }
}

impl Scripter for SurrealDb {
    fn create_script(
        &self,
        model: &Validated<'_>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script::generate(model, quoting, None)
    }
    fn database_creation_note(&self) -> Option<&'static str> {
        Some("SurrealDB strings support Unicode; collation can be requested in ORDER BY. Database-wide encoding and collation creation settings are not exposed.")
    }
    fn database_creation_status_extras(&self) -> &'static [(&'static str, &'static str)] {
        &[("Encoding", "Unicode strings"), ("Collation", "Per ORDER BY")]
    }
    fn database_creation_script(
        &self, name: &str, options: &crate::dbms::DatabaseCreationOptions, schema: &Schema, objects: &str,
    ) -> Result<Option<String>, String> {
        self.validate_database_creation_options(options)?;
        crate::dbms::creation_name(name, "SurrealDB")?;
        crate::dbms::validate_modeled_creation(schema, "SurrealDB")?;
        if schema.tables.iter().any(|table| table.schema_name.as_deref().is_some_and(|name| !name.is_empty())) {
            return Err("Full SurrealDB database creation cannot script schema-qualified tables.".into());
        }
        let quoted = table_identifier(name).ok_or("SurrealDB database name cannot be safely quoted.")?;
        let commented = crate::dbms::comment_creation_statements(objects);
        Ok(Some(format!(
            "-- In a SurrealDB client, select the existing target namespace with an authorized account.\n\
             -- Confirm the database does not already exist, then remove the prefix and execute:\n\
             -- DEFINE DATABASE {quoted};\n\n\
             -- Configure a connection to that namespace and new database; HTTP requests are stateless.\n\
             -- Remove the '-- ' prefix below and execute the object statements on the new connection.\n{commented}"
        )))
    }
    fn script_tables(
        &self,
        schema: &Schema,
        selected: Option<u64>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        let model = Validated::new(schema, self)?;
        script::generate(&model, quoting, selected)
    }
}

fn identifier_safe(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

fn table_identifier(name: &str) -> Option<String> {
    if name.is_empty()
        || name != name.trim()
        || name
            .chars()
            .any(|c| c == '`' || c == '\\' || c.is_control())
    {
        return None;
    }
    Some(format!("`{name}`"))
}

fn logical_field_type(kind: &str) -> &'static str {
    let kind = kind
        .strip_prefix("option<")
        .and_then(|inner| inner.strip_suffix('>'))
        .unwrap_or(kind);
    match kind {
        "bool" => "BOOLEAN",
        "int" | "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" => "INTEGER",
        "float" | "f16" | "f32" | "f64" => "REAL",
        "decimal" | "bigdecimal" | "number" => "DECIMAL",
        "date" => "DATE",
        "time" => "TIME",
        "datetime" | "timestamp" => "DATETIME",
        "uuid" => "UUID",
        "bytes" => "BINARY",
        _ => "TEXT",
    }
}

async fn read(connection: &Connection<'_>) -> Result<ImportPreview, String> {
    let info = connection.info("INFO FOR DB STRUCTURE;").await?;
    let objects = info
        .get("tables")
        .and_then(Value::as_array)
        .ok_or("SurrealDB did not return structured table metadata; SurrealDB 4.x is required.")?;
    if objects.len() > MAX_TABLES {
        return Err("SurrealDB has too many tables to import.".into());
    }
    if objects.is_empty() {
        return Err("The SurrealDB database contains no defined tables.".into());
    }
    let mut tables = Vec::new();
    let mut native_types = Vec::new();
    let mut table_definitions = Vec::new();
    let mut views = Vec::new();
    let mut total_fields = 0usize;
    let mut total_bytes = 0usize;
    let mut warnings = Vec::new();
    // These omissions prevent complete refresh but are retained or stated as script prerequisites.
    let mut nonblocking_warnings = Vec::new();
    let compatibility = match info.get("compatibility") {
        Some(value) => {
            let level = match value.as_u64() {
                Some(3) => Some(3),
                Some(4) => Some(4),
                _ => None,
            };
            if let Some(level) = level {
                nonblocking_warnings.push(format!(
                    "SurrealDB database compatibility level {level} must be configured separately from table scripts."
                ));
            } else {
                warnings.push(
                    "SurrealDB database compatibility level is invalid or unsupported.".into(),
                );
            }
            level
        }
        None => None,
    };
    if let Some(properties) = info.as_object() {
        for (key, value) in properties {
            if !matches!(key.as_str(), "tables" | "compatibility") && has_metadata_items(value) {
                warnings.push(format!(
                    "SurrealDB database metadata '{key}' was not imported."
                ));
            }
        }
    }
    for object in objects {
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .ok_or("Invalid SurrealDB table name.")?;
        if name.len() > MAX_NAME {
            return Err("SurrealDB table name exceeds the import size limit.".into());
        }
        total_bytes = total_bytes.saturating_add(name.len());
        if total_bytes > MAX_RESPONSE {
            return Err("SurrealDB schema exceeds the import size limit.".into());
        }
        if object.get("view").is_some_and(|view| !view.is_null()) {
            if object.as_object().is_some_and(|properties| {
                properties
                    .keys()
                    .any(|key| !matches!(key.as_str(), "name" | "view"))
            }) {
                warnings.push(format!(
                    "SurrealDB view '{name}' contains metadata that was not imported."
                ));
            }
            views.push(crate::diagram::models::DatabaseView {
                name: name.to_owned(),
                schema_name: None,
                definition: None,
                postgres_materialized: None,
                sql_server: None,
                triggers: Vec::new(),
            });
            continue;
        }
        let Some(identifier) = table_identifier(name) else {
            warnings.push(format!(
                "SurrealDB table '{name}' was skipped because its name cannot be safely quoted."
            ));
            continue;
        };
        let info = connection
            .info(&format!("INFO FOR TABLE {identifier} STRUCTURE;"))
            .await?;
        let schema_mode = match object.get("schemafull") {
            Some(Value::Bool(true)) => "SCHEMAFULL",
            Some(Value::Bool(false)) => "SCHEMALESS",
            _ => {
                warnings.push(format!(
                    "SurrealDB schema mode for table '{name}' was not returned."
                ));
                ""
            }
        };
        let relation = object
            .get("kind")
            .and_then(relation_definition)
            .filter(|relation| {
                matches!(schema_mode, "SCHEMAFULL" | "SCHEMALESS")
                    && (!relation.lightweight
                        || (schema_mode == "SCHEMALESS" && relation.enforced))
            });
        if schema_mode == "SCHEMALESS"
            && !relation.as_ref().is_some_and(|relation| relation.lightweight)
        {
            nonblocking_warnings.push(format!(
                "SurrealDB schemaless table '{name}' may contain undeclared fields that were not imported."
            ));
        }
        if schema_mode == "SCHEMALESS" && object.get("kind").is_none() {
            warnings.push(format!("SurrealDB table type for '{name}' was not returned."));
        }
        if relation.is_some() {
            nonblocking_warnings.push(format!(
                "SurrealDB graph table '{name}' is not represented as diagram relationships."
            ));
        }
        if object.as_object().is_some_and(|properties| {
            properties.iter().any(|(key, value)| match key.as_str() {
                "name" | "view" | "schemafull" => false,
                "id" => !value.is_u64(),
                "drop" => value != &Value::Bool(false),
                "kind" => {
                    relation.is_none()
                        && value.as_object().is_none_or(|kind| {
                            let expected = match schema_mode {
                                "SCHEMAFULL" => "NORMAL",
                                "SCHEMALESS" => "ANY",
                                _ => return true,
                            };
                            kind.len() != 1
                                || kind.get("kind").and_then(Value::as_str) != Some(expected)
                        })
                }
                "permissions" => !default_permissions(
                    value,
                    &["create", "delete", "select", "update"],
                    false,
                ),
                _ => true,
            })
        }) {
            warnings.push(format!(
                "SurrealDB table '{name}' contains metadata that was not imported."
            ));
        }
        let fields = info.get("fields").and_then(Value::as_array).ok_or(
            "SurrealDB did not return structured field metadata; SurrealDB 4.x is required.",
        )?;
        let mut columns = Vec::new();
        let mut types = Vec::new();
        for field in fields {
            let field_name = field
                .get("name")
                .and_then(Value::as_str)
                .ok_or("Invalid SurrealDB field name.")?;
            if field_name.len() > MAX_NAME {
                return Err("SurrealDB field name exceeds the import size limit.".into());
            }
            total_fields = total_fields.saturating_add(1);
            total_bytes = total_bytes.saturating_add(field_name.len());
            if total_fields > 10_000 || total_bytes > MAX_RESPONSE {
                return Err("SurrealDB schema exceeds the import size limit.".into());
            }
            if !identifier_safe(field_name) {
                warnings.push(format!(
                    "Nested or quoted SurrealDB field '{name}.{field_name}' was not imported."
                ));
                continue;
            }
            let kind = match field.get("kind") {
                None | Some(Value::Null) => {
                    warnings.push(format!(
                        "SurrealDB field '{name}.{field_name}' has no declared type; its definition cannot be reproduced safely."
                    ));
                    "any"
                }
                Some(Value::String(kind)) => kind.as_str(),
                _ => return Err(format!("Invalid field type for '{name}.{field_name}'.")),
            };
            total_bytes = total_bytes.saturating_add(kind.len());
            if total_bytes > MAX_RESPONSE {
                return Err("SurrealDB schema exceeds the import size limit.".into());
            }
            if field.as_object().is_some_and(|properties| {
                properties.iter().any(|(key, value)| match key.as_str() {
                    "name" | "kind" => false,
                    "table" => value.as_str() != Some(name),
                    "readonly" => value != &Value::Bool(false),
                    "permissions" => {
                        !default_permissions(value, &["create", "select", "update"], true)
                    }
                    _ => true,
                })
            }) {
                warnings.push(format!(
                    "SurrealDB field '{name}.{field_name}' contains metadata that was not imported."
                ));
            }
            if kind.contains("record<")
                && !(relation.is_some() && matches!(field_name, "in" | "out"))
            {
                warnings.push(format!(
                    "SurrealDB record field '{name}.{field_name}' is not represented as a diagram relationship."
                ));
            }
            columns.push(InferredColumn {
                name: field_name.to_owned(),
                data_type: logical_field_type(kind).into(),
                length: None,
                nullable: true,
                primary_key: false,
                json: JsonColumn::default(),
            });
            types.push(kind.to_owned());
        }
        if let Some(relation) = &relation {
            if relation.lightweight && fields.len() != 2 {
                warnings.push(format!(
                    "SurrealDB lightweight graph table '{name}' has unexpected field definitions."
                ));
            }
            for (field_name, endpoints) in [
                ("in", &relation.in_tables),
                ("out", &relation.out_tables),
            ] {
                let matches = columns
                    .iter()
                    .zip(&types)
                    .filter(|(field, _)| field.name == field_name)
                    .filter(|(_, kind)| relation_field_matches(kind, endpoints))
                    .count();
                if matches != 1 {
                    warnings.push(format!(
                        "SurrealDB graph table '{name}' has missing or inconsistent '{field_name}' field metadata."
                    ));
                }
            }
        }
        tables.push(InferredTable {
            name: name.to_owned(),
            schema_name: None,
            layout: Layout::default(),
            json_table_prefix: None,
            columns,
            rows: 0,
        });
        native_types.push(types);
        if let Some(properties) = info.as_object() {
            for key in ["indexes", "events", "tables"] {
                if properties
                    .get(key)
                    .map_or(relation.is_some() || schema_mode == "SCHEMALESS", |value| {
                        !value.is_array() || has_metadata_items(value)
                    })
                {
                    warnings.push(format!(
                        "SurrealDB {key} on table '{name}' was not imported."
                    ));
                }
            }
            if properties.iter().any(|(key, value)| match key.as_str() {
                "fields" | "indexes" | "events" | "tables" => false,
                "lives" => !value.is_array(),
                "migrations" => !empty_migrations(value),
                _ => true,
            }) {
                warnings.push(format!(
                    "SurrealDB table structure for '{name}' contains metadata that was not imported."
                ));
            }
        }
        table_definitions.push(crate::ddl::metadata::TableDefinition {
            original_name: name.to_owned(),
            dialect: "surrealdb".into(),
            storage: schema_mode.into(),
            surrealdb_relation: relation,
            ..Default::default()
        });
    }
    if tables.is_empty() {
        return Err("No SurrealDB tables could be imported.".into());
    }
    if !views.is_empty() {
        let info = connection.info("INFO FOR DB;").await?;
        let definitions = info
            .get("tables")
            .and_then(Value::as_object)
            .ok_or("SurrealDB did not return table definitions.")?;
        for view in &mut views {
            match definitions.get(&view.name) {
                None | Some(Value::Null) => warnings.push(format!(
                    "SurrealDB view '{}' was imported without its definition.",
                    view.name
                )),
                Some(Value::String(definition)) if !definition.trim().is_empty() => {
                    total_bytes = total_bytes.saturating_add(definition.len());
                    if total_bytes > MAX_RESPONSE {
                        return Err("SurrealDB schema exceeds the import size limit.".into());
                    }
                    view.definition = Some(definition.clone());
                }
                Some(Value::String(_)) => warnings.push(format!(
                    "SurrealDB view '{}' was imported without its definition.",
                    view.name
                )),
                Some(_) => {
                    return Err(format!(
                        "Invalid definition for SurrealDB view '{}'.",
                        view.name
                    ));
                }
            }
        }
    }
    if !warnings.is_empty() {
        for definition in &mut table_definitions {
            definition
                .unsupported
                .push("Import warnings indicate omitted or ambiguous schema metadata".into());
        }
    }
    warnings.extend(nonblocking_warnings);
    Ok(ImportPreview { database_properties: None,
        case_sensitive_names: false,
        selected: vec![true; tables.len()],
        tables,
        native_types,
        table_definitions,
        warnings,
        links: Vec::new(),
        views,
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: crate::ddl::metadata::DatabaseCatalog {
            surrealdb_compatibility: compatibility,
            ..Default::default()
        },
        procedures: Vec::new(),
        functions: Vec::new(),
        layout: Layout::default(),
    })
}

fn relation_definition(value: &Value) -> Option<crate::ddl::metadata::SurrealDbRelationDefinition> {
    let properties = value.as_object()?;
    if properties.keys().any(|key| {
        !matches!(key.as_str(), "kind" | "in" | "out" | "enforced" | "lightweight")
    }) || properties.get("kind")?.as_str()? != "RELATION" {
        return None;
    }
    let lightweight = match properties.get("lightweight") {
        None => false,
        Some(Value::Bool(lightweight)) => *lightweight,
        _ => return None,
    };
    let read_tables = |key| -> Option<Vec<String>> {
        let tables = properties.get(key)?.as_array()?;
        if tables.is_empty() || tables.len() > MAX_TABLES {
            return None;
        }
        let names = tables
            .iter()
            .map(|table| {
                let name = table.as_str()?;
                (name.len() <= MAX_NAME && simple_relation_identifier(name))
                    .then(|| name.to_owned())
            })
            .collect::<Option<Vec<_>>>()?;
        let mut unique = std::collections::HashSet::new();
        names.iter().all(|name| unique.insert(name)).then_some(names)
    };
    Some(crate::ddl::metadata::SurrealDbRelationDefinition {
        in_tables: read_tables("in")?,
        out_tables: read_tables("out")?,
        enforced: properties.get("enforced")?.as_bool()?,
        lightweight,
    })
}

fn simple_relation_identifier(name: &str) -> bool {
    name.as_bytes()
        .first()
        .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
        && identifier_safe(name)
}

fn relation_field_matches(kind: &str, endpoints: &[String]) -> bool {
    let Some(inner) = kind
        .trim()
        .strip_prefix("record<")
        .and_then(|kind| kind.strip_suffix('>'))
    else {
        return false;
    };
    inner
        .split('|')
        .map(str::trim)
        .eq(endpoints.iter().map(String::as_str))
}

fn has_metadata_items(value: &Value) -> bool {
    value.as_array().is_some_and(|values| !values.is_empty())
        || value.as_object().is_some_and(|values| !values.is_empty())
        || (!value.is_null() && !value.is_array() && !value.is_object())
}

fn default_permissions(value: &Value, names: &[&str], default: bool) -> bool {
    value.as_object().is_some_and(|permissions| {
        permissions.len() == names.len()
            && names
                .iter()
                .all(|name| permissions.get(*name).and_then(Value::as_bool) == Some(default))
    })
}

fn empty_migrations(value: &Value) -> bool {
    value.as_object().is_some_and(|migrations| {
        migrations.len() == 3
            && migrations.get("generation").is_some_and(Value::is_u64)
            && ["guaranteed", "migrations"].iter().all(|key| {
                migrations
                    .get(*key)
                    .and_then(Value::as_array)
                    .is_some_and(Vec::is_empty)
            })
    })
}

impl SchemaImporter for SurrealDb {
    fn import(
        &self,
        source: &DatabaseSource,
        profile: Option<&Profile>,
    ) -> Result<ImportPreview, String> {
        if !matches!(source, DatabaseSource::SurrealDb { .. }) {
            return Err("The source is not a SurrealDB server.".into());
        }
        let profile = profile.ok_or("The SurrealDB connection profile is missing.")?;
        if DatabaseSource::from_profile(profile) != *source {
            return Err("The SurrealDB profile does not match the database source.".into());
        }
        let connection = Connection::new(profile)?;
        runtime()?.block_on(async {
            tokio::time::timeout(Duration::from_secs(120), read(&connection))
                .await
                .map_err(|_| "SurrealDB metadata import timed out.".to_owned())?
        })
    }
}

impl DatabaseSystem for SurrealDb {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            server: true,
            query_tabs: true,
            ..Default::default()
        }
    }
    fn query_backend(
        &self,
        source: &DatabaseSource,
        profile: Option<Profile>,
    ) -> Option<Box<dyn crate::dbms::query::QueryBackend>> {
        let profile = profile?;
        if !matches!(source, DatabaseSource::SurrealDb { .. })
            || DatabaseSource::from_profile(&profile) != *source
        {
            return None;
        }
        Some(Box::new(query::Backend::new(profile)))
    }
    fn row_count_backend(
        &self,
        _: &DatabaseSource,
        _: Option<Profile>,
    ) -> Option<Box<dyn crate::dbms::query::QueryBackend>> {
        None
    }
    fn list_databases(&self, profile: &Profile) -> Result<Vec<String>, String> {
        let connection = Connection::new(profile)?;
        runtime()?.block_on(async {
            connection.info("INFO FOR DB;").await?;
            Ok(vec![profile.database.clone()])
        })
    }
}
