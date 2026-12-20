//! Connections and schema import for the MySQL family.

pub mod metadata;

use crate::diagram::models::{DatabaseView, Dbms, PgSslMode};
use crate::import::{
    ImportPreview,
    csv::{InferredColumn, InferredTable},
    json::JsonColumn,
    layout::Layout,
    plan::{InferredForeignKeyPart, InferredLink},
};
use crate::vault::Profile;
use mysql_async::{Conn, OptsBuilder, SslOpts, prelude::Queryable};
use std::{collections::HashMap, time::Duration};

pub fn list_databases(profile: &Profile, expected: Dbms) -> Result<Vec<String>, String> {
    let mut profile = profile.clone();
    profile.database = "information_schema".into();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(60), async {
            let mut conn = connect(&profile, expected).await?;
            let databases = conn
                .query("SHOW DATABASES")
                .await
                .map_err(|e| format!("Could not list databases: {e}"))?;
            conn.disconnect()
                .await
                .map_err(|e| format!("Could not close connection: {e}"))?;
            Ok(databases)
        })
        .await
        .map_err(|_| format!("{} database discovery timed out.", expected.label()))?
    })
}

pub async fn connect(profile: &Profile, expected: Dbms) -> Result<Conn, String> {
    if profile.host.trim().is_empty()
        || profile.database.trim().is_empty()
        || profile.username.trim().is_empty()
    {
        return Err("Enter the server host, database and username.".into());
    }
    let port: u16 = profile
        .port
        .trim()
        .parse()
        .map_err(|_| "Enter a valid TCP port.")?;
    if port == 0 {
        return Err("Enter a valid TCP port.".into());
    }
    let mut ssl = SslOpts::default()
        .with_danger_accept_invalid_certs(profile.trust_server_certificate)
        .with_danger_skip_domain_validation(profile.trust_server_certificate);
    if !profile.trust_server_certificate && !profile.ca_file.trim().is_empty() {
        ssl = ssl.with_root_certs(vec![
            std::path::PathBuf::from(profile.ca_file.trim()).into(),
        ]);
    }
    let host = profile.host.trim();
    let (addresses, cached) = crate::dbms::address_cache::resolve(host, port).await?;
    let builder = OptsBuilder::default()
        .ip_or_hostname(host)
        .tcp_port(port)
        .prefer_socket(false)
        .db_name(Some(profile.database.trim()))
        .user(Some(profile.username.trim()))
        .pass(Some(profile.password.as_str()));
    let mut last_error = None;
    for ip in addresses {
        let builder = builder.clone().resolved_ips(Some(vec![ip]));
        let opts = if profile.ssl_mode == PgSslMode::Disable {
            builder.clone()
        } else {
            builder.clone().ssl_opts(Some(ssl.clone()))
        };
        let attempt = Conn::new(opts).await;
        let result = match attempt {
            Err(mysql_async::Error::Driver(
                mysql_async::DriverError::NoClientSslFlagFromServer,
            )) if profile.ssl_mode == PgSslMode::Prefer => Conn::new(builder).await,
            other => other,
        };
        let mut conn = match result {
            Ok(conn) => conn,
            Err(error) => {
                let retry = matches!(error, mysql_async::Error::Io(_));
                let message = format!("{}: {error}", expected.label());
                if !retry {
                    return Err(crate::dbms::address_cache::failed(
                        host, port, cached, message,
                    ));
                }
                last_error = Some(message);
                continue;
            }
        };
        let version: Option<String> = conn
            .query_first("SELECT VERSION()")
            .await
            .map_err(|e| format!("Could not determine server version: {e}"))?;
        let version = version.ok_or("Server did not return its version.")?;
        let maria = version.to_ascii_lowercase().contains("mariadb");
        if maria != (expected == Dbms::MariaDb) {
            return Err(format!(
                "The server reports {version}; select {} instead.",
                if maria { "MariaDB" } else { "MySQL" }
            ));
        }
        crate::dbms::address_cache::remember(host, port, ip)?;
        return Ok(conn);
    }
    Err(crate::dbms::address_cache::failed(
        host,
        port,
        cached,
        last_error.unwrap_or_else(|| "No usable IP addresses.".into()),
    ))
}

pub fn import(profile: &Profile, expected: Dbms) -> Result<ImportPreview, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(120), read_schema(profile, expected))
            .await
            .map_err(|_| "Connection or schema import timed out.".to_owned())?
    })
}

