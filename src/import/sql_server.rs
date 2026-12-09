use super::{
    csv::{InferredColumn, InferredTable},
    json::JsonColumn,
    layout::Layout,
    plan::InferredLink,
    sqlite::SqlitePreview,
};
use crate::vault::Profile;
use std::{collections::HashMap, time::Duration};
use tiberius::{AuthMethod, Client, Config, EncryptionLevel};
use tokio_util::compat::TokioAsyncWriteCompatExt;
#[path = "sql_server_script.rs"]
pub mod script;

pub fn import(profile: &Profile) -> Result<SqlitePreview, String> {
    if profile.host.trim().is_empty() || profile.database.trim().is_empty() {
        return Err("Enter the server host and database name.".into());
    }
    if !profile.windows_auth && (profile.username.trim().is_empty() || profile.password.is_empty())
    {
        return Err("Enter the SQL Server username and password.".into());
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime
        .block_on(async {
            tokio::time::timeout(Duration::from_secs(60), read_schema(profile, None)).await
        })
        .map_err(|_| "SQL Server connection or schema query timed out.".to_owned())?
        .map(|(_, preview)| preview)
}

pub fn import_other_database(profile: &Profile, database: &str) -> Result<(String, SqlitePreview), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(60), read_schema(profile, Some(database))).await
    }).map_err(|_| "SQL Server connection or schema query timed out.".to_owned())?
}

pub async fn connect(
    profile: &Profile,
) -> Result<Client<tokio_util::compat::Compat<tokio::net::TcpStream>>, String> {
    if profile.host.trim().is_empty() || profile.database.trim().is_empty() {
        return Err("Enter the server host and database name.".into());
    }
    if !profile.windows_auth && (profile.username.trim().is_empty() || profile.password.is_empty())
    {
        return Err("Enter the SQL Server username and password.".into());
    }
    let port: u16 = profile
        .port
        .parse()
        .map_err(|_| "Enter a valid TCP port.")?;
    if port == 0 {
        return Err("Enter a valid TCP port.".into());
    }
    let mut config = Config::new();
    config.host(profile.host.trim());
    config.port(port);
    config.database(profile.database.trim());
    config.application_name("ER Diagram Editor");
    configure_tls(&mut config, profile);
    if profile.windows_auth {
        #[cfg(windows)]
        config.authentication(AuthMethod::Integrated);
        #[cfg(not(windows))]
        return Err("Windows integrated authentication is only available on Windows.".into());
    } else {
        config.authentication(AuthMethod::sql_server(&profile.username, &profile.password));
    }
    let tcp = tokio::net::TcpStream::connect(config.get_addr())
        .await
        .map_err(|e| connection_error(profile, &e))?;
    tcp.set_nodelay(true).map_err(|e| e.to_string())?;
    Client::connect(config, tcp.compat_write())
        .await
        .map_err(|e| format!("SQL Server login failed: {e}"))
}

pub fn connection_error(profile: &Profile, error: &std::io::Error) -> String {
    let endpoint = format!("{}:{}", profile.host.trim(), profile.port.trim());
    if error.raw_os_error() == Some(11001) {
        format!("Could not resolve SQL Server host '{}' for database '{}': {error}. Check that the server name resolves on this computer and that its network/VPN is available. Changing credentials will not fix a hostname lookup failure.",
            profile.host.trim(), profile.database.trim())
    } else {
        format!("Could not connect to SQL Server {endpoint} / {}: {error}", profile.database.trim())
    }
}

