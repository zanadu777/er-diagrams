use crate::dbms::postgres::POSTGRES;

pub mod metadata;
use crate::import::{
    ImportPreview,
    csv::{InferredColumn, InferredTable},
    json::JsonColumn,
    layout::Layout,
    plan::{InferredForeignKeyPart, InferredLink},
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
        .block_on(async {
            tokio::time::timeout(Duration::from_secs(60), read_schema(profile)).await
        })
        .map_err(|_| "PostgreSQL connection or schema query timed out.".to_owned())?
}

pub fn list_databases(profile: &Profile) -> Result<Vec<String>, String> {
    let mut profile = profile.clone();
    if profile.database.trim().is_empty() {
        profile.database = "postgres".into();
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(60), async {
            let client = connect(&profile).await?;
            let rows = client.query("SELECT datname FROM pg_database WHERE datallowconn AND has_database_privilege(datname, 'CONNECT') ORDER BY datname", &[])
                .await.map_err(|e| format!("Could not list PostgreSQL databases: {}", describe(&e)))?;
            rows.iter().map(|row| row.try_get(0).map_err(|e| format!("Invalid database name: {e}"))).collect()
        }).await.map_err(|_| "PostgreSQL database discovery timed out.".to_owned())?
    })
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
    let port: u16 = profile
        .port
        .trim()
        .parse()
        .map_err(|_| "Enter a valid TCP port.")?;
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
        builder
            .danger_accept_invalid_certs(true)
            .danger_accept_invalid_hostnames(true);
    } else if !profile.ca_file.trim().is_empty() {
        let path = profile.ca_file.trim();
        let bytes = std::fs::read(path)
            .map_err(|error| format!("Could not read CA file {path}: {error}"))?;
        let certificate = native_tls::Certificate::from_pem(&bytes)
            .or_else(|_| native_tls::Certificate::from_der(&bytes))
            .map_err(|error| format!("Invalid CA file {path}: {error}"))?;
        builder.add_root_certificate(certificate);
    }
    let connector = builder
        .build()
        .map_err(|error| format!("Could not initialize TLS: {error}"))?;
    Ok(postgres_native_tls::MakeTlsConnector::new(connector))
}

