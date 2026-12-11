use crate::dbms::postgres::POSTGRES;

pub mod metadata;
use crate::import::{
    csv::{InferredColumn, InferredTable},
    json::JsonColumn,
    layout::Layout,
    plan::{InferredForeignKeyPart, InferredLink},
    ImportPreview,
};
use crate::{diagram::models::PgSslMode, vault::Profile};
use std::{collections::HashMap, time::Duration};

pub(super) const USER_SCHEMAS: &str = "n.nspname NOT IN ('pg_catalog', 'information_schema') \
    AND n.nspname NOT LIKE 'pg\\_toast%' AND n.nspname NOT LIKE 'pg\\_temp\\_%'";

pub fn import(profile: &Profile) -> Result<ImportPreview, String> {
    validate(profile)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime
        .block_on(async { tokio::time::timeout(Duration::from_secs(60), read_schema(profile)).await })
        .map_err(|_| "PostgreSQL connection or schema query timed out.".to_owned())?
}

pub(crate) fn validate(profile: &Profile) -> Result<(), String> {
    if profile.host.trim().is_empty() || profile.database.trim().is_empty() {
        return Err("Enter the server host and database name.".into());
    }
    if profile.username.trim().is_empty() {
        return Err("Enter the PostgreSQL username.".into());
    }
    Ok(())
}

pub fn config(profile: &Profile) -> Result<tokio_postgres::Config, String> {
    validate(profile)?;
    let port: u16 = profile.port.trim().parse().map_err(|_| "Enter a valid TCP port.")?;
    if port == 0 {
        return Err("Enter a valid TCP port.".into());
    }
    let mut config = tokio_postgres::Config::new();
    config
        .host(profile.host.trim())
        .port(port)
        .dbname(profile.database.trim())
        .user(profile.username.trim())
        .application_name("ER Diagram Editor")
        .connect_timeout(Duration::from_secs(30))
        .ssl_mode(match profile.ssl_mode {
            PgSslMode::Disable => tokio_postgres::config::SslMode::Disable,
            PgSslMode::Prefer => tokio_postgres::config::SslMode::Prefer,
            PgSslMode::Require => tokio_postgres::config::SslMode::Require,
        });
    if !profile.password.is_empty() {
        config.password(profile.password.as_bytes());
    }
    Ok(config)
}

pub fn tls(profile: &Profile) -> Result<postgres_native_tls::MakeTlsConnector, String> {
    let mut builder = native_tls::TlsConnector::builder();
    if profile.trust_server_certificate {
        builder.danger_accept_invalid_certs(true).danger_accept_invalid_hostnames(true);
    } else if !profile.ca_file.trim().is_empty() {
        let path = profile.ca_file.trim();
        let bytes = std::fs::read(path).map_err(|error| format!("Could not read CA file {path}: {error}"))?;
        let certificate = native_tls::Certificate::from_pem(&bytes)
            .or_else(|_| native_tls::Certificate::from_der(&bytes))
            .map_err(|error| format!("Invalid CA file {path}: {error}"))?;
        builder.add_root_certificate(certificate);
    }
    let connector = builder.build().map_err(|error| format!("Could not initialize TLS: {error}"))?;
    Ok(postgres_native_tls::MakeTlsConnector::new(connector))
}

pub async fn connect(profile: &Profile) -> Result<tokio_postgres::Client, String> {
    let config = config(profile)?;
    let (client, connection) = config.connect(tls(profile)?).await.map_err(|error| {
        format!("Could not connect to PostgreSQL {}:{} / {}: {}", profile.host.trim(), profile.port.trim(),
            profile.database.trim(), describe(&error))
    })?;
    tokio::spawn(async move {
        let _ = connection.await;
    });
    Ok(client)
}

pub(crate) fn describe(error: &tokio_postgres::Error) -> String {
    match error.as_db_error() {
        Some(db) => format!("{} ({})", db.message(), db.code().code()),
        None => {
            let mut text = error.to_string();
            let mut source = std::error::Error::source(error);
            while let Some(inner) = source {
                text.push_str(&format!(": {inner}"));
                source = inner.source();
            }
            text
        }
    }
}