async fn read_schema(profile: &Profile, expected: Dbms) -> Result<ImportPreview, String> {
    let mut conn = connect(profile, expected).await?;
    let database = profile.database.trim();
    let rows: Vec<mysql_async::Row> = conn.exec(
        "SELECT TABLE_NAME,COLUMN_NAME,COLUMN_TYPE,IS_NULLABLE,COLUMN_KEY,DATA_TYPE,CHARACTER_MAXIMUM_LENGTH \
         FROM information_schema.COLUMNS WHERE TABLE_SCHEMA=? AND TABLE_NAME IN \
         (SELECT TABLE_NAME FROM information_schema.TABLES WHERE TABLE_SCHEMA=? AND TABLE_TYPE='BASE TABLE') \
         ORDER BY TABLE_NAME,ORDINAL_POSITION", (database, database)).await.map_err(|e| format!("Could not read columns: {e}"))?;
    let mut tables: Vec<InferredTable> = Vec::new();
    let mut native_types: Vec<Vec<String>> = Vec::new();
    let mut ids = HashMap::new();
    for row in rows {
        let (table, name, native, nullable, key, base, length): (
            String,
            String,
            String,
            String,
            String,
            String,
            Option<u64>,
        ) = mysql_async::from_row_opt(row)
            .map_err(|e| format!("Unexpected column metadata: {e}"))?;
        let index = *ids.entry(table.clone()).or_insert_with(|| {
            tables.push(InferredTable {
                layout: Layout::default(),
                name: table,
                schema_name: None,
                json_table_prefix: None,
                columns: Vec::new(),
                rows: 0,
            });
            native_types.push(Vec::new());
            tables.len() - 1
        });
        native_types[index].push(native);
        let (data_type, length) = logical_type(&base, length);
        tables[index].columns.push(InferredColumn {
            name,
            data_type,
            length,
            nullable: nullable == "YES" && key != "PRI",
            primary_key: key == "PRI",
            json: JsonColumn::default(),
        });
    }
    if tables.is_empty() {
        return Err("No accessible user tables were found in this database.".into());
    }
    let rows: Vec<mysql_async::Row> = conn.exec(
        "SELECT TABLE_NAME,CONSTRAINT_NAME,COLUMN_NAME,REFERENCED_TABLE_NAME,REFERENCED_COLUMN_NAME,ORDINAL_POSITION,REFERENCED_TABLE_SCHEMA \
         FROM information_schema.KEY_COLUMN_USAGE WHERE TABLE_SCHEMA=? AND REFERENCED_TABLE_NAME IS NOT NULL \
         ORDER BY TABLE_NAME,CONSTRAINT_NAME,ORDINAL_POSITION", (database,)).await
        .map_err(|e| format!("Could not read foreign keys: {e}"))?;
    let mut keys = Vec::new();
    for row in rows {
        let item: (String, String, String, String, String, u64, String) =
            mysql_async::from_row_opt(row)
                .map_err(|e| format!("Unexpected foreign-key metadata: {e}"))?;
        keys.push(item);
    }
    let mut links = Vec::new();
    for (table, name, column, target, target_column, ordinal, target_schema) in &keys {
        if target_schema != database {
            return Err(format!(
                "Foreign key '{table}.{name}' references database '{target_schema}', which cannot yet be imported."
            ));
        }
        let child = *ids
            .get(table)
            .ok_or_else(|| format!("Foreign-key table '{table}' is missing."))?;
        let parent = *ids
            .get(target)
            .ok_or_else(|| format!("Referenced table '{target}' is missing."))?;
        let foreign_key = tables[child]
            .columns
            .iter()
            .position(|c| c.name == *column)
            .ok_or_else(|| format!("Foreign-key column '{table}.{column}' is missing."))?;
        let primary_key = tables[parent]
            .columns
            .iter()
            .position(|c| c.name == *target_column)
            .ok_or_else(|| format!("Referenced column '{target}.{target_column}' is missing."))?;
        let count = keys
            .iter()
            .filter(|(t, n, ..)| t == table && n == name)
            .count();
        let ordinal = usize::try_from(*ordinal)
            .map_err(|_| "Invalid foreign-key ordinal.")?
            .checked_sub(1)
            .ok_or("Invalid foreign-key ordinal.")?;
        links.push(InferredLink {
            child,
            parent,
            foreign_key,
            primary_key,
            foreign_key_group: Some(InferredForeignKeyPart {
                group: name.clone(),
                ordinal,
                count,
            }),
        });
    }
    let rows: Vec<String> = conn.exec("SELECT TABLE_NAME FROM information_schema.VIEWS WHERE TABLE_SCHEMA=? ORDER BY TABLE_NAME", (database,)).await
        .map_err(|e| format!("Could not read views: {e}"))?;
    let mut views = Vec::new();
    for name in rows {
        let statement = format!(
            "SHOW CREATE VIEW `{}`.`{}`",
            database.replace('`', "``"),
            name.replace('`', "``")
        );
        let row: mysql_async::Row = conn
            .query_first(statement)
            .await
            .map_err(|e| format!("Could not read definition of view '{name}': {e}"))?
            .ok_or_else(|| format!("Missing definition of view '{name}'."))?;
        let definition: String = row
            .get(1)
            .ok_or_else(|| format!("Missing CREATE VIEW for '{name}'."))?;
        views.push(DatabaseView {
            name,
            schema_name: None,
            definition: Some(definition),
            postgres_materialized: None,
            triggers: Vec::new(),
        });
    }
    let table_definitions = metadata::read(&mut conn, database, &tables).await?;
    let selected = vec![true; tables.len()];
    conn.disconnect()
        .await
        .map_err(|e| format!("Could not close connection: {e}"))?;
    Ok(ImportPreview {
        case_sensitive_names: false,
        warnings: Vec::new(),
        tables,
        native_types,
        links,
        selected,
        views,
        table_definitions,
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        procedures: Vec::new(),
        functions: Vec::new(),
        layout: Layout::default(),
    })
}

pub fn logical_type(base: &str, length: Option<u64>) -> (String, Option<u32>) {
    match base.to_ascii_lowercase().as_str() {
        "tinyint" | "smallint" | "mediumint" | "int" | "integer" | "bigint" => {
            ("INTEGER".into(), None)
        }
        "decimal" | "numeric" => ("DECIMAL".into(), None),
        "float" | "double" | "real" => ("REAL".into(), None),
        "date" => ("DATE".into(), None),
        "time" => ("TIME".into(), None),
        "datetime" | "timestamp" => ("DATETIME".into(), None),
        "binary" | "varbinary" | "tinyblob" | "blob" | "mediumblob" | "longblob" => {
            ("BINARY".into(), None)
        }
        "char" | "varchar" => (
            "TEXT".into(),
            length
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| *n > 0),
        ),
        _ => ("TEXT".into(), None),
    }
}