pub async fn connect(profile: &Profile) -> Result<tokio_postgres::Client, String> {
    let base = config(profile)?;
    let host = profile.host.trim();
    let port = profile
        .port
        .trim()
        .parse::<u16>()
        .map_err(|_| "Enter a valid TCP port.")?;
    let (addresses, cached) = crate::dbms::address_cache::resolve(host, port).await?;
    let mut last_error = None;
    for ip in addresses {
        let mut config = base.clone();
        config.hostaddr(ip);
        match config.connect(tls(profile)?).await {
            Ok((client, connection)) => {
                crate::dbms::address_cache::remember(host, port, ip)?;
                tokio::spawn(async move {
                    let _ = connection.await;
                });
                return Ok(client);
            }
            Err(error) => {
                let retry = error.as_db_error().is_none() && {
                    let mut source = std::error::Error::source(&error);
                    let mut io = false;
                    while let Some(inner) = source {
                        if inner.downcast_ref::<std::io::Error>().is_some() {
                            io = true;
                            break;
                        }
                        source = inner.source();
                    }
                    io
                };
                let message = describe(&error);
                if !retry {
                    return Err(crate::dbms::address_cache::failed(
                        host, port, cached, message,
                    ));
                }
                last_error = Some(message);
            }
        }
    }
    Err(crate::dbms::address_cache::failed(
        host,
        port,
        cached,
        last_error.unwrap_or_else(|| "No usable IP addresses.".into()),
    ))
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

pub(super) async fn query(
    client: &tokio_postgres::Client,
    what: &str,
    sql: &str,
) -> Result<Vec<tokio_postgres::Row>, String> {
    client
        .query(sql, &[])
        .await
        .map_err(|error| format!("Could not query {what}: {}", describe(&error)))
}

pub(super) fn get<'a, T: tokio_postgres::types::FromSql<'a>>(
    row: &'a tokio_postgres::Row,
    index: usize,
) -> Result<T, String> {
    row.try_get(index)
        .map_err(|error| format!("Unexpected PostgreSQL catalog value: {error}"))
}

pub fn columns_sql() -> String {
    format!(
        "SELECT c.oid::int8, n.nspname, c.relname, a.attnum::int4, a.attname, \
        format_type(a.atttypid, a.atttypmod), a.attnotnull, \
        EXISTS (SELECT 1 FROM pg_constraint k WHERE k.conrelid = c.oid AND k.contype = 'p' AND a.attnum = ANY (k.conkey)), \
        b.typname, CASE WHEN t.typtype = 'd' THEN t.typtypmod ELSE a.atttypmod END, \
        (t.typcategory = 'A' OR b.typcategory = 'A'), (b.typtype = 'e') \
        FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
        JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped \
        JOIN pg_type t ON t.oid = a.atttypid \
        JOIN pg_type b ON b.oid = CASE WHEN t.typtype = 'd' THEN t.typbasetype ELSE t.oid END \
        WHERE c.relkind IN ('r', 'p') AND NOT c.relispartition AND {USER_SCHEMAS} \
        ORDER BY n.nspname, c.relname, a.attnum"
    )
}

pub fn foreign_keys_sql() -> String {
    "SELECT k.oid::int8, k.conrelid::int8, k.confrelid::int8, x.src::int4, x.dst::int4, \
        x.ord::int4, cardinality(k.conkey)::int4 \
        FROM pg_constraint k CROSS JOIN LATERAL unnest(k.conkey, k.confkey) WITH ORDINALITY AS x(src, dst, ord) \
        WHERE k.contype = 'f' ORDER BY k.oid, x.ord".into()
}

pub fn views_sql() -> String {
    format!(
        "SELECT n.nspname, c.relname, c.relkind::text, pg_get_viewdef(c.oid, true), c.relispopulated, c.oid::int8, \
        am.amname::text, ts.spcname::text, c.reltablespace::int8, \
        COALESCE(c.reloptions, ARRAY[]::text[]), COALESCE(tc.reloptions, ARRAY[]::text[]), \
        obj_description(c.oid, 'pg_class'), owner_role.rolname::text, c.relacl::text \
        FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
        LEFT JOIN pg_roles owner_role ON owner_role.oid = c.relowner \
        LEFT JOIN pg_am am ON am.oid = c.relam \
        LEFT JOIN pg_tablespace ts ON ts.oid = c.reltablespace \
        LEFT JOIN pg_class tc ON tc.oid = c.reltoastrelid \
        WHERE c.relkind IN ('v', 'm') AND {USER_SCHEMAS} ORDER BY n.nspname, c.relname"
    )
}

pub fn materialized_view_indexes_sql() -> String {
    format!(
        "SELECT i.indrelid::int8, ic.relname::text, pg_get_indexdef(i.indexrelid), \
        i.indisvalid, i.indisready, i.indislive, ts.spcname::text, obj_description(ic.oid, 'pg_class') \
        FROM pg_index i JOIN pg_class c ON c.oid = i.indrelid \
        JOIN pg_namespace n ON n.oid = c.relnamespace \
        JOIN pg_class ic ON ic.oid = i.indexrelid \
        LEFT JOIN pg_tablespace ts ON ts.oid = ic.reltablespace \
        WHERE c.relkind = 'm' AND {USER_SCHEMAS} ORDER BY i.indrelid, ic.relname"
    )
}

pub fn materialized_view_grants_sql() -> String {
    format!(
        "SELECT c.oid::int8, item.column_name, grantor.rolname::text, \
        acl.grantee::int8, grantee.rolname::text, acl.privilege_type::text, acl.is_grantable \
        FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
        CROSS JOIN LATERAL ( \
            SELECT NULL::text AS column_name, c.relacl AS entries \
            UNION ALL \
            SELECT a.attname::text, a.attacl FROM pg_attribute a \
            WHERE a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped \
        ) item \
        CROSS JOIN LATERAL pg_catalog.aclexplode(item.entries) acl \
        LEFT JOIN pg_roles grantor ON grantor.oid = acl.grantor \
        LEFT JOIN pg_roles grantee ON grantee.oid = acl.grantee \
        WHERE c.relkind = 'm' AND {USER_SCHEMAS} \
        ORDER BY c.oid, item.column_name NULLS FIRST, acl.grantor, acl.grantee, acl.privilege_type"
    )
}

pub fn attach_materialized_view_grant(
    views: &mut [crate::diagram::models::DatabaseView],
    view_ids: &HashMap<i64, usize>,
    oid: i64,
    grant: crate::diagram::models::PostgresMaterializedGrant,
) -> Result<(), String> {
    let view = view_ids
        .get(&oid)
        .and_then(|position| views.get_mut(*position))
        .ok_or(
            "A PostgreSQL materialized-view grant has no matching view in the catalog snapshot.",
        )?;
    let materialized = view
        .postgres_materialized
        .as_mut()
        .ok_or("A PostgreSQL materialized-view grant matched a non-materialized view.")?;
    let acl_present = match &grant.column {
        None => materialized.acl.is_some(),
        Some(name) => materialized
            .columns
            .iter()
            .find(|column| column.name == *name)
            .is_some_and(|column| column.acl.is_some()),
    };
    if !acl_present {
        return Err("A PostgreSQL materialized-view grant has no matching explicit ACL in the catalog snapshot.".into());
    }
    if grant.grantor.is_empty()
        || grant.grantee.as_deref() == Some("")
        || grant.privilege.is_empty()
        || (grant.grantee.is_none() && grant.grantable)
    {
        return Err("A PostgreSQL materialized-view grant has invalid catalog metadata.".into());
    }
    if materialized.grants.contains(&grant) {
        return Err("Duplicate PostgreSQL materialized-view grant in the catalog snapshot.".into());
    }
    materialized.grants.push(grant);
    Ok(())
}

pub fn materialized_view_columns_sql(has_compression: bool) -> String {
    let compression = if has_compression {
        "NULLIF(a.attcompression::text, '')"
    } else {
        "NULL::text"
    };
    format!(
        "SELECT a.attrelid::int8, a.attname::text, COALESCE(a.attstattarget::int4, -1), \
        CASE WHEN a.attstorage <> t.typstorage THEN a.attstorage::text ELSE NULL END, \
        {compression}, COALESCE(a.attoptions, ARRAY[]::text[]), col_description(a.attrelid, a.attnum), a.attacl::text \
        FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid \
        JOIN pg_namespace n ON n.oid = c.relnamespace JOIN pg_type t ON t.oid = a.atttypid \
        WHERE c.relkind = 'm' AND a.attnum > 0 AND NOT a.attisdropped AND {USER_SCHEMAS} \
        ORDER BY a.attrelid, a.attnum"
    )
}

pub fn attach_materialized_view_column(
    views: &mut [crate::diagram::models::DatabaseView],
    view_ids: &HashMap<i64, usize>,
    oid: i64,
    mut column: crate::diagram::models::PostgresMaterializedColumn,
) -> Result<(), String> {
    let view = view_ids
        .get(&oid)
        .and_then(|position| views.get_mut(*position))
        .ok_or(
            "A PostgreSQL materialized-view column has no matching view in the catalog snapshot.",
        )?;
    let materialized = view
        .postgres_materialized
        .as_mut()
        .ok_or("A PostgreSQL materialized-view column matched a non-materialized view.")?;
    // PostgreSQL uses this internal version marker, not a user-settable option.
    column
        .options
        .retain(|option| !option.starts_with("pg_attver="));
    if column.statistics_target.is_some()
        || column.storage.is_some()
        || column.compression.is_some()
        || !column.options.is_empty()
        || column.comment.is_some()
        || column.acl.is_some()
    {
        materialized.columns.push(column);
    }
    Ok(())
}

pub fn attach_materialized_view_index(
    views: &mut [crate::diagram::models::DatabaseView],
    view_ids: &HashMap<i64, usize>,
    oid: i64,
    index: crate::diagram::models::PostgresMaterializedIndex,
) -> Result<(), String> {
    let position = view_ids
        .get(&oid)
        .and_then(|position| views.get_mut(*position))
        .ok_or(
            "A PostgreSQL materialized-view index has no matching view in the catalog snapshot.",
        )?;
    let materialized = position
        .postgres_materialized
        .as_mut()
        .ok_or("A PostgreSQL materialized-view index matched a non-materialized view.")?;
    materialized.indexes.push(index);
    Ok(())
}

pub fn table_from_catalog(schema: &str, name: &str) -> InferredTable {
    InferredTable {
        layout: Layout::default(),
        name: name.to_owned(),
        schema_name: Some(schema.to_owned()),
        json_table_prefix: None,
        columns: Vec::new(),
        rows: 0,
    }
}

pub fn view_from_catalog(
    schema: &str,
    name: &str,
    materialized: bool,
    populated: bool,
    definition: Option<String>,
) -> crate::diagram::models::DatabaseView {
    let quote = |name: &str| {
        crate::ddl::identifier_quoting::IdentifierQuoting::WhenNeeded.quote(name, POSTGRES)
    };
    let definition = definition.map(|body| {
        format!(
            "CREATE {}VIEW {}.{} AS\n{}{}",
            if materialized { "MATERIALIZED " } else { "" },
            quote(schema),
            quote(name),
            body.trim_end().trim_end_matches(';'),
            if materialized && !populated {
                "\nWITH NO DATA"
            } else {
                ""
            }
        )
    });
    let postgres_materialized =
        materialized.then(|| crate::diagram::models::PostgresMaterializedView {
            original_identity: crate::diagram::models::ViewIdentity {
                schema_name: Some(schema.to_owned()),
                name: name.to_owned(),
            },
            original_definition: definition.clone(),
            comment: None,
            owner: None,
            acl: None,
            grants: Vec::new(),
            access_method: None,
            tablespace: None,
            storage_options: Vec::new(),
            toast_options: Vec::new(),
            columns: Vec::new(),
            indexes: Vec::new(),
        });
    crate::diagram::models::DatabaseView {
        definition,
        name: name.to_owned(),
        schema_name: Some(schema.to_owned()),
        postgres_materialized,
        sql_server: None,
        triggers: Vec::new(),
    }
}

pub async fn read_schema(profile: &Profile) -> Result<ImportPreview, String> {
    let client = connect(profile).await?;
    // An empty search path makes format_type and pg_get_viewdef schema-qualify every user object.
    client
        .batch_execute(
            "SET search_path = pg_catalog; BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY",
        )
        .await
        .map_err(|error| format!("Could not start a read-only snapshot: {}", describe(&error)))?;
    let rows = query(&client, "database locale", "SELECT pg_encoding_to_char(encoding), datcollate, datctype, \
        COALESCE(to_jsonb(d)->>'datlocprovider', 'c'), \
        COALESCE(to_jsonb(d)->>'datlocale', to_jsonb(d)->>'daticulocale'), \
        to_jsonb(d)->>'daticurules', to_jsonb(d) ? 'datlocprovider' \
        FROM pg_database d WHERE datname=current_database()").await?;
    let row = rows.first().ok_or("PostgreSQL database locale query returned no row.")?;
    let mut database_properties = crate::dbms::DatabaseCreationOptions::new();
    database_properties.insert("encoding".into(), get(row, 0)?);
    database_properties.insert("lc_collate".into(), get(row, 1)?);
    database_properties.insert("lc_ctype".into(), get(row, 2)?);
    let provider: String = get(row, 3)?;
    let provider = match provider.as_str() {
        "c" => "libc", "i" => "ICU", "b" => "builtin",
        _ => return Err(format!("Unknown PostgreSQL database locale provider '{provider}'.")),
    };
    database_properties.insert("observed_locale_provider".into(), provider.into());
    database_properties.insert("observed_has_locale_provider".into(), get::<bool>(row, 6)?.to_string());
    if let Some(locale) = get::<Option<String>>(row, 4)? {
        database_properties.insert("observed_locale".into(), locale);
    } else if provider != "libc" {
        return Err(format!("PostgreSQL {provider} database locale is missing."));
    }
    if let Some(rules) = get::<Option<String>>(row, 5)? {
        database_properties.insert("observed_locale_rules".into(), rules);
    }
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
            tables.push(table_from_catalog(&schema, &name));
            native_types.push(Vec::new());
            tables.len() - 1
        });
        let (data_type, length) = logical_type(
            &get::<String>(&row, 8)?,
            get(&row, 9)?,
            get(&row, 10)?,
            get(&row, 11)?,
        );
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
        let (Some(&child), Some(&parent)) = (table_ids.get(&child_id), table_ids.get(&parent_id))
        else {
            // Keys on partitions or in system schemas are not part of the imported model.
            continue;
        };
        let foreign_key = *column_ids
            .get(&(child_id, get::<i32>(&row, 3)?))
            .ok_or("Foreign-key source column is inaccessible.")?;
        let primary_key = *column_ids
            .get(&(parent_id, get::<i32>(&row, 4)?))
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
    let mut view_ids = HashMap::new();
    for row in query(&client, "views", &views_sql()).await? {
        let schema: String = get(&row, 0)?;
        let name: String = get(&row, 1)?;
        let kind: String = get(&row, 2)?;
        let definition: Option<String> = get(&row, 3)?;
        let oid: i64 = get(&row, 5)?;
        if view_ids.insert(oid, views.len()).is_some() {
            return Err("Duplicate PostgreSQL view OID in the catalog snapshot.".into());
        }
        let mut view = view_from_catalog(&schema, &name, kind == "m", get(&row, 4)?, definition);
        if let Some(materialized) = &mut view.postgres_materialized {
            materialized.access_method =
                Some(get::<Option<String>>(&row, 6)?.ok_or_else(|| {
                    format!(
                        "The access method of PostgreSQL materialized view '{}' is unavailable.",
                        view.name
                    )
                })?);
            materialized.tablespace = get(&row, 7)?;
            if get::<i64>(&row, 8)? != 0 && materialized.tablespace.is_none() {
                return Err(format!(
                    "The tablespace of PostgreSQL materialized view '{}' is unavailable.",
                    view.name
                ));
            }
            materialized.storage_options = get(&row, 9)?;
            materialized.toast_options = get(&row, 10)?;
            materialized.comment = get(&row, 11)?;
            materialized.owner = Some(get::<Option<String>>(&row, 12)?.ok_or_else(|| {
                format!(
                    "The owner of PostgreSQL materialized view '{}' is unavailable.",
                    view.name
                )
            })?);
            materialized.acl = get(&row, 13)?;
        }
        views.push(view);
    }
    let compression_rows = query(
        &client,
        "column compression catalog capability",
        "SELECT EXISTS (SELECT 1 FROM pg_attribute WHERE attrelid = 'pg_catalog.pg_attribute'::regclass AND attname = 'attcompression' AND NOT attisdropped)",
    ).await?;
    let has_compression: bool = get(
        compression_rows
            .first()
            .ok_or("PostgreSQL compression capability query returned no result.")?,
        0,
    )?;
    for row in query(
        &client,
        "materialized view columns",
        &materialized_view_columns_sql(has_compression),
    )
    .await?
    {
        let target: i32 = get(&row, 2)?;
        if target < -1 {
            return Err("Invalid PostgreSQL materialized-view column statistics target.".into());
        }
        let column = crate::diagram::models::PostgresMaterializedColumn {
            name: get(&row, 1)?,
            statistics_target: (target >= 0).then_some(target),
            storage: get(&row, 3)?,
            compression: get(&row, 4)?,
            options: get(&row, 5)?,
            comment: get(&row, 6)?,
            acl: get(&row, 7)?,
        };
        attach_materialized_view_column(&mut views, &view_ids, get(&row, 0)?, column)?;
    }
    for row in query(
        &client,
        "materialized view grants",
        &materialized_view_grants_sql(),
    )
    .await?
    {
        let grantor: String = get::<Option<String>>(&row, 2)?
            .ok_or("A PostgreSQL materialized-view grant refers to an unavailable grantor role.")?;
        let grantee_oid: i64 = get(&row, 3)?;
        let grantee: Option<String> = get(&row, 4)?;
        let grantee = if grantee_oid == 0 {
            None
        } else {
            Some(grantee.ok_or(
                "A PostgreSQL materialized-view grant refers to an unavailable grantee role.",
            )?)
        };
        let grant = crate::diagram::models::PostgresMaterializedGrant {
            column: get(&row, 1)?,
            grantor,
            grantee,
            privilege: get(&row, 5)?,
            grantable: get(&row, 6)?,
        };
        attach_materialized_view_grant(&mut views, &view_ids, get(&row, 0)?, grant)?;
    }
    for row in query(
        &client,
        "materialized view indexes",
        &materialized_view_indexes_sql(),
    )
    .await?
    {
        let oid: i64 = get(&row, 0)?;
        let index = crate::diagram::models::PostgresMaterializedIndex {
            name: get(&row, 1)?,
            definition: get(&row, 2)?,
            valid: get(&row, 3)?,
            ready: get(&row, 4)?,
            live: get(&row, 5)?,
            tablespace: get(&row, 6)?,
            comment: get(&row, 7)?,
        };
        attach_materialized_view_index(&mut views, &view_ids, oid, index)?;
    }
    let metadata = metadata::read(&client, &table_ids, &tables, &native_types).await?;
    let _ = client.batch_execute("COMMIT").await;
    Ok(ImportPreview { database_properties: Some(database_properties),
        case_sensitive_names: true,
        warnings: Vec::new(),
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
pub fn logical_type(
    base: &str,
    typmod: i32,
    array: bool,
    enumeration: bool,
) -> (String, Option<u32>) {
    if array || enumeration {
        return ("TEXT".into(), None);
    }
    let modifier = (typmod >= 4).then(|| typmod - 4);
    match base {
        "varchar" | "bpchar" => (
            "TEXT".into(),
            modifier
                .and_then(|length| u32::try_from(length).ok())
                .filter(|n| *n > 0),
        ),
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
