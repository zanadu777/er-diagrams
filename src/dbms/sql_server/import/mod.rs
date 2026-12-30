use crate::import::{
    ImportPreview,
    csv::{InferredColumn, InferredTable},
    json::JsonColumn,
    layout::Layout,
    plan::InferredLink,
};
use crate::vault::Profile;
use std::{collections::HashMap, time::Duration};
use tiberius::{AuthMethod, Client, Config, EncryptionLevel};
use tokio_util::compat::TokioAsyncWriteCompatExt;
pub mod metadata;

pub fn list_databases(profile: &Profile) -> Result<Vec<String>, String> {
    let mut profile = profile.clone();
    if profile.database.trim().is_empty() {
        profile.database = "master".into();
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(60), async {
            let mut client = connect(&profile).await?;
            let rows = client.simple_query("SELECT name FROM sys.databases WHERE state = 0 AND HAS_DBACCESS(name) = 1 ORDER BY name")
                .await.map_err(|e| format!("Could not list SQL Server databases: {e}"))?
                .into_first_result().await.map_err(|e| format!("Could not read SQL Server databases: {e}"))?;
            rows.iter().map(|row| row.try_get::<&str, _>(0).map_err(|e| e.to_string())?
                .map(str::to_owned).ok_or_else(|| "SQL Server returned a null database name.".to_owned())).collect()
        }).await.map_err(|_| "SQL Server database discovery timed out.".to_owned())?
    })
}

pub fn import(profile: &Profile) -> Result<ImportPreview, String> {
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

pub fn import_other_database(
    profile: &Profile,
    database: &str,
) -> Result<(String, ImportPreview), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime
        .block_on(async {
            tokio::time::timeout(
                Duration::from_secs(60),
                read_schema(profile, Some(database)),
            )
            .await
        })
        .map_err(|_| "SQL Server connection or schema query timed out.".to_owned())?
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
    let host = if profile.host.trim() == "." {
        "localhost"
    } else {
        profile.host.trim()
    };
    let (addresses, cached) = crate::dbms::address_cache::resolve(host, port).await?;
    let sockets: Vec<_> = addresses
        .into_iter()
        .map(|ip| std::net::SocketAddr::new(ip, port))
        .collect();
    let tcp = tokio::net::TcpStream::connect(sockets.as_slice())
        .await
        .map_err(|error| crate::dbms::address_cache::failed(host, port, cached, error))?;
    let ip = tcp
        .peer_addr()
        .map_err(|error| format!("Could not identify SQL Server connection address: {error}"))?
        .ip();
    tcp.set_nodelay(true).map_err(|e| e.to_string())?;
    let client = Client::connect(config, tcp.compat_write())
        .await
        .map_err(|error| {
            crate::dbms::address_cache::failed(
                host,
                port,
                cached,
                format!("SQL Server login failed: {error}"),
            )
        })?;
    crate::dbms::address_cache::remember(host, port, ip)?;
    Ok(client)
}

#[cfg(feature = "test-support")]
pub fn connection_error(profile: &Profile, error: &std::io::Error) -> String {
    let endpoint = format!("{}:{}", profile.host.trim(), profile.port.trim());
    if error.raw_os_error() == Some(11001) {
        format!(
            "Could not resolve SQL Server host '{}' for database '{}': {error}. Check that the server name resolves on this computer and that its network/VPN is available. Changing credentials will not fix a hostname lookup failure.",
            profile.host.trim(),
            profile.database.trim()
        )
    } else {
        format!(
            "Could not connect to SQL Server {endpoint} / {}: {error}",
            profile.database.trim()
        )
    }
}