pub(super) async fn query(client: &tokio_postgres::Client, what: &str, sql: &str) -> Result<Vec<tokio_postgres::Row>, String> {
    client.query(sql, &[]).await.map_err(|error| format!("Could not query {what}: {}", describe(&error)))
}

pub(super) fn get<'a, T: tokio_postgres::types::FromSql<'a>>(row: &'a tokio_postgres::Row, index: usize) -> Result<T, String> {
    row.try_get(index).map_err(|error| format!("Unexpected PostgreSQL catalog value: {error}"))
}

pub fn columns_sql() -> String {
    format!("SELECT c.oid::int8, n.nspname, c.relname, a.attnum::int4, a.attname, \
        format_type(a.atttypid, a.atttypmod), a.attnotnull, \
        EXISTS (SELECT 1 FROM pg_constraint k WHERE k.conrelid = c.oid AND k.contype = 'p' AND a.attnum = ANY (k.conkey)), \
        b.typname, CASE WHEN t.typtype = 'd' THEN t.typtypmod ELSE a.atttypmod END, \
        (t.typcategory = 'A' OR b.typcategory = 'A'), (b.typtype = 'e') \
        FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
        JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped \
        JOIN pg_type t ON t.oid = a.atttypid \
        JOIN pg_type b ON b.oid = CASE WHEN t.typtype = 'd' THEN t.typbasetype ELSE t.oid END \
        WHERE c.relkind IN ('r', 'p') AND NOT c.relispartition AND {USER_SCHEMAS} \
        ORDER BY n.nspname, c.relname, a.attnum")
}

pub fn foreign_keys_sql() -> String {
    "SELECT k.oid::int8, k.conrelid::int8, k.confrelid::int8, x.src::int4, x.dst::int4, \
        x.ord::int4, cardinality(k.conkey)::int4 \
        FROM pg_constraint k CROSS JOIN LATERAL unnest(k.conkey, k.confkey) WITH ORDINALITY AS x(src, dst, ord) \
        WHERE k.contype = 'f' ORDER BY k.oid, x.ord".into()
}

pub fn views_sql() -> String {
    format!("SELECT n.nspname, c.relname, c.relkind::text, pg_get_viewdef(c.oid, true) \
        FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
        WHERE c.relkind IN ('v', 'm') AND {USER_SCHEMAS} ORDER BY n.nspname, c.relname")
}

pub async fn read_schema(profile: &Profile) -> Result<ImportPreview, String> {
    let client = connect(profile).await?;
    // An empty search path makes format_type and pg_get_viewdef schema-qualify every user object.
    client
        .batch_execute("SET search_path = pg_catalog; BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .await
        .map_err(|error| format!("Could not start a read-only snapshot: {}", describe(&error)))?;
    let mut tables = Vec::<InferredTable>::new();
    let mut native_types: Vec<Vec<String>> = Vec::new();
    let mut table_ids = HashMap::new();
    let mut column_ids = HashMap::new();
    for row in query(&client, "columns", &columns_sql()).await? {
        let object: i64 = get(&row, 0)?;
        let schema: String = get(&row, 1)?;
        let name: String = get(&row, 2)?;
        let attnum: i32 = get(&row, 3)?;
        let primary_key: bool = get(&row, 7)?;
        let not_null: bool = get(&row, 6)?;
        let index = *table_ids.entry(object).or_insert_with(|| {
            tables.push(InferredTable {
                layout: Layout::default(),
                name: format!("{schema}.{name}"),
                json_table_prefix: None,
                columns: Vec::new(),
                rows: 0,
            });
            native_types.push(Vec::new());
            tables.len() - 1
        });
        let (data_type, length) = logical_type(&get::<String>(&row, 8)?, get(&row, 9)?, get(&row, 10)?, get(&row, 11)?);
        native_types[index].push(get(&row, 5)?);
        column_ids.insert((object, attnum), tables[index].columns.len());
        tables[index].columns.push(InferredColumn {
            name: get(&row, 4)?,
            data_type,
            length,
            nullable: !not_null && !primary_key,
            primary_key,
            json: JsonColumn::default(),
        });
    }
    if tables.is_empty() {
        return Err("No accessible user tables were found in this database.".into());
    }
    let mut links = Vec::new();
    for row in query(&client, "foreign keys", &foreign_keys_sql()).await? {
        let constraint: i64 = get(&row, 0)?;
        let (child_id, parent_id): (i64, i64) = (get(&row, 1)?, get(&row, 2)?);
        let (Some(&child), Some(&parent)) = (table_ids.get(&child_id), table_ids.get(&parent_id)) else {
            // Keys on partitions or in system schemas are not part of the imported model.
            continue;
        };
        let foreign_key = *column_ids.get(&(child_id, get::<i32>(&row, 3)?))
            .ok_or("Foreign-key source column is inaccessible.")?;
        let primary_key = *column_ids.get(&(parent_id, get::<i32>(&row, 4)?))
            .ok_or("Foreign-key target column is inaccessible.")?;
        let (ordinal, count): (i32, i32) = (get(&row, 5)?, get(&row, 6)?);
        if ordinal <= 0 || count <= 0 || ordinal > count {
            return Err("Invalid foreign-key ordinal or column count.".into());
        }
        links.push(InferredLink {
            child,
            parent,
            foreign_key,
            primary_key,
            foreign_key_group: Some(InferredForeignKeyPart {
                group: constraint.to_string(),
                ordinal: (ordinal - 1) as usize,
                count: count as usize,
            }),
        });
    }
    let mut views = Vec::new();
    for row in query(&client, "views", &views_sql()).await? {
        let schema: String = get(&row, 0)?;
        let name: String = get(&row, 1)?;
        let kind: String = get(&row, 2)?;
        let definition: Option<String> = get(&row, 3)?;
        let quote = |name: &str| crate::ddl::identifier_quoting::IdentifierQuoting::WhenNeeded
            .quote(name, POSTGRES);
        views.push(crate::diagram::models::DatabaseView {
            definition: definition.map(|body| format!("CREATE {}VIEW {}.{} AS\n{}",
                if kind == "m" { "MATERIALIZED " } else { "" }, quote(&schema), quote(&name),
                body.trim_end().trim_end_matches(';'))),
            name: format!("{schema}.{name}"),
        });
    }
    let metadata = metadata::read(&client, &table_ids, &tables, &native_types).await?;
    let _ = client.batch_execute("COMMIT").await;
    Ok(ImportPreview {
        views,
        sequences: metadata.sequences,
        synonyms: Vec::new(),
        catalog: metadata.catalog,
        procedures: metadata.procedures,
        functions: metadata.functions,
        table_definitions: metadata.table_definitions,
        selected: vec![true; tables.len()],
        native_types,
        tables,
        links,
        layout: Layout::default(),
    })
}

/// Maps a PostgreSQL base type (domains already resolved) to a database-independent logical type.
pub fn logical_type(base: &str, typmod: i32, array: bool, enumeration: bool) -> (String, Option<u32>) {
    if array || enumeration {
        return ("TEXT".into(), None);
    }
    let modifier = (typmod >= 4).then(|| typmod - 4);
    match base {
        "varchar" | "bpchar" => ("TEXT".into(), modifier.and_then(|length| u32::try_from(length).ok()).filter(|n| *n > 0)),
        "int2" | "int4" | "int8" | "oid" => ("INTEGER".into(), None),
        "bool" => ("BOOLEAN".into(), None),
        "float4" | "float8" => ("REAL".into(), None),
        "money" => ("DECIMAL(19,2)".into(), None),
        "numeric" => match modifier {
            Some(modifier) => {
                let precision = (modifier >> 16) & 0xffff;
                let scale = modifier & 0xffff;
                if (1..=38).contains(&precision) && scale <= precision {
                    (format!("DECIMAL({precision},{scale})"), None)
                } else {
                    ("DECIMAL".into(), None)
                }
            }
            None => ("DECIMAL".into(), None),
        },
        "date" => ("DATE".into(), None),
        "time" | "timetz" => ("TIME".into(), None),
        "timestamp" | "timestamptz" => ("DATETIME".into(), None),
        "bytea" => ("BINARY".into(), None),
        "uuid" => ("UUID".into(), None),
        _ => ("TEXT".into(), None),
    }
}