pub async fn read_schema(profile: &Profile, database: Option<&str>) -> Result<(String, SqlitePreview), String> {
    let mut client = connect(profile).await?;
    let canonical = if let Some(database) = database {
        let row = client.query("SELECT DB_NAME(DB_ID(@P1))", &[&database])
            .await.map_err(|e| format!("Could not identify database: {e}"))?
            .into_row().await.map_err(|e| format!("Could not read database name: {e}"))?
            .ok_or("Database name lookup returned no row.")?;
        row.try_get::<&str, _>(0).map_err(|e| e.to_string())?
            .ok_or("Database does not exist or is not visible to this connection.")?.to_owned()
    } else {
        profile.database.clone()
    };
    let prefix = database.map_or_else(String::new, |_| database_catalog_prefix(&canonical));
    let columns_sql = format!(
        "SELECT t.object_id, s.name, t.name, c.column_id, c.name, ty.name, \
         CONVERT(int, c.max_length), CONVERT(int, c.precision), CONVERT(int, c.scale), \
         CONVERT(int, c.is_nullable), CONVERT(int, CASE WHEN pk.column_id IS NULL THEN 0 ELSE 1 END), \
         CONVERT(int, ty.is_user_defined), ts.name, bt.name \
         FROM {prefix}sys.tables t JOIN {prefix}sys.schemas s ON s.schema_id = t.schema_id \
         JOIN {prefix}sys.columns c ON c.object_id = t.object_id \
         JOIN {prefix}sys.types ty ON ty.user_type_id = c.user_type_id \
         LEFT JOIN {prefix}sys.types bt ON bt.user_type_id = c.system_type_id AND bt.is_user_defined = 0 \
         JOIN {prefix}sys.schemas ts ON ts.schema_id = ty.schema_id \
         LEFT JOIN (SELECT ic.object_id, ic.column_id FROM {prefix}sys.indexes i \
         JOIN {prefix}sys.index_columns ic ON ic.object_id = i.object_id AND ic.index_id = i.index_id \
         WHERE i.is_primary_key = 1) pk ON pk.object_id = c.object_id AND pk.column_id = c.column_id \
         WHERE t.is_ms_shipped = 0 ORDER BY s.name, t.name, c.column_id"
    );
    let rows = client.simple_query(&columns_sql).await.map_err(|e| format!("Could not query columns: {e}"))?
        .into_first_result().await.map_err(|e| format!("Could not read columns: {e}"))?;
    let mut tables = Vec::<InferredTable>::new();
    let mut table_ids = HashMap::new();
    let mut native_types: Vec<Vec<String>> = Vec::new();
    let mut column_ids = HashMap::new();
    for row in rows {
        let object = script::number(&row, 0)?;
        let schema = script::text(&row, 1)?;
        let name = script::text(&row, 2)?;
        let column_id = script::number(&row, 3)?;
        let column_name = script::text(&row, 4)?;
        let sql_type = script::text(&row, 5)?;
        let max_length = script::number(&row, 6)?;
        let precision = script::number(&row, 7)?;
        let scale = script::number(&row, 8)?;
        let nullable = script::number(&row, 9)?;
        let pk = script::number(&row, 10)?;
        let index = *table_ids.entry(object).or_insert_with(|| {
            let index = tables.len();
            native_types.push(Vec::new());
            tables.push(InferredTable {
                layout: Layout::default(),
                name: format!("{schema}.{name}"),
                json_table_prefix: None,
                columns: Vec::new(),
                rows: 0,
            });
            index
        });
        let base_type: Option<&str> = row.try_get(13).map_err(|error| error.to_string())?;
        let (data_type, length) = logical_type(base_type.unwrap_or(&sql_type), max_length, precision, scale);
        let user_defined = script::number(&row, 11)?;
        let type_schema = script::text(&row, 12)?;
        native_types[index].push(if user_defined != 0 {
            format!("{}.{}", crate::ddl::table_script::quote(&type_schema), crate::ddl::table_script::quote(&sql_type))
        } else { native_type(&sql_type, max_length, precision, scale) });
        column_ids.insert((object, column_id), tables[index].columns.len());
        tables[index].columns.push(InferredColumn {
            name: column_name.into(),
            data_type,
            length,
            nullable: nullable != 0 && pk == 0,
            primary_key: pk != 0,
            json: JsonColumn::default(),
        });
    }
    if tables.is_empty() {
        return Err("No accessible user tables were found in this database.".into());
    }
    let mut links = Vec::new();
    if database.is_none() {
        let rows = client.simple_query(
            "SELECT f.parent_object_id, f.parent_column_id, f.referenced_object_id, f.referenced_column_id, \
             f.constraint_object_id, f.constraint_column_id, \
             CONVERT(int, COUNT(*) OVER (PARTITION BY f.constraint_object_id)) \
             FROM sys.foreign_key_columns f ORDER BY f.constraint_object_id, f.constraint_column_id"
        ).await.map_err(|e| format!("Could not query foreign keys: {e}"))?
            .into_first_result().await.map_err(|e| format!("Could not read foreign keys: {e}"))?;
        for row in rows {
            let child_id = script::number(&row, 0)?;
            let from = script::number(&row, 1)?;
            let parent_id = script::number(&row, 2)?;
            let to = script::number(&row, 3)?;
            let constraint_id = script::number(&row, 4)?;
            let ordinal = script::number(&row, 5)?;
            let count = script::number(&row, 6)?;
            let child = *table_ids
                .get(&child_id)
                .ok_or("Foreign key references an inaccessible source table.")?;
            let parent = *table_ids
                .get(&parent_id)
                .ok_or("Foreign key references an inaccessible target table.")?;
            let foreign_key = *column_ids
                .get(&(child_id, from))
                .ok_or("Foreign-key source column is inaccessible.")?;
            let primary_key = *column_ids
                .get(&(parent_id, to))
                .ok_or("Foreign-key target column is inaccessible.")?;
            links.push(InferredLink {
                child,
                parent,
                foreign_key,
                primary_key,
                foreign_key_group: Some(foreign_key_part(constraint_id, ordinal, count)?),
            });
        }
    }
    let selected = vec![true; tables.len()];
    let views_sql = format!("SELECT s.name, v.name, m.definition FROM {prefix}sys.views v \
        JOIN {prefix}sys.schemas s ON s.schema_id = v.schema_id \
        LEFT JOIN {prefix}sys.sql_modules m ON m.object_id = v.object_id \
        WHERE v.is_ms_shipped = 0 ORDER BY s.name, v.name");
    let view_rows = client.simple_query(&views_sql).await.map_err(|error| format!("Could not query views: {error}"))?
        .into_first_result().await.map_err(|error| format!("Could not read views: {error}"))?;
    let mut views = Vec::new();
    for row in view_rows {
        let schema: &str = row.try_get(0).map_err(|error| error.to_string())?.ok_or("Missing view schema.")?;
        let name: &str = row.try_get(1).map_err(|error| error.to_string())?.ok_or("Missing view name.")?;
        views.push(crate::diagram::models::DatabaseView {
            name: format!("{schema}.{name}"),
            definition: row.try_get::<&str, _>(2).map_err(|error| error.to_string())?.map(str::to_owned),
        });
    }
    let mut table_definitions = if database.is_none() {
        script::read(&mut client, &table_ids).await?
    } else { Vec::new() };
    for (index, definition) in table_definitions.iter_mut().enumerate() {
        definition.original_columns = tables[index].columns.iter().enumerate().map(|(column, source)| {
            crate::diagram::Column {
                id: column as u64, name: source.name.clone(), data_type: native_types[index][column].clone(),
                length: None, primary_key: source.primary_key, nullable: source.nullable,
            }
        }).collect();
    }
    Ok((canonical, SqlitePreview {
        views,
        table_definitions,
        native_types,
        tables,
        selected,
        links,
        layout: Layout::default(),
    }))
}

