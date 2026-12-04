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

pub(crate) fn import(profile: &Profile) -> Result<SqlitePreview, String> {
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
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime
        .block_on(async {
            tokio::time::timeout(Duration::from_secs(60), read_schema(profile, port)).await
        })
        .map_err(|_| "SQL Server connection or schema query timed out.".to_owned())?
}

pub(crate) async fn connect(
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
        .map_err(|e| format!("Could not connect: {e}"))?;
    tcp.set_nodelay(true).map_err(|e| e.to_string())?;
    Client::connect(config, tcp.compat_write())
        .await
        .map_err(|e| format!("SQL Server login failed: {e}"))
}

async fn read_schema(profile: &Profile, _port: u16) -> Result<SqlitePreview, String> {
    let mut client = connect(profile).await?;
    let rows = client.simple_query(
        "SELECT t.object_id, s.name, t.name, c.column_id, c.name, ty.name, \
         CONVERT(int, c.max_length), CONVERT(int, c.precision), CONVERT(int, c.scale), \
         CONVERT(int, c.is_nullable), CONVERT(int, CASE WHEN pk.column_id IS NULL THEN 0 ELSE 1 END) \
         FROM sys.tables t JOIN sys.schemas s ON s.schema_id = t.schema_id \
         JOIN sys.columns c ON c.object_id = t.object_id \
         JOIN sys.types ty ON ty.user_type_id = c.user_type_id \
         LEFT JOIN (SELECT ic.object_id, ic.column_id FROM sys.indexes i \
         JOIN sys.index_columns ic ON ic.object_id = i.object_id AND ic.index_id = i.index_id \
         WHERE i.is_primary_key = 1) pk ON pk.object_id = c.object_id AND pk.column_id = c.column_id \
         WHERE t.is_ms_shipped = 0 ORDER BY s.name, t.name, c.column_id"
    ).await.map_err(|e| format!("Could not query columns: {e}"))?
        .into_first_result().await.map_err(|e| format!("Could not read columns: {e}"))?;
    let mut tables = Vec::<InferredTable>::new();
    let mut table_ids = HashMap::new();
    let mut native_types: Vec<Vec<String>> = Vec::new();
    let mut column_ids = HashMap::new();
    for row in rows {
        let object: i32 = row.get(0).ok_or("Missing table ID.")?;
        let schema: &str = row.get(1).ok_or("Missing schema name.")?;
        let name: &str = row.get(2).ok_or("Missing table name.")?;
        let column_id: i32 = row.get(3).ok_or("Missing column ID.")?;
        let column_name: &str = row.get(4).ok_or("Missing column name.")?;
        let sql_type: &str = row.get(5).ok_or("Missing column type.")?;
        let max_length: i32 = row.get(6).ok_or("Missing column length.")?;
        let precision: i32 = row.get(7).ok_or("Missing precision.")?;
        let scale: i32 = row.get(8).ok_or("Missing scale.")?;
        let nullable: i32 = row.get(9).ok_or("Missing nullability.")?;
        let pk: i32 = row.get(10).ok_or("Missing key status.")?;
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
        let (data_type, length) = logical_type(sql_type, max_length, precision, scale);
        native_types[index].push(native_type(sql_type, max_length, precision, scale));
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
    let rows = client.simple_query(
        "SELECT f.parent_object_id, f.parent_column_id, f.referenced_object_id, f.referenced_column_id \
         FROM sys.foreign_key_columns f ORDER BY f.constraint_object_id, f.constraint_column_id"
    ).await.map_err(|e| format!("Could not query foreign keys: {e}"))?
        .into_first_result().await.map_err(|e| format!("Could not read foreign keys: {e}"))?;
    let mut links = Vec::new();
    for row in rows {
        let child_id: i32 = row.get(0).ok_or("Missing foreign-key table ID.")?;
        let from: i32 = row.get(1).ok_or("Missing foreign-key column ID.")?;
        let parent_id: i32 = row.get(2).ok_or("Missing referenced table ID.")?;
        let to: i32 = row.get(3).ok_or("Missing referenced column ID.")?;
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
        });
    }
    let selected = vec![true; tables.len()];
    Ok(SqlitePreview {
        native_types,
        tables,
        selected,
        links,
        layout: Layout::default(),
    })
}