pub async fn read_schema(
    profile: &Profile,
    database: Option<&str>,
) -> Result<(String, ImportPreview), String> {
    let mut client = connect(profile).await?;
    let canonical = if let Some(database) = database {
        let row = client
            .query("SELECT DB_NAME(DB_ID(@P1))", &[&database])
            .await
            .map_err(|e| format!("Could not identify database: {e}"))?
            .into_row()
            .await
            .map_err(|e| format!("Could not read database name: {e}"))?
            .ok_or("Database name lookup returned no row.")?;
        row.try_get::<&str, _>(0)
            .map_err(|e| e.to_string())?
            .ok_or("Database does not exist or is not visible to this connection.")?
            .to_owned()
    } else {
        profile.database.clone()
    };
    let database_name = canonical.trim();
    let row = client.query(
        "SELECT CONVERT(nvarchar(128), DATABASEPROPERTYEX(@P1, 'Collation'))",
        &[&database_name],
    ).await.map_err(|error| format!("Could not query SQL Server database collation: {error}"))?
        .into_row().await.map_err(|error| format!("Could not read SQL Server database collation: {error}"))?
        .ok_or("SQL Server database collation query returned no row.")?;
    let collation = metadata::text(&row, 0)
        .map_err(|error| format!("Could not read SQL Server database collation: {error}"))?;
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
    let rows = client
        .simple_query(&columns_sql)
        .await
        .map_err(|e| format!("Could not query columns: {e}"))?
        .into_first_result()
        .await
        .map_err(|e| format!("Could not read columns: {e}"))?;
    let mut tables = Vec::<InferredTable>::new();
    let mut table_ids = HashMap::new();
    let mut native_types: Vec<Vec<String>> = Vec::new();
    let mut column_ids = HashMap::new();
    for row in rows {
        let object = metadata::number(&row, 0)?;
        let schema = metadata::text(&row, 1)?;
        let name = metadata::text(&row, 2)?;
        let column_id = metadata::number(&row, 3)?;
        let column_name = metadata::text(&row, 4)?;
        let sql_type = metadata::text(&row, 5)?;
        let max_length = metadata::number(&row, 6)?;
        let precision = metadata::number(&row, 7)?;
        let scale = metadata::number(&row, 8)?;
        let nullable = metadata::number(&row, 9)?;
        let pk = metadata::number(&row, 10)?;
        let index = *table_ids.entry(object).or_insert_with(|| {
            let index = tables.len();
            native_types.push(Vec::new());
            tables.push(table_from_catalog(schema, name));
            index
        });
        let base_type: Option<&str> = row.try_get(13).map_err(|error| error.to_string())?;
        let (data_type, length) =
            logical_type(base_type.unwrap_or(&sql_type), max_length, precision, scale);
        let user_defined = metadata::number(&row, 11)?;
        let type_schema = metadata::text(&row, 12)?;
        native_types[index].push(if user_defined != 0 {
            format!(
                "{}.{}",
                crate::dbms::sql_server::script::table::quote(&type_schema),
                crate::dbms::sql_server::script::table::quote(&sql_type)
            )
        } else {
            native_type(&sql_type, max_length, precision, scale)
        });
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
            let child_id = metadata::number(&row, 0)?;
            let from = metadata::number(&row, 1)?;
            let parent_id = metadata::number(&row, 2)?;
            let to = metadata::number(&row, 3)?;
            let constraint_id = metadata::number(&row, 4)?;
            let ordinal = metadata::number(&row, 5)?;
            let count = metadata::number(&row, 6)?;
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
    let views_sql = format!(
        "SELECT s.name, v.name, m.definition, CONVERT(int,m.uses_ansi_nulls), \
        CONVERT(int,m.uses_quoted_identifier) FROM {prefix}sys.views v \
        JOIN {prefix}sys.schemas s ON s.schema_id = v.schema_id \
        LEFT JOIN {prefix}sys.sql_modules m ON m.object_id = v.object_id \
        WHERE v.is_ms_shipped = 0 ORDER BY s.name, v.name"
    );
    let view_rows = client
        .simple_query(&views_sql)
        .await
        .map_err(|error| format!("Could not query views: {error}"))?
        .into_first_result()
        .await
        .map_err(|error| format!("Could not read views: {error}"))?;
    let mut views = Vec::new();
    for row in view_rows {
        let schema: &str = row
            .try_get(0)
            .map_err(|error| error.to_string())?
            .ok_or("Missing view schema.")?;
        let name: &str = row
            .try_get(1)
            .map_err(|error| error.to_string())?
            .ok_or("Missing view name.")?;
        let mut view = view_from_catalog(
            schema,
            name,
            row.try_get::<&str, _>(2)
                .map_err(|error| error.to_string())?
                .map(str::to_owned),
        );
        if view.definition.is_some() {
            view.sql_server = Some(crate::diagram::models::SqlServerView {
                original_identity: view.identity(),
                ansi_nulls: metadata::number(&row, 3)? != 0,
                quoted_identifier: metadata::number(&row, 4)? != 0,
            });
        }
        views.push(view);
    }
    let mut table_definitions = if database.is_none() {
        metadata::read(&mut client, &table_ids).await?
    } else {
        Vec::new()
    };
    for (index, definition) in table_definitions.iter_mut().enumerate() {
        record_table_snapshot(definition, &tables[index], &native_types[index])?;
    }
    Ok((
        canonical,
        ImportPreview { database_properties: Some([("collation".into(), collation)].into_iter().collect()),
            case_sensitive_names: false,
            warnings: Vec::new(),
            procedures: read_procedures(&mut client, &prefix).await?,
            functions: read_user_functions(&mut client, &prefix).await?,
            sequences: read_sequences(&mut client, &prefix).await?,
            synonyms: read_synonyms(&mut client, &prefix).await?,
            catalog: read_catalog(&mut client, &prefix).await?,
            views,
            table_definitions,
            native_types,
            tables,
            selected,
            links,
            layout: Layout::default(),
        },
    ))
}

pub fn table_from_catalog(schema: String, name: String) -> InferredTable {
    InferredTable {
        layout: Layout::default(),
        name,
        schema_name: Some(schema),
        json_table_prefix: None,
        columns: Vec::new(),
        rows: 0,
    }
}

pub fn view_from_catalog(
    schema: &str,
    name: &str,
    definition: Option<String>,
) -> crate::diagram::models::DatabaseView {
    crate::diagram::models::DatabaseView {
        name: name.into(),
        schema_name: Some(schema.into()),
        definition,
        postgres_materialized: None,
        sql_server: None,
        triggers: Vec::new(),
    }
}

pub fn record_table_snapshot(
    definition: &mut crate::ddl::metadata::TableDefinition,
    table: &InferredTable,
    native_types: &[String],
) -> Result<(), String> {
    if table.columns.len() != native_types.len() {
        return Err(format!(
            "Native column types do not match table '{}'.",
            table.name
        ));
    }
    definition.original_schema = table.schema_name.clone();
    definition.original_name = table.name.clone();
    definition.original_columns = table
        .columns
        .iter()
        .zip(native_types)
        .enumerate()
        .map(|(column, (source, native_type))| crate::diagram::Column {
            id: column as u64,
            name: source.name.clone(),
            data_type: native_type.clone(),
            length: None,
            primary_key: source.primary_key,
            nullable: source.nullable,
        })
        .collect();
    Ok(())
}

pub fn procedures_sql(prefix: &str) -> String {
    format!(
        "SELECT s.name,p.name,m.definition,CONVERT(int,COALESCE(m.uses_ansi_nulls,1)), \
        CONVERT(int,COALESCE(m.uses_quoted_identifier,1)),CONVERT(int,p.is_auto_executed), \
        CONVERT(int,p.is_execution_replicated),CONVERT(int,p.is_repl_serializable_only), \
        CONVERT(int,p.skips_repl_constraints), \
        CONVERT(int,CASE WHEN EXISTS(SELECT 1 FROM {prefix}sys.numbered_procedures n \
        WHERE n.object_id=p.object_id AND n.procedure_number>1) THEN 1 ELSE 0 END) \
        FROM {prefix}sys.procedures p JOIN {prefix}sys.schemas s ON s.schema_id=p.schema_id \
        LEFT JOIN {prefix}sys.sql_modules m ON m.object_id=p.object_id \
        WHERE p.is_ms_shipped=0 ORDER BY s.name,p.name"
    )
}

pub async fn read_procedures(
    client: &mut metadata::Connection,
    prefix: &str,
) -> Result<Vec<crate::ddl::metadata::ProcedureDefinition>, String> {
    let rows = client
        .simple_query(procedures_sql(prefix))
        .await
        .map_err(|error| format!("Could not query stored procedures: {error}"))?
        .into_first_result()
        .await
        .map_err(|error| format!("Could not read stored procedures: {error}"))?;
    rows.iter()
        .map(|row| {
            let mut unsupported = Vec::new();
            if metadata::number(row, 6)? != 0
                || metadata::number(row, 7)? != 0
                || metadata::number(row, 8)? != 0
            {
                unsupported
                    .push("replication-specific procedure settings are not supported yet".into());
            }
            if metadata::number(row, 9)? != 0 {
                unsupported.push("numbered procedure groups are not supported yet".into());
            }
            Ok(crate::ddl::metadata::ProcedureDefinition {
                schema: metadata::text(row, 0)?,
                name: metadata::text(row, 1)?,
                sql: metadata::optional(row, 2)?,
                ansi: metadata::number(row, 3)? != 0,
                quoted: metadata::number(row, 4)? != 0,
                startup: metadata::number(row, 5)? != 0,
                mysql: None,
                unsupported,
            })
        })
        .collect()
}

pub fn functions_sql(prefix: &str) -> String {
    format!(
        "SELECT s.name,o.name,o.type,m.definition,CONVERT(int,COALESCE(m.uses_ansi_nulls,1)), \
        CONVERT(int,COALESCE(m.uses_quoted_identifier,1)) \
        FROM {prefix}sys.objects o JOIN {prefix}sys.schemas s ON s.schema_id=o.schema_id \
        LEFT JOIN {prefix}sys.sql_modules m ON m.object_id=o.object_id \
        WHERE o.is_ms_shipped=0 AND o.type IN ('FN','IF','TF','FS','FT','AF') ORDER BY s.name,o.name"
    )
}

pub async fn read_user_functions(
    client: &mut metadata::Connection,
    prefix: &str,
) -> Result<Vec<crate::ddl::metadata::UserFunction>, String> {
    let rows = client
        .simple_query(functions_sql(prefix))
        .await
        .map_err(|error| format!("Could not query functions: {error}"))?
        .into_first_result()
        .await
        .map_err(|error| format!("Could not read functions: {error}"))?;
    rows.iter()
        .map(|row| {
            let kind = metadata::text(row, 2)?;
            let mut unsupported = Vec::new();
            if matches!(kind.trim(), "FS" | "FT" | "AF") {
                unsupported.push("CLR functions are not supported yet".into());
            }
            Ok(crate::ddl::metadata::UserFunction {
                schema: metadata::text(row, 0)?,
                name: metadata::text(row, 1)?,
                kind: kind.trim().into(),
                mysql: None,
                sql: metadata::optional(row, 3)?,
                ansi: metadata::number(row, 4)? != 0,
                quoted: metadata::number(row, 5)? != 0,
                unsupported,
            })
        })
        .collect()
}

pub async fn read_sequences(
    client: &mut metadata::Connection,
    prefix: &str,
) -> Result<Vec<crate::ddl::metadata::SequenceDefinition>, String> {
    let sql = format!(
        "SELECT s.name,q.name,CASE WHEN q.user_type_id<>q.system_type_id \
        THEN QUOTENAME(ts.name)+N'.'+QUOTENAME(ty.name) ELSE bt.name END,CONVERT(int,q.precision),CONVERT(int,q.scale), \
        CONVERT(nvarchar(80),q.start_value),CONVERT(nvarchar(80),q.increment), \
        CONVERT(nvarchar(80),q.minimum_value),CONVERT(nvarchar(80),q.maximum_value), \
        CONVERT(int,q.is_cycling),CONVERT(int,q.is_cached),CONVERT(nvarchar(80),q.cache_size) \
        FROM {prefix}sys.sequences q JOIN {prefix}sys.schemas s ON s.schema_id=q.schema_id \
        JOIN {prefix}sys.types bt ON bt.user_type_id=q.system_type_id AND bt.is_user_defined=0 \
        JOIN {prefix}sys.types ty ON ty.user_type_id=q.user_type_id \
        JOIN {prefix}sys.schemas ts ON ts.schema_id=ty.schema_id \
        ORDER BY s.name,q.name"
    );
    let rows = client
        .simple_query(sql)
        .await
        .map_err(|error| format!("Could not query sequences: {error}"))?
        .into_first_result()
        .await
        .map_err(|error| format!("Could not read sequences: {error}"))?;
    rows.iter()
        .map(|row| {
            let data_type = metadata::text(row, 2)?;
            let data_type = if matches!(data_type.as_str(), "decimal" | "numeric") {
                format!(
                    "{data_type}({},{})",
                    metadata::number(row, 3)?,
                    metadata::number(row, 4)?
                )
            } else {
                data_type
            };
            Ok(crate::ddl::metadata::SequenceDefinition {
                mariadb_definition: None,
                schema: metadata::text(row, 0)?,
                name: metadata::text(row, 1)?,
                data_type,
                start: metadata::text(row, 5)?,
                increment: metadata::text(row, 6)?,
                current_value: None,
                minimum: metadata::text(row, 7)?,
                maximum: metadata::text(row, 8)?,
                cycle: metadata::number(row, 9)? != 0,
                cache: if metadata::number(row, 10)? != 0 {
                    Some(metadata::text(row, 11)?)
                } else {
                    None
                },
                owned_by: None,
                unsupported: Vec::new(),
            })
        })
        .collect()
}

pub fn synonyms_sql(prefix: &str) -> String {
    format!(
        "SELECT s.name,y.name,y.base_object_name,PARSENAME(y.base_object_name,4), \
        PARSENAME(y.base_object_name,3),PARSENAME(y.base_object_name,2),PARSENAME(y.base_object_name,1) \
        FROM {prefix}sys.synonyms y JOIN {prefix}sys.schemas s ON s.schema_id=y.schema_id \
        WHERE y.is_ms_shipped=0 ORDER BY s.name,y.name"
    )
}

pub async fn read_synonyms(
    client: &mut metadata::Connection,
    prefix: &str,
) -> Result<Vec<crate::ddl::metadata::SynonymDefinition>, String> {
    let rows = client
        .simple_query(synonyms_sql(prefix))
        .await
        .map_err(|error| format!("Could not query synonyms: {error}"))?
        .into_first_result()
        .await
        .map_err(|error| format!("Could not read synonyms: {error}"))?;
    rows.iter()
        .map(|row| {
            Ok(crate::ddl::metadata::SynonymDefinition {
                schema: metadata::text(row, 0)?,
                name: metadata::text(row, 1)?,
                base_object_name: metadata::optional(row, 2)?.unwrap_or_default(),
                server: metadata::optional(row, 3)?,
                database: metadata::optional(row, 4)?,
                base_schema: metadata::optional(row, 5)?,
                object: metadata::optional(row, 6)?,
            })
        })
        .collect()
}

pub fn catalog_schemas_sql(prefix: &str) -> String {
    format!(
        "SELECT s.name,COALESCE(p.name,N'') FROM {prefix}sys.schemas s \
        LEFT JOIN {prefix}sys.database_principals p ON p.principal_id=s.principal_id \
        WHERE s.schema_id>4 AND s.schema_id<16384 ORDER BY s.name"
    )
}

pub fn catalog_data_types_sql(prefix: &str) -> String {
    format!(
        "SELECT s.name,t.name,bt.name,CONVERT(int,t.max_length),CONVERT(int,t.precision),CONVERT(int,t.scale), \
        CONVERT(int,t.is_nullable),CONVERT(int,CASE WHEN t.default_object_id<>0 OR t.rule_object_id<>0 THEN 1 ELSE 0 END) \
        FROM {prefix}sys.types t JOIN {prefix}sys.schemas s ON s.schema_id=t.schema_id \
        JOIN {prefix}sys.types bt ON bt.user_type_id=t.system_type_id \
        WHERE t.is_user_defined=1 AND t.is_table_type=0 AND t.is_assembly_type=0 ORDER BY s.name,t.name"
    )
}

pub fn catalog_table_types_sql(prefix: &str) -> [String; 4] {
    [
        format!(
            "SELECT tt.type_table_object_id,s.name,tt.name,CONVERT(int,tt.is_memory_optimized) \
            FROM {prefix}sys.table_types tt JOIN {prefix}sys.schemas s ON s.schema_id=tt.schema_id ORDER BY s.name,tt.name"
        ),
        format!(
            "SELECT c.object_id,c.name,ty.name,CONVERT(int,c.max_length),CONVERT(int,c.precision),CONVERT(int,c.scale), \
            CONVERT(int,c.is_nullable),c.collation_name,CONVERT(nvarchar(80),ic.seed_value),CONVERT(nvarchar(80),ic.increment_value), \
            dc.definition,cc.definition,CONVERT(int,COALESCE(cc.is_persisted,0)),CONVERT(int,c.is_rowguidcol), \
            CONVERT(int,ty.is_user_defined),ts.name,CONVERT(int,c.is_sparse),CONVERT(int,c.xml_collection_id) \
            FROM {prefix}sys.columns c JOIN {prefix}sys.table_types tt ON tt.type_table_object_id=c.object_id \
            JOIN {prefix}sys.types ty ON ty.user_type_id=c.user_type_id JOIN {prefix}sys.schemas ts ON ts.schema_id=ty.schema_id \
            LEFT JOIN {prefix}sys.identity_columns ic ON ic.object_id=c.object_id AND ic.column_id=c.column_id \
            LEFT JOIN {prefix}sys.default_constraints dc ON dc.object_id=c.default_object_id \
            LEFT JOIN {prefix}sys.computed_columns cc ON cc.object_id=c.object_id AND cc.column_id=c.column_id \
            ORDER BY c.object_id,c.column_id"
        ),
        format!(
            "SELECT i.object_id,CONVERT(int,i.index_id),COALESCE(i.name,N''),CONVERT(int,i.type),CONVERT(int,i.is_primary_key), \
            CONVERT(int,i.is_unique_constraint),CONVERT(int,i.is_unique),CONVERT(nvarchar(40),h.bucket_count),c.name, \
            CONVERT(int,ic.is_descending_key),CONVERT(int,ic.is_included_column),CONVERT(int,i.ignore_dup_key) \
            FROM {prefix}sys.indexes i JOIN {prefix}sys.table_types tt ON tt.type_table_object_id=i.object_id \
            LEFT JOIN {prefix}sys.hash_indexes h ON h.object_id=i.object_id AND h.index_id=i.index_id \
            JOIN {prefix}sys.index_columns ic ON ic.object_id=i.object_id AND ic.index_id=i.index_id \
            JOIN {prefix}sys.columns c ON c.object_id=ic.object_id AND c.column_id=ic.column_id \
            WHERE i.type>0 ORDER BY i.object_id,i.index_id,ic.is_included_column,ic.key_ordinal,ic.index_column_id"
        ),
        format!(
            "SELECT k.parent_object_id,k.definition FROM {prefix}sys.check_constraints k \
            JOIN {prefix}sys.table_types tt ON tt.type_table_object_id=k.parent_object_id ORDER BY k.parent_object_id,k.name"
        ),
    ]
}

pub fn catalog_xml_schema_collections_sql(prefix: &str) -> String {
    let sql = "SELECT s.name,c.name,CONVERT(nvarchar(max),XML_SCHEMA_NAMESPACE(s.name,c.name)) \
        FROM sys.xml_schema_collections c JOIN sys.schemas s ON s.schema_id=c.schema_id \
        WHERE c.xml_collection_id>65535 ORDER BY s.name,c.name";
    // XML_SCHEMA_NAMESPACE resolves in the current database, so run it inside the selected one.
    if prefix.is_empty() {
        sql.into()
    } else {
        format!(
            "EXEC {prefix}sys.sp_executesql {}",
            crate::dbms::sql_server::script::table::literal(sql)
        )
    }
}

pub fn catalog_database_triggers_sql(prefix: &str) -> String {
    format!(
        "SELECT t.name,m.definition,CONVERT(int,COALESCE(m.uses_ansi_nulls,1)), \
        CONVERT(int,COALESCE(m.uses_quoted_identifier,1)),CONVERT(int,t.is_disabled),t.type \
        FROM {prefix}sys.triggers t LEFT JOIN {prefix}sys.sql_modules m ON m.object_id=t.object_id \
        WHERE t.parent_class=0 AND t.is_ms_shipped=0 ORDER BY t.name"
    )
}

pub fn catalog_partitions_sql(prefix: &str) -> [String; 3] {
    [
        format!(
            "SELECT f.function_id,f.name,CONVERT(int,f.boundary_value_on_right),ty.name,CONVERT(int,pp.max_length), \
            CONVERT(int,pp.precision),CONVERT(int,pp.scale),CONVERT(int,ty.is_user_defined),ts.name \
            FROM {prefix}sys.partition_functions f \
            JOIN {prefix}sys.partition_parameters pp ON pp.function_id=f.function_id AND pp.parameter_id=1 \
            JOIN {prefix}sys.types ty ON ty.user_type_id=pp.user_type_id JOIN {prefix}sys.schemas ts ON ts.schema_id=ty.schema_id \
            ORDER BY f.name"
        ),
        format!(
            "SELECT v.function_id,CONVERT(nvarchar(128),SQL_VARIANT_PROPERTY(v.value,'BaseType')), \
            CASE CONVERT(nvarchar(128),SQL_VARIANT_PROPERTY(v.value,'BaseType')) \
            WHEN 'date' THEN CONVERT(nvarchar(4000),CONVERT(date,v.value),23) \
            WHEN 'datetime' THEN CONVERT(nvarchar(4000),CONVERT(datetime,v.value),126) \
            WHEN 'smalldatetime' THEN CONVERT(nvarchar(4000),CONVERT(smalldatetime,v.value),126) \
            WHEN 'datetime2' THEN CONVERT(nvarchar(4000),CONVERT(datetime2(7),v.value),126) \
            WHEN 'datetimeoffset' THEN CONVERT(nvarchar(4000),CONVERT(datetimeoffset(7),v.value),126) \
            WHEN 'time' THEN CONVERT(nvarchar(4000),CONVERT(time(7),v.value)) \
            WHEN 'float' THEN CONVERT(nvarchar(4000),CONVERT(float,v.value),3) \
            WHEN 'real' THEN CONVERT(nvarchar(4000),CONVERT(real,v.value),3) \
            WHEN 'money' THEN CONVERT(nvarchar(4000),CONVERT(money,v.value),2) \
            WHEN 'smallmoney' THEN CONVERT(nvarchar(4000),CONVERT(smallmoney,v.value),2) \
            WHEN 'binary' THEN CONVERT(nvarchar(4000),CONVERT(varbinary(8000),v.value),1) \
            WHEN 'varbinary' THEN CONVERT(nvarchar(4000),CONVERT(varbinary(8000),v.value),1) \
            ELSE CONVERT(nvarchar(4000),v.value) END \
            FROM {prefix}sys.partition_range_values v WHERE v.parameter_id=1 ORDER BY v.function_id,v.boundary_id"
        ),
        format!(
            "SELECT ps.name,f.name,fg.name FROM {prefix}sys.partition_schemes ps \
            JOIN {prefix}sys.partition_functions f ON f.function_id=ps.function_id \
            JOIN {prefix}sys.destination_data_spaces d ON d.partition_scheme_id=ps.data_space_id \
            JOIN {prefix}sys.data_spaces fg ON fg.data_space_id=d.data_space_id ORDER BY ps.name,d.destination_id"
        ),
    ]
}

async fn catalog_rows(
    client: &mut metadata::Connection,
    sql: &str,
    label: &str,
) -> Result<Vec<tiberius::Row>, String> {
    client
        .simple_query(sql)
        .await
        .map_err(|error| format!("Could not query {label}: {error}"))?
        .into_first_result()
        .await
        .map_err(|error| format!("Could not read {label}: {error}"))
}

pub async fn read_catalog(
    client: &mut metadata::Connection,
    prefix: &str,
) -> Result<crate::ddl::metadata::DatabaseCatalog, String> {
    use crate::ddl::metadata::*;
    let mut catalog = DatabaseCatalog::default();
    for row in catalog_rows(client, &catalog_schemas_sql(prefix), "schemas").await? {
        catalog.schemas.push(SchemaDefinition {
            name: metadata::text(&row, 0)?,
            owner: metadata::text(&row, 1)?,
        });
    }
    for row in catalog_rows(
        client,
        &catalog_data_types_sql(prefix),
        "user-defined data types",
    )
    .await?
    {
        let mut unsupported = Vec::new();
        if metadata::number(&row, 7)? != 0 {
            unsupported.push("bound rules or defaults are not supported yet".into());
        }
        catalog.data_types.push(DataTypeDefinition {
            schema: metadata::text(&row, 0)?,
            name: metadata::text(&row, 1)?,
            base_type: native_type(
                &metadata::text(&row, 2)?,
                metadata::number(&row, 3)?,
                metadata::number(&row, 4)?,
                metadata::number(&row, 5)?,
            ),
            nullable: metadata::number(&row, 6)? != 0,
            unsupported,
        });
    }
    let [types_sql, columns_sql, indexes_sql, checks_sql] = catalog_table_types_sql(prefix);
    let mut table_types = Vec::new();
    for row in catalog_rows(client, &types_sql, "user-defined table types").await? {
        table_types.push((
            metadata::number(&row, 0)?,
            TableTypeDefinition {
                schema: metadata::text(&row, 1)?,
                name: metadata::text(&row, 2)?,
                columns: Vec::new(),
                indexes: Vec::new(),
                checks: Vec::new(),
                memory_optimized: metadata::number(&row, 3)? != 0,
                unsupported: Vec::new(),
            },
        ));
    }
    let find = |types: &mut Vec<(i32, TableTypeDefinition)>, id: i32| {
        types.iter().position(|(object, _)| *object == id)
    };
    for row in catalog_rows(client, &columns_sql, "table type columns").await? {
        let Some(index) = find(&mut table_types, metadata::number(&row, 0)?) else {
            continue;
        };
        let table_type = &mut table_types[index].1;
        let name = metadata::text(&row, 1)?;
        let user_defined = metadata::number(&row, 14)? != 0;
        let type_name = metadata::text(&row, 2)?;
        if metadata::number(&row, 16)? != 0 {
            table_type
                .unsupported
                .push(format!("sparse column '{name}' is not supported yet"));
        }
        if metadata::number(&row, 17)? != 0 {
            table_type
                .unsupported
                .push(format!("typed XML column '{name}' is not supported yet"));
        }
        let seed = metadata::optional(&row, 8)?;
        let increment = metadata::optional(&row, 9)?;
        table_type.columns.push(TableTypeColumn {
            data_type: if user_defined {
                type_name
            } else {
                native_type(
                    &type_name,
                    metadata::number(&row, 3)?,
                    metadata::number(&row, 4)?,
                    metadata::number(&row, 5)?,
                )
            },
            type_schema: if user_defined {
                Some(metadata::text(&row, 15)?)
            } else {
                None
            },
            nullable: metadata::number(&row, 6)? != 0,
            collation: metadata::optional(&row, 7)?,
            identity: seed.zip(increment),
            default: metadata::optional(&row, 10)?,
            computed: metadata::optional(&row, 11)?,
            persisted: metadata::number(&row, 12)? != 0,
            rowguid: metadata::number(&row, 13)? != 0,
            name,
        });
    }
    let mut last: Option<(i32, i32)> = None;
    for row in catalog_rows(client, &indexes_sql, "table type indexes").await? {
        let object = metadata::number(&row, 0)?;
        let Some(position) = find(&mut table_types, object) else {
            continue;
        };
        let table_type = &mut table_types[position].1;
        let index_id = metadata::number(&row, 1)?;
        let kind = metadata::number(&row, 3)?;
        let primary = metadata::number(&row, 4)? != 0;
        let unique_constraint = metadata::number(&row, 5)? != 0;
        let column = metadata::text(&row, 8)?;
        if last != Some((object, index_id)) {
            last = Some((object, index_id));
            let name = metadata::text(&row, 2)?;
            if !matches!(kind, 1 | 2 | 7) {
                table_type
                    .unsupported
                    .push(format!("index '{name}' has an unsupported index type"));
            }
            if metadata::number(&row, 6)? != 0 && !primary && !unique_constraint {
                table_type
                    .unsupported
                    .push(format!("unique index '{name}' is not supported yet"));
            }
            if metadata::number(&row, 11)? != 0 {
                table_type
                    .unsupported
                    .push(format!("index '{name}' uses IGNORE_DUP_KEY"));
            }
            table_type.indexes.push(TableTypeIndex {
                name,
                primary,
                unique_constraint,
                clustered: kind == 1,
                hash_buckets: if kind == 7 {
                    Some(metadata::optional(&row, 7)?.unwrap_or_default())
                } else {
                    None
                },
                columns: Vec::new(),
            });
        }
        if metadata::number(&row, 10)? != 0 {
            table_type
                .unsupported
                .push(format!("included column '{column}' is not supported yet"));
            continue;
        }
        if let Some(index) = table_type.indexes.last_mut() {
            index.columns.push(TableTypeIndexColumn {
                name: column,
                descending: metadata::number(&row, 9)? != 0,
            });
        }
    }
    for row in catalog_rows(client, &checks_sql, "table type check constraints").await? {
        let Some(index) = find(&mut table_types, metadata::number(&row, 0)?) else {
            continue;
        };
        table_types[index].1.checks.push(metadata::text(&row, 1)?);
    }
    catalog.table_types = table_types
        .into_iter()
        .map(|(_, table_type)| table_type)
        .collect();
    for row in catalog_rows(
        client,
        &catalog_xml_schema_collections_sql(prefix),
        "XML schema collections",
    )
    .await?
    {
        catalog.xml_schema_collections.push(XmlSchemaCollection {
            schema: metadata::text(&row, 0)?,
            name: metadata::text(&row, 1)?,
            content: metadata::optional(&row, 2)?,
        });
    }
    for row in catalog_rows(
        client,
        &catalog_database_triggers_sql(prefix),
        "database triggers",
    )
    .await?
    {
        let mut unsupported = Vec::new();
        if metadata::text(&row, 5)?.trim() == "TA" {
            unsupported.push("CLR triggers are not supported yet".into());
        }
        catalog.database_triggers.push(DatabaseTrigger {
            name: metadata::text(&row, 0)?,
            sql: metadata::optional(&row, 1)?,
            ansi: metadata::number(&row, 2)? != 0,
            quoted: metadata::number(&row, 3)? != 0,
            disabled: metadata::number(&row, 4)? != 0,
            unsupported,
        });
    }
    let [functions_sql, values_sql, schemes_sql] = catalog_partitions_sql(prefix);
    let mut functions = Vec::new();
    for row in catalog_rows(client, &functions_sql, "partition functions").await? {
        let user_defined = metadata::number(&row, 7)? != 0;
        let type_name = metadata::text(&row, 3)?;
        functions.push((
            metadata::number(&row, 0)?,
            PartitionFunction {
                name: metadata::text(&row, 1)?,
                range_right: metadata::number(&row, 2)? != 0,
                parameter_type: if user_defined {
                    type_name
                } else {
                    native_type(
                        &type_name,
                        metadata::number(&row, 4)?,
                        metadata::number(&row, 5)?,
                        metadata::number(&row, 6)?,
                    )
                },
                parameter_type_schema: if user_defined {
                    Some(metadata::text(&row, 8)?)
                } else {
                    None
                },
                values: Vec::new(),
            },
        ));
    }
    for row in catalog_rows(client, &values_sql, "partition boundary values").await? {
        let id = metadata::number(&row, 0)?;
        let Some((_, function)) = functions.iter_mut().find(|(function, _)| *function == id) else {
            continue;
        };
        function.values.push(
            match (metadata::optional(&row, 1)?, metadata::optional(&row, 2)?) {
                (Some(base_type), Some(value)) => Some(PartitionValue { base_type, value }),
                _ => None,
            },
        );
    }
    catalog.partition_functions = functions
        .into_iter()
        .map(|(_, function)| function)
        .collect();
    for row in catalog_rows(client, &schemes_sql, "partition schemes").await? {
        let name = metadata::text(&row, 0)?;
        let filegroup = metadata::text(&row, 2)?;
        match catalog
            .partition_schemes
            .last_mut()
            .filter(|scheme| scheme.name == name)
        {
            Some(scheme) => scheme.filegroups.push(filegroup),
            None => catalog.partition_schemes.push(PartitionScheme {
                name,
                function: metadata::text(&row, 1)?,
                filegroups: vec![filegroup],
            }),
        }
    }
    Ok(catalog)
}

pub fn foreign_key_part(
    constraint_id: i32,
    ordinal: i32,
    count: i32,
) -> Result<crate::import::plan::InferredForeignKeyPart, String> {
    if ordinal <= 0 || count <= 0 || ordinal > count {
        return Err("Invalid foreign-key ordinal or column count.".into());
    }
    Ok(crate::import::plan::InferredForeignKeyPart {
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

pub fn logical_type(
    name: &str,
    max_length: i32,
    precision: i32,
    scale: i32,
) -> (String, Option<u32>) {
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
        "timestamp" | "rowversion" => ("ROWVERSION".into(), None),
        "decimal" | "numeric" => (format!("DECIMAL({precision},{scale})"), None),
        _ => (name.into(), None),
    }
}
