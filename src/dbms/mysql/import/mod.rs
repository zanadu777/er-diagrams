//! Connections and schema import for the MySQL family.

mod grants;
pub mod metadata;
mod routines;
pub mod sequences;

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
use std::{
    collections::{BTreeSet, HashMap},
    time::Duration,
};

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
    let (character_set, collation): (String, String) = conn.exec_first(
        "SELECT DEFAULT_CHARACTER_SET_NAME, DEFAULT_COLLATION_NAME FROM information_schema.SCHEMATA WHERE SCHEMA_NAME=?",
        (database,),
    ).await.map_err(|error| format!("Could not read {expected:?} database character set and collation: {error}"))?
        .ok_or_else(|| format!("{expected:?} database character set and collation are not visible."))?;
    let database_properties = [
        ("character_set".into(), character_set),
        ("collation".into(), collation),
    ].into_iter().collect();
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
        let identity = (database.to_owned(), table.clone());
        let index = *ids.entry(identity).or_insert_with(|| {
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
    let external_targets: BTreeSet<_> = keys
        .iter()
        .filter_map(|(_, _, _, target, _, _, schema)| {
            (schema != database).then(|| (schema.clone(), target.clone()))
        })
        .collect();
    if !external_targets.is_empty() {
        let predicates =
            vec!["(TABLE_SCHEMA=? AND TABLE_NAME=?)"; external_targets.len()].join(" OR ");
        let sql = format!(
            "SELECT TABLE_SCHEMA,TABLE_NAME,COLUMN_NAME,COLUMN_TYPE,IS_NULLABLE,COLUMN_KEY,DATA_TYPE,CHARACTER_MAXIMUM_LENGTH \
             FROM information_schema.COLUMNS WHERE {predicates} ORDER BY TABLE_SCHEMA,TABLE_NAME,ORDINAL_POSITION"
        );
        let params: Vec<String> = external_targets
            .iter()
            .flat_map(|(schema, table)| [schema.clone(), table.clone()])
            .collect();
        let rows: Vec<mysql_async::Row> = conn
            .exec(sql, params)
            .await
            .map_err(|error| format!("Could not read referenced table columns: {error}"))?;
        for row in rows {
            let (schema, table, name, native, nullable, key, base, length): (
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                Option<u64>,
            ) = mysql_async::from_row_opt(row)
                .map_err(|error| format!("Unexpected referenced-column metadata: {error}"))?;
            let identity = (schema.clone(), table.clone());
            let index = *ids.entry(identity).or_insert_with(|| {
                tables.push(InferredTable {
                    layout: Layout::default(),
                    name: table,
                    schema_name: Some(schema),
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
        for (schema, table) in &external_targets {
            if !ids.contains_key(&(schema.clone(), table.clone())) {
                return Err(format!(
                    "Referenced table '{schema}.{table}' has no accessible column metadata."
                ));
            }
        }
    }
    let mut links = Vec::new();
    for (table, name, column, target, target_column, ordinal, target_schema) in &keys {
        let child = *ids
            .get(&(database.to_owned(), table.clone()))
            .ok_or_else(|| format!("Foreign-key table '{table}' is missing."))?;
        let parent = *ids
            .get(&(target_schema.clone(), target.clone()))
            .ok_or_else(|| format!("Referenced table '{target_schema}.{target}' is missing."))?;
        let foreign_key = tables[child]
            .columns
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(column))
            .ok_or_else(|| format!("Foreign-key column '{table}.{column}' is missing."))?;
        let primary_key = tables[parent]
            .columns
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(target_column))
            .ok_or_else(|| {
                format!("Referenced column '{target_schema}.{target}.{target_column}' is missing.")
            })?;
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
            sql_server: None,
            triggers: Vec::new(),
        });
    }
    let table_definitions = metadata::read(&mut conn, database, &tables, expected).await?;
    let (procedures, functions) = routines::read(&mut conn, database).await?;
    let sequences = if expected == Dbms::MariaDb {
        sequences::read(&mut conn, database).await?
    } else {
        Vec::new()
    };
    let relation_grants = grants::read(&mut conn, database).await?;
    let database_grants = grants::database(&mut conn, database).await?;
    let (object_grants, grant_warnings) = grants::routines(&mut conn, database).await?;
    if tables.is_empty()
        && views.is_empty()
        && procedures.is_empty()
        && functions.is_empty()
        && sequences.is_empty()
    {
        return Err(
            "No accessible user tables, views, routines or sequences were found in this database."
                .into(),
        );
    }
    let warnings = procedures
        .iter()
        .flat_map(|routine| {
            routine
                .unsupported
                .iter()
                .map(|message| format!("Procedure '{}': {message}", routine.name))
        })
        .chain(functions.iter().flat_map(|routine| {
            routine
                .unsupported
                .iter()
                .map(|message| format!("Function '{}': {message}", routine.name))
        }))
        .chain(grant_warnings)
        .collect();
    let selected = vec![true; tables.len()];
    conn.disconnect()
        .await
        .map_err(|e| format!("Could not close connection: {e}"))?;
    Ok(ImportPreview { database_properties: Some(database_properties),
        case_sensitive_names: false,
        warnings,
        tables,
        native_types,
        links,
        selected,
        views,
        table_definitions,
        sequences,
        synonyms: Vec::new(),
        catalog: crate::ddl::metadata::DatabaseCatalog {
            relation_grants,
            object_grants,
            database_grants,
            ..Default::default()
        },
        procedures,
        functions,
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