fn native_type(name: &str, max_length: i32, precision: i32, scale: i32) -> String {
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

fn configure_tls(config: &mut Config, profile: &Profile) {
    config.encryption(EncryptionLevel::Required);
    if profile.trust_server_certificate {
        config.trust_cert();
    } else if !profile.ca_file.trim().is_empty() {
        config.trust_cert_ca(profile.ca_file.trim());
    }
}

fn logical_type(name: &str, max_length: i32, precision: i32, scale: i32) -> (String, Option<u32>) {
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
        "decimal" | "numeric" => (format!("{name}({precision},{scale})"), None),
        _ => (name.into(), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_types_preserve_database_lengths_precision_and_scale() {
        assert_eq!(native_type("nvarchar", 80, 0, 0), "nvarchar(40)");
        assert_eq!(native_type("varchar", -1, 0, 0), "varchar(max)");
        assert_eq!(native_type("varbinary", 64, 0, 0), "varbinary(64)");
        assert_eq!(native_type("decimal", 0, 18, 4), "decimal(18,4)");
        assert_eq!(native_type("datetime2", 0, 0, 7), "datetime2(7)");
        assert_eq!(native_type("int", 4, 10, 0), "int");
    }

    #[test]
    fn tls_validation_is_default_and_bypass_is_explicit() {
        let mut profile = Profile::default();
        let mut config = Config::new();
        configure_tls(&mut config, &profile);
        assert!(format!("{config:?}").contains("trust: Default"));
        assert!(format!("{config:?}").contains("encryption: Required"));

        profile.ca_file = "private-ca.pem".into();
        let mut config = Config::new();
        configure_tls(&mut config, &profile);
        assert!(format!("{config:?}").contains("CaCertificateLocation"));

        profile.trust_server_certificate = true;
        let mut config = Config::new();
        configure_tls(&mut config, &profile);
        assert!(format!("{config:?}").contains("trust: TrustAll"));
        assert!(format!("{config:?}").contains("encryption: Required"));

        profile.trust_server_certificate = false;
        let mut config = Config::new();
        configure_tls(&mut config, &profile);
        assert!(format!("{config:?}").contains("CaCertificateLocation"));
    }

    #[test]
    fn maps_declared_character_and_binary_lengths() {
        assert_eq!(
            logical_type("nvarchar", 100, 0, 0),
            ("TEXT".into(), Some(50))
        );
        assert_eq!(logical_type("varchar", -1, 0, 0), ("TEXT".into(), None));
        assert_eq!(
            logical_type("varbinary", 64, 0, 0),
            ("BINARY".into(), Some(64))
        );
        assert_eq!(
            logical_type("decimal", 9, 18, 2),
            ("decimal(18,2)".into(), None)
        );
        assert_eq!(
            logical_type("custom_type", 20, 0, 0),
            ("custom_type".into(), None)
        );
    }

    #[test]
    fn rejects_incomplete_connection_without_network_access() {
        let mut profile = Profile::default();
        assert!(import(&profile).is_err());
        profile.host = "localhost".into();
        profile.database = "test".into();
        profile.port = "invalid".into();
        assert!(import(&profile).is_err());
        profile.port = "1433".into();
        profile.windows_auth = false;
        assert!(import(&profile).is_err());
    }

    #[test]
    fn reports_a_connection_that_drops_during_login() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (socket, _) = listener.accept().unwrap();
            drop(socket);
        });
        let mut profile = Profile::default();
        profile.host = "127.0.0.1".into();
        profile.port = port.to_string();
        profile.database = "test".into();
        profile.windows_auth = false;
        profile.username = "user".into();
        profile.password = "password".into();
        let error = import(&profile).err().unwrap();
        assert!(error.contains("SQL Server login failed"), "{error}");
        assert!(!error.contains("password"));
        server.join().unwrap();
    }
}