pub fn foreign_key_part(constraint_id: i32, ordinal: i32, count: i32) -> Result<super::plan::InferredForeignKeyPart, String> {
    if ordinal <= 0 || count <= 0 || ordinal > count {
        return Err("Invalid foreign-key ordinal or column count.".into());
    }
    Ok(super::plan::InferredForeignKeyPart {
        group: constraint_id.to_string(),
        ordinal: usize::try_from(ordinal - 1).map_err(|_| "Invalid foreign-key ordinal.")?,
        count: usize::try_from(count).map_err(|_| "Invalid foreign-key column count.")?,
    })
}

pub fn database_catalog_prefix(name: &str) -> String {
    format!("[{}].", name.replace(']', "]]"))
}

pub fn native_type(name: &str, max_length: i32, precision: i32, scale: i32) -> String {
    match name.to_ascii_lowercase().as_str() {
        "varchar" | "char" | "varbinary" | "binary" | "nvarchar" | "nchar" => {
            let length = if max_length == -1 {
                "max".to_owned()
            } else {
                (if name.to_ascii_lowercase().starts_with('n') {
                    max_length / 2
                } else {
                    max_length
                })
                .to_string()
            };
            format!("{name}({length})")
        }
        "decimal" | "numeric" => format!("{name}({precision},{scale})"),
        "time" | "datetime2" | "datetimeoffset" => format!("{name}({scale})"),
        _ => name.to_owned(),
    }
}

pub fn configure_tls(config: &mut Config, profile: &Profile) {
    config.encryption(EncryptionLevel::Required);
    if profile.trust_server_certificate {
        config.trust_cert();
    } else if !profile.ca_file.trim().is_empty() {
        config.trust_cert_ca(profile.ca_file.trim());
    }
}

pub fn logical_type(name: &str, max_length: i32, precision: i32, scale: i32) -> (String, Option<u32>) {
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "varchar" | "char" | "nvarchar" | "nchar" => {
            let length = if max_length > 0 {
                Some(
                    (if lower.starts_with('n') {
                        max_length / 2
                    } else {
                        max_length
                    }) as u32,
                )
            } else {
                None
            };
            ("TEXT".into(), length)
        }

        "text" | "ntext" => ("TEXT".into(), None),
        "varbinary" | "binary" => (
            "BINARY".into(),
            if max_length > 0 {
                Some(max_length as u32)
            } else {
                None
            },
        ),
        "int" | "smallint" | "bigint" | "tinyint" => ("INTEGER".into(), None),
        "bit" => ("BOOLEAN".into(), None),
        "date" => ("DATE".into(), None),
        "time" => ("TIME".into(), None),
        "datetime" | "datetime2" | "smalldatetime" => ("DATETIME".into(), None),
        "uniqueidentifier" => ("UUID".into(), None),
        "float" | "real" => ("REAL".into(), None),
        "money" => ("DECIMAL(19,4)".into(), None),
        "smallmoney" => ("DECIMAL(10,4)".into(), None),
        "image" => ("BINARY".into(), None),
        "timestamp" | "rowversion" => ("BINARY".into(), Some(8)),
        "decimal" | "numeric" => (format!("DECIMAL({precision},{scale})"), None),
        _ => (name.into(), None),
    }

}
