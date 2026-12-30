use super::*;
use er_diagrams::test_support::{
    diagram::models::{Dbms, PgSslMode},
    vault::Profile,
};

#[test]
fn pagila_base_types_map_to_logical_types() {
    assert_eq!(
        logical_type("varchar", 49, false, false),
        ("TEXT".into(), Some(45))
    );
    assert_eq!(
        logical_type("bpchar", 24, false, false),
        ("TEXT".into(), Some(20))
    );
    assert_eq!(
        logical_type("varchar", -1, false, false),
        ("TEXT".into(), None)
    );
    assert_eq!(
        logical_type("text", -1, false, false),
        ("TEXT".into(), None)
    );
    assert_eq!(
        logical_type("int2", -1, false, false),
        ("INTEGER".into(), None)
    );
    assert_eq!(
        logical_type("int4", -1, false, false),
        ("INTEGER".into(), None)
    );
    assert_eq!(
        logical_type("bool", -1, false, false),
        ("BOOLEAN".into(), None)
    );
    assert_eq!(
        logical_type("numeric", (5 << 16 | 2) + 4, false, false),
        ("DECIMAL(5,2)".into(), None)
    );
    assert_eq!(
        logical_type("numeric", (60 << 16) + 4, false, false),
        ("DECIMAL".into(), None)
    );
    assert_eq!(
        logical_type("numeric", -1, false, false),
        ("DECIMAL".into(), None)
    );
    assert_eq!(
        logical_type("timestamptz", -1, false, false),
        ("DATETIME".into(), None)
    );
    assert_eq!(
        logical_type("date", -1, false, false),
        ("DATE".into(), None)
    );
    assert_eq!(
        logical_type("bytea", -1, false, false),
        ("BINARY".into(), None)
    );
    assert_eq!(
        logical_type("uuid", -1, false, false),
        ("UUID".into(), None)
    );
    assert_eq!(
        logical_type("tsvector", -1, false, false),
        ("TEXT".into(), None)
    );
    assert_eq!(logical_type("text", -1, true, false), ("TEXT".into(), None));
    assert_eq!(
        logical_type("mpaa_rating", -1, false, true),
        ("TEXT".into(), None)
    );
}

#[test]
fn catalog_queries_cover_user_tables_keys_and_views() {
    let columns = columns_sql();
    assert!(
        columns.contains("relkind IN ('r', 'p')") && columns.contains("NOT c.relispartition"),
        "{columns}"
    );
    assert!(
        columns.contains("format_type(a.atttypid, a.atttypmod)"),
        "{columns}"
    );
    assert!(
        columns.contains("'pg_catalog', 'information_schema'"),
        "{columns}"
    );
    assert!(foreign_keys_sql().contains("unnest(k.conkey, k.confkey) WITH ORDINALITY"));
    let views = views_sql();
    assert!(
        views.contains("relkind IN ('v', 'm')") && views.contains("pg_get_viewdef")
            && views.contains("c.relispopulated"),
        "{views}"
    );
    assert!(views.contains("am.oid = c.relam") && views.contains("ts.oid = c.reltablespace"), "{views}");
    assert!(views.contains("tc.oid = c.reltoastrelid") && views.contains("tc.reloptions"), "{views}");
    assert!(views.contains("obj_description(c.oid, 'pg_class')"), "{views}");
    assert!(views.contains("owner_role.oid = c.relowner") && views.contains("c.relacl::text"), "{views}");
    let columns = materialized_view_columns_sql(true);
    assert!(columns.contains("a.attrelid::int8") && columns.contains("c.oid = a.attrelid"), "{columns}");
    assert!(columns.contains("a.attcompression::text") && columns.contains("a.attstattarget") && columns.contains("a.attoptions"), "{columns}");
    assert!(columns.contains("col_description(a.attrelid, a.attnum)"), "{columns}");
    assert!(columns.contains("a.attacl::text"), "{columns}");
    assert!(!materialized_view_columns_sql(false).contains("a.attcompression"));
    let grants = materialized_view_grants_sql();
    assert!(grants.contains("pg_catalog.aclexplode(item.entries)") && grants.contains("c.relacl AS entries"), "{grants}");
    assert!(grants.contains("a.attrelid = c.oid") && grants.contains("a.attacl"), "{grants}");
    assert!(grants.contains("grantor.oid = acl.grantor") && grants.contains("grantee.oid = acl.grantee"), "{grants}");
    let indexes = materialized_view_indexes_sql();
    assert!(indexes.contains("i.indrelid::int8") && indexes.contains("c.oid = i.indrelid"), "{indexes}");
    assert!(indexes.contains("pg_get_indexdef(i.indexrelid)") && indexes.contains("ic.reltablespace"), "{indexes}");
    assert!(indexes.contains("i.indisvalid") && indexes.contains("i.indisready") && indexes.contains("i.indislive"), "{indexes}");
    assert!(indexes.contains("obj_description(ic.oid, 'pg_class')"), "{indexes}");
}

#[test]
fn postgres_materialized_grants_preserve_scopes_roles_and_grant_options() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::{PostgresMaterializedColumn, PostgresMaterializedGrant, Schema},
    };
    use std::collections::HashMap;
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.views = vec![
        view_from_catalog("a.b", "c", true, true, Some("SELECT 1 AS \"x.y\"".into())),
        view_from_catalog("a", "b.c", true, true, Some("SELECT 2 AS \"x.y\"".into())),
        view_from_catalog("a", "plain", false, true, Some("SELECT 3".into())),
    ];
    let ids = HashMap::from([(1, 0), (2, 1), (3, 2)]);
    schema.views[0].postgres_materialized.as_mut().unwrap().acl = Some("{acl}".into());
    attach_materialized_view_column(&mut schema.views, &ids, 1, PostgresMaterializedColumn {
        name: "x.y".into(), comment: None, acl: Some("{column_acl}".into()),
        statistics_target: None, storage: None, compression: None, options: vec![],
    }).unwrap();
    let public = PostgresMaterializedGrant {
        column: None, grantor: "owner\"é".into(), grantee: None,
        privilege: "SELECT".into(), grantable: false,
    };
    let named_public = PostgresMaterializedGrant {
        column: Some("x.y".into()), grantor: "owner\"é".into(), grantee: Some("public".into()),
        privilege: "SELECT".into(), grantable: true,
    };
    let chained = PostgresMaterializedGrant {
        column: Some("x.y".into()), grantor: "public".into(), grantee: Some("reader".into()),
        privilege: "SELECT".into(), grantable: false,
    };
    for grant in [&public, &named_public, &chained] {
        attach_materialized_view_grant(&mut schema.views, &ids, 1, grant.clone()).unwrap();
    }
    let saved: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    let grants = &saved.views[0].postgres_materialized.as_ref().unwrap().grants;
    assert!(grants == &[public.clone(), named_public.clone(), chained]);
    assert!(saved.views[1].postgres_materialized.as_ref().unwrap().grants.is_empty());
    assert!(object_script::generate(&saved, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded).unwrap_err().contains("explicit object or column privileges"));
    let mut grants_only = saved.clone();
    let metadata = grants_only.views[0].postgres_materialized.as_mut().unwrap();
    metadata.acl = None;
    metadata.columns.clear();
    assert!(object_script::generate(&grants_only, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded).unwrap_err().contains("explicit object or column privileges"));
    assert!(attach_materialized_view_grant(&mut schema.views, &ids, 1, public.clone()).is_err());
    assert!(attach_materialized_view_grant(&mut schema.views, &ids, 2, public.clone()).is_err());
    assert!(attach_materialized_view_grant(&mut schema.views, &ids, 3, public.clone()).is_err());
    assert!(attach_materialized_view_grant(&mut schema.views, &ids, 4, public.clone()).is_err());
    let mut invalid = public.clone();
    invalid.grantable = true;
    assert!(attach_materialized_view_grant(&mut schema.views, &ids, 1, invalid).is_err());
    let mut invalid = named_public;
    invalid.column = Some("X.y".into());
    assert!(attach_materialized_view_grant(&mut schema.views, &ids, 1, invalid).is_err());
    let mut changed = saved.clone();
    changed.views[0].postgres_materialized.as_mut().unwrap().grants[0].grantor = "other".into();
    assert_ne!(saved.definition_key(true), changed.definition_key(true));
}

#[test]
fn postgres_materialized_acl_scripts_validate_and_order_grant_chains() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::{PostgresMaterializedColumn, PostgresMaterializedGrant, Schema},
    };
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let mut view = view_from_catalog("a.b", "grant.view", true, false, Some("SELECT 1 AS \"x.y\"".into()));
    let metadata = view.postgres_materialized.as_mut().unwrap();
    metadata.owner = Some("owner".into());
    metadata.acl = Some("{owner=r/owner,reader=r*/owner,leaf=r/reader}".into());
    metadata.columns.push(PostgresMaterializedColumn {
        name: "x.y".into(), statistics_target: None, storage: None,
        compression: None, options: vec![], comment: None,
        acl: Some("{leaf=r/reader}".into()),
    });
    metadata.grants = vec![
        PostgresMaterializedGrant { column: Some("x.y".into()), grantor: "reader".into(),
            grantee: Some("leaf".into()), privilege: "SELECT".into(), grantable: false },
        PostgresMaterializedGrant { column: None, grantor: "reader".into(),
            grantee: Some("leaf".into()), privilege: "SELECT".into(), grantable: false },
        PostgresMaterializedGrant { column: None, grantor: "owner".into(),
            grantee: Some("reader".into()), privilege: "SELECT".into(), grantable: true },
    ];
    schema.views.push(view);
    let script = |schema: &Schema| object_script::generate(schema, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded);
    let sql = script(&schema).unwrap();
    let root = sql.find("GRANT SELECT ON TABLE \"a.b\".\"grant.view\" TO \"reader\" WITH GRANT OPTION").unwrap();
    let child = sql.find("GRANT SELECT ON TABLE \"a.b\".\"grant.view\" TO \"leaf\"").unwrap();
    let column = sql.find("GRANT SELECT (\"x.y\") ON TABLE \"a.b\".\"grant.view\" TO \"leaf\"").unwrap();
    assert!(root < child && root < column, "{sql}");
    for required in ["raw and structured ACL metadata disagree", "EXCEPT ALL", "previous_role",
        "EXCEPTION WHEN OTHERS", "pg_catalog.set_config", "target default privileges"]
    {
        assert!(sql.contains(required), "{sql}");
    }
    for case in 0..8 {
        let mut invalid = schema.clone();
        let metadata = invalid.views[0].postgres_materialized.as_mut().unwrap();
        match case {
            0 => metadata.grants[2].grantable = false,
            1 => metadata.grants[0].privilege = "SELECT; DROP ROLE owner".into(),
            2 => metadata.grants[0].column = Some("missing".into()),
            3 => metadata.grants.push(metadata.grants[2].clone()),
            4 => { metadata.grants[2].grantee = None; }
            5 => metadata.acl = None,
            6 => metadata.owner = None,
            _ => metadata.grants[0].grantor = "missing".into(),
        }
        assert!(script(&invalid).is_err(), "case {case}");
    }
    let metadata = schema.views[0].postgres_materialized.as_mut().unwrap();
    metadata.grants[0].grantee = None;
    metadata.grants[1].grantee = Some("public".into());
    let sql = script(&schema).unwrap();
    assert!(sql.contains("TO PUBLIC") && sql.contains("TO \"public\""), "{sql}");
}

#[test]
#[ignore = "requires ER_DIAGRAMS_POSTGRES_TEST_URL and CREATE privileges in a disposable database"]
fn postgres_materialized_grants_live_catalog() {
    use er_diagrams::test_support::diagram::models::PostgresMaterializedGrant;
    use std::collections::HashMap;

    let url = std::env::var("ER_DIAGRAMS_POSTGRES_TEST_URL")
        .expect("set ER_DIAGRAMS_POSTGRES_TEST_URL to a disposable PostgreSQL database");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let (client, connection) = tokio_postgres::connect(&url, tokio_postgres::NoTls)
            .await
            .expect("connect to PostgreSQL test database");
        let connection_task = tokio::spawn(connection);
        client.batch_execute("BEGIN; SET LOCAL search_path = pg_catalog").await.unwrap();
        let pid: i32 = client.query_one("SELECT pg_backend_pid()", &[]).await.unwrap().get(0);
        let schema = format!("er_acl_test_{pid}");
        let target = format!("\"{schema}\".\"grant.view\"");
        client.batch_execute(&format!(
            "CREATE SCHEMA \"{schema}\"; \
             CREATE MATERIALIZED VIEW {target} AS SELECT 1 AS \"x.y\" WITH NO DATA; \
             GRANT SELECT ON TABLE {target} TO PUBLIC; \
             GRANT SELECT (\"x.y\") ON TABLE {target} TO PUBLIC;"
        )).await.expect("create materialized view and grants");
        let row = client.query_one(
            "SELECT c.oid::int8, c.relacl::text, a.attacl::text, current_user::text \
             FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
             JOIN pg_attribute a ON a.attrelid = c.oid AND a.attname = 'x.y' \
             WHERE n.nspname = $1 AND c.relname = 'grant.view'",
            &[&schema],
        ).await.unwrap();
        let oid: i64 = row.get(0);
        let owner: String = row.get(3);
        let mut view = view_from_catalog(&schema, "grant.view", true, false, Some("SELECT 1 AS \"x.y\"".into()));
        view.postgres_materialized.as_mut().unwrap().acl = row.get(1);
        let mut views = vec![view];
        let ids = HashMap::from([(oid, 0)]);
        attach_materialized_view_column(&mut views, &ids, oid,
            er_diagrams::test_support::diagram::models::PostgresMaterializedColumn {
                name: "x.y".into(), statistics_target: None, storage: None,
                compression: None, options: vec![], comment: None, acl: row.get(2),
            }).unwrap();
        for row in client.query(&materialized_view_grants_sql(), &[]).await.unwrap() {
            if row.get::<_, i64>(0) != oid {
                continue;
            }
            let grantee_oid: i64 = row.get(3);
            let grantee: Option<String> = row.get(4);
            let grant = PostgresMaterializedGrant {
                column: row.get(1),
                grantor: row.get::<_, Option<String>>(2).expect("grantor role"),
                grantee: if grantee_oid == 0 { None } else { Some(grantee.expect("grantee role")) },
                privilege: row.get(5),
                grantable: row.get(6),
            };
            attach_materialized_view_grant(&mut views, &ids, oid, grant).unwrap();
        }
        let grants = &views[0].postgres_materialized.as_ref().unwrap().grants;
        for column in [None, Some("x.y".to_owned())] {
            assert!(grants.contains(&PostgresMaterializedGrant {
                column, grantor: owner.clone(), grantee: None,
                privilege: "SELECT".into(), grantable: false,
            }));
        }
        client.batch_execute("ROLLBACK").await.unwrap();
        drop(client);
        connection_task.await.unwrap().unwrap();
    });
}

#[test]
#[ignore = "creates and drops temporary databases on the explicitly configured disposable local PostgreSQL server"]
fn postgres_disposable_locale_import_and_creation_round_trip() {
    use er_diagrams::test_support::diagram::models::Schema;

    let mut profile = Profile::default();
    profile.host = "127.0.0.1".into();
    profile.port = std::env::var("ER_DIAGRAMS_POSTGRES_LOCALE_TEST_PORT")
        .expect("set the port of a disposable local PostgreSQL server");
    profile.database = "postgres".into();
    profile.username = "er_locale_test".into();
    profile.password = std::env::var("ER_DIAGRAMS_POSTGRES_LOCALE_TEST_PASSWORD")
        .expect("set the disposable PostgreSQL server password");
    profile.dbms = Dbms::PostgreSql;
    profile.ssl_mode = PgSslMode::Disable;
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        let admin = connect(&profile).await.expect("connect to disposable PostgreSQL server");
        let version: i32 = admin.query_one("SHOW server_version_num", &[]).await.unwrap()
            .get::<_, String>(0).parse().unwrap();
        assert!(version >= 170000, "this test requires PostgreSQL 17 or later");
        let pid: i32 = admin.query_one("SELECT pg_backend_pid()", &[]).await.unwrap().get(0);
        let timestamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
        let mut created = Vec::new();
        let result: Result<(), String> = async {
            for (provider, source_options) in [
                ("libc", "LOCALE_PROVIDER libc LC_COLLATE 'C' LC_CTYPE 'C'"),
                ("icu", "LOCALE_PROVIDER icu ICU_LOCALE 'en-US' ICU_RULES '&a < b'"),
                ("builtin", "LOCALE_PROVIDER builtin BUILTIN_LOCALE 'C.UTF-8'"),
            ] {
                let source = format!("er_loc_{pid}_{timestamp}_{provider}_src");
                let target = format!("er_loc_{pid}_{timestamp}_{provider}_dst");
                admin.batch_execute(&format!("CREATE DATABASE \"{source}\" WITH TEMPLATE template0 {source_options}"))
                    .await.map_err(|error| format!("create {provider} source: {error:?}"))?;
                created.push(source.clone());
                let mut source_profile = profile.clone();
                source_profile.database = source;
                connect(&source_profile).await?.batch_execute("CREATE TABLE locale_fixture (id integer)")
                    .await.map_err(|error| format!("create {provider} source table: {error:?}"))?;
                let imported = read_schema(&source_profile).await?;
                let properties = imported.database_properties.as_ref().ok_or("missing imported locale properties")?;
                if properties.get("observed_locale_provider").map(|value| value.to_ascii_lowercase()) != Some(provider.into()) {
                    return Err(format!("{provider} source imported the wrong provider"));
                }
                let system = crate::system(Dbms::PostgreSql);
                let options = system.database_creation_from_observed(Some(properties))?;
                let schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#)
                    .map_err(|error| error.to_string())?;
                let sql = system.database_creation_script(&target, &options, &schema, "")?
                    .ok_or("PostgreSQL creation script was not generated")?;
                admin.batch_execute(&sql).await.map_err(|error| format!("recreate {provider} database: {error:?}"))?;
                created.push(target.clone());
                let mut target_profile = profile.clone();
                target_profile.database = target;
                connect(&target_profile).await?.batch_execute("CREATE TABLE locale_fixture (id integer)")
                    .await.map_err(|error| format!("create {provider} target table: {error:?}"))?;
                let recreated = read_schema(&target_profile).await?;
                let actual = recreated.database_properties.as_ref().ok_or("missing recreated locale properties")?;
                for key in ["encoding", "lc_collate", "lc_ctype", "observed_locale_provider", "observed_locale", "observed_locale_rules"] {
                    if properties.get(key) != actual.get(key) {
                        return Err(format!("{provider} database {key} did not survive recreation: {:?} != {:?}", properties.get(key), actual.get(key)));
                    }
                }
            }
            Ok(())
        }.await;
        let mut cleanup_errors = Vec::new();
        for name in created.iter().rev() {
            if let Err(error) = admin.batch_execute(&format!("DROP DATABASE \"{name}\" WITH (FORCE)")).await {
                cleanup_errors.push(format!("{name}: {error}"));
            }
        }
        assert!(cleanup_errors.is_empty(), "could not drop temporary databases: {}", cleanup_errors.join(", "));
        result.expect("locale import and creation round trip");
    });
}

#[test]
#[ignore = "requires ER_DIAGRAMS_TEST_VAULT with Windows automatic unlock enabled"]
fn postgres_saved_server_read_only_import() {
    use er_diagrams::test_support::vault::Vault;
    let path = std::env::var_os("ER_DIAGRAMS_TEST_VAULT")
        .expect("set ER_DIAGRAMS_TEST_VAULT to the credentials vault path");
    let vault = Vault::unlock(std::path::Path::new(&path), None)
        .expect("automatically unlock the credentials vault");
    let name = std::env::var("ER_DIAGRAMS_TEST_POSTGRES_PROFILE").ok();
    let profiles: Vec<_> = vault.profiles.iter()
        .filter(|profile| profile.dbms == Dbms::PostgreSql)
        .filter(|profile| name.as_ref().is_none_or(|name| profile.name == *name))
        .filter(|profile| !profile.database.trim().is_empty())
        .collect();
    assert_eq!(profiles.len(), 1, "select exactly one saved PostgreSQL profile with a database using ER_DIAGRAMS_TEST_POSTGRES_PROFILE");
    let preview = import(profiles[0]).expect("read-only PostgreSQL schema import");
    let materialized: Vec<_> = preview.views.iter().filter_map(|view| view.postgres_materialized.as_ref()).collect();
    let explicit_acls = materialized.iter().filter(|view| {
        view.acl.is_some() || view.columns.iter().any(|column| column.acl.is_some())
    }).count();
    let grants: usize = materialized.iter().map(|view| view.grants.len()).sum();
    println!("Imported {} tables and {} views from the saved PostgreSQL connection.", preview.tables.len(), preview.views.len());
    println!("Materialized views: {}; with explicit ACLs: {explicit_acls}; structured grants: {grants}.", materialized.len());
}

#[test]
#[ignore = "creates and drops a temporary database using a saved PostgreSQL connection"]
fn postgres_saved_server_disposable_materialized_acl() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::{PostgresMaterializedGrant, Schema},
        vault::Vault,
    };

    let path = std::env::var_os("ER_DIAGRAMS_TEST_VAULT")
        .expect("set ER_DIAGRAMS_TEST_VAULT to the credentials vault path");
    let vault = Vault::unlock(std::path::Path::new(&path), None).expect("unlock vault");
    let name = std::env::var("ER_DIAGRAMS_TEST_POSTGRES_PROFILE").ok();
    let profiles: Vec<_> = vault.profiles.iter()
        .filter(|profile| profile.dbms == Dbms::PostgreSql && !profile.database.trim().is_empty())
        .filter(|profile| name.as_ref().is_none_or(|name| profile.name == *name))
        .collect();
    assert_eq!(profiles.len(), 1, "select exactly one saved PostgreSQL profile using ER_DIAGRAMS_TEST_POSTGRES_PROFILE");
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        let admin = connect(profiles[0]).await.expect("connect to saved PostgreSQL server");
        let pid: i32 = admin.query_one("SELECT pg_backend_pid()", &[]).await.unwrap().get(0);
        let timestamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
        let database = format!("er_acl_test_{pid}_{timestamp}");
        let quoted = format!("\"{database}\"");
        admin.batch_execute(&format!("CREATE DATABASE {quoted}")).await
            .expect("create temporary PostgreSQL database");
        println!("Created temporary test database {database}.");

        let mut profile = profiles[0].clone();
        profile.database = database.clone();
        let mut created_roles = Vec::new();
        let result: Result<(), String> = async {
            let client = connect(&profile).await?;
            let owner_row = client.query_one("SELECT current_user::text, quote_ident(current_user)", &[])
                .await.map_err(|error| error.to_string())?;
            let owner: String = owner_row.get(0);
            let quoted_owner: String = owner_row.get(1);
            let quote = |name: &str| format!("\"{}\"", name.replace('"', "\"\""));
            let chain_owner = format!("er_acl_{pid}_{timestamp}_own.er");
            let middle = format!("er_acl_{pid}_{timestamp}_mid\"dle");
            let leaf = format!("er_acl_{pid}_{timestamp}_reader");
            for role in [&chain_owner, &middle, &leaf] {
                client.batch_execute(&format!("CREATE ROLE {} NOLOGIN", quote(role))).await
                    .map_err(|error| format!("create temporary grant-chain role: {error:?}"))?;
                created_roles.push(role.clone());
            }
            client.batch_execute(&format!(
                "CREATE SCHEMA \"acl.test\"; \
                 CREATE TABLE \"acl.test\".source (\"x.y\" integer); \
                 INSERT INTO \"acl.test\".source VALUES (1); \
                 CREATE MATERIALIZED VIEW \"acl.test\".\"grant.view\" AS SELECT \"x.y\" FROM \"acl.test\".source WITH NO DATA; \
                 CREATE INDEX \"index.name\" ON \"acl.test\".\"grant.view\" (\"x.y\"); \
                 COMMENT ON MATERIALIZED VIEW \"acl.test\".\"grant.view\" IS 'view comment'; \
                 COMMENT ON COLUMN \"acl.test\".\"grant.view\".\"x.y\" IS 'column comment'; \
                 COMMENT ON INDEX \"acl.test\".\"index.name\" IS 'index comment'; \
                 GRANT SELECT ON TABLE \"acl.test\".\"grant.view\" TO PUBLIC; \
                 GRANT SELECT (\"x.y\") ON TABLE \"acl.test\".\"grant.view\" TO PUBLIC; \
                 GRANT SELECT ON TABLE \"acl.test\".\"grant.view\" TO {quoted_owner} WITH GRANT OPTION; \
                 CREATE MATERIALIZED VIEW \"acl.test\".\"replay.view\" WITH (fillfactor=75) AS SELECT \"x.y\" FROM \"acl.test\".source WITH NO DATA; \
                 CREATE INDEX \"replay.index\" ON \"acl.test\".\"replay.view\" (\"x.y\"); \
                 ALTER MATERIALIZED VIEW \"acl.test\".\"replay.view\" ALTER COLUMN \"x.y\" SET STATISTICS 42; \
                 ALTER MATERIALIZED VIEW \"acl.test\".\"replay.view\" ALTER COLUMN \"x.y\" SET (n_distinct = 3); \
                 COMMENT ON MATERIALIZED VIEW \"acl.test\".\"replay.view\" IS 'replay view'; \
                 COMMENT ON COLUMN \"acl.test\".\"replay.view\".\"x.y\" IS 'replay column'; \
                 COMMENT ON INDEX \"acl.test\".\"replay.index\" IS 'replay index'; \
                 CREATE MATERIALIZED VIEW \"acl.test\".empty_acl AS SELECT 1 AS x; \
                 REVOKE ALL ON TABLE \"acl.test\".empty_acl FROM {quoted_owner}; \
                 CREATE MATERIALIZED VIEW \"acl.test\".column_only AS SELECT 1 AS \"x.y\"; \
                 GRANT SELECT (\"x.y\") ON TABLE \"acl.test\".column_only TO PUBLIC; \
                 CREATE MATERIALIZED VIEW \"acl.test\".default_acl AS SELECT 1 AS x;"
            )).await.map_err(|error| format!("create test fixtures: {error}"))?;
            client.batch_execute(&format!(
                "GRANT USAGE, CREATE ON SCHEMA \"acl.test\" TO {chain_owner}; \
                 GRANT USAGE ON SCHEMA \"acl.test\" TO {middle}, {leaf}; \
                 CREATE MATERIALIZED VIEW \"acl.test\".\"chain.view\" AS SELECT 1 AS \"x.y\" WITH NO DATA; \
                 ALTER MATERIALIZED VIEW \"acl.test\".\"chain.view\" OWNER TO {chain_owner}; \
                 BEGIN; SET LOCAL ROLE {chain_owner}; \
                 GRANT SELECT ON TABLE \"acl.test\".\"chain.view\" TO {middle} WITH GRANT OPTION; \
                 GRANT REFERENCES (\"x.y\") ON TABLE \"acl.test\".\"chain.view\" TO {middle} WITH GRANT OPTION; \
                 COMMIT; \
                 BEGIN; SET LOCAL ROLE {middle}; \
                 GRANT SELECT ON TABLE \"acl.test\".\"chain.view\" TO {leaf}; \
                 GRANT REFERENCES (\"x.y\") ON TABLE \"acl.test\".\"chain.view\" TO {leaf}; \
                 COMMIT;",
                chain_owner = quote(&chain_owner), middle = quote(&middle), leaf = quote(&leaf),
            )).await.map_err(|error| format!("create grant-chain fixture: {error:?}"))?;

            let preview = read_schema(&profile).await?;
            let properties = preview.database_properties.as_ref().ok_or("missing database locale")?;
            for (key, sql) in [("encoding", "SHOW server_encoding"), ("lc_collate", "SHOW lc_collate"), ("lc_ctype", "SHOW lc_ctype")] {
                let expected: String = client.query_one(sql, &[]).await.map_err(|error| error.to_string())?.get(0);
                if properties.get(key) != Some(&expected) {
                    return Err(format!("database {key} did not match the live fixture"));
                }
            }
            let find = |name: &str| preview.views.iter()
                .find(|view| view.schema_name.as_deref() == Some("acl.test") && view.name == name)
                .ok_or_else(|| format!("missing fixture view {name}"));
            let view = find("grant.view")?;
            let metadata = view.postgres_materialized.as_ref().ok_or("missing materialized metadata")?;
            if metadata.owner.as_deref() != Some(&owner) || metadata.acl.is_none()
                || metadata.comment.as_deref() != Some("view comment")
                || !view.definition.as_deref().is_some_and(|definition| definition.contains("WITH NO DATA"))
                || !metadata.indexes.iter().any(|index| index.name == "index.name" && index.comment.as_deref() == Some("index comment"))
                || !metadata.columns.iter().any(|column| column.name == "x.y" && column.acl.is_some() && column.comment.as_deref() == Some("column comment"))
            {
                return Err("materialized-view metadata did not match the live fixture".into());
            }
            for column in [None, Some("x.y".to_owned())] {
                let expected = PostgresMaterializedGrant {
                    column, grantor: owner.clone(), grantee: None, privilege: "SELECT".into(), grantable: false,
                };
                if !metadata.grants.contains(&expected) {
                    return Err("missing PUBLIC object or column SELECT grant".into());
                }
            }
            if !metadata.grants.iter().any(|grant| grant.column.is_none()
                && grant.grantor == owner && grant.grantee.as_deref() == Some(&owner)
                && grant.privilege == "SELECT" && grant.grantable)
            {
                return Err("missing owner SELECT grant option".into());
            }
            let empty = find("empty_acl")?.postgres_materialized.as_ref().ok_or("missing empty ACL metadata")?;
            if empty.acl.as_deref() != Some("{}") || !empty.grants.is_empty() {
                return Err("explicit empty ACL was not preserved".into());
            }
            if find("default_acl")?.postgres_materialized.as_ref().ok_or("missing default ACL metadata")?.acl.is_some() {
                return Err("default ACL was not preserved as NULL".into());
            }
            let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).map_err(|error| error.to_string())?;
            schema.views.push(view.clone());
            let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).map_err(|error| error.to_string())?)
                .map_err(|error| error.to_string())?;
            if !restored.views[0].postgres_materialized.as_ref().is_some_and(|restored| restored == metadata) {
                return Err("materialized-view ACL metadata did not survive serialization".into());
            }
            let acl_replay = object_script::generate(&restored, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded)?;
            client.batch_execute("DROP MATERIALIZED VIEW \"acl.test\".\"grant.view\"").await
                .map_err(|error| format!("drop view before ACL replay: {error}"))?;
            client.batch_execute(&acl_replay).await.map_err(|error| format!("replay object and column ACLs: {error:?}"))?;
            let acl_reimport = read_schema(&profile).await?;
            let recreated_acl = acl_reimport.views.iter().find(|view| view.schema_name.as_deref() == Some("acl.test") && view.name == "grant.view")
                .and_then(|view| view.postgres_materialized.as_ref()).ok_or("replayed ACL view not found")?;
            if recreated_acl.grants.len() != metadata.grants.len()
                || !metadata.grants.iter().all(|grant| recreated_acl.grants.contains(grant))
            {
                return Err("object and column ACLs did not survive replay".into());
            }
            let chain = find("chain.view")?;
            let chain_grants = &chain.postgres_materialized.as_ref().ok_or("missing chain metadata")?.grants;
            if !chain_grants.iter().any(|grant| grant.column.as_deref() == Some("x.y")
                && grant.grantor == middle && grant.grantee.as_deref() == Some(&leaf) && grant.privilege == "REFERENCES")
            {
                return Err("column grant chain was not imported".into());
            }
            schema.views = vec![chain.clone()];
            schema.views[0].postgres_materialized.as_mut().unwrap().grants.reverse();
            let chain_script = object_script::generate(&schema, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded)?;
            client.batch_execute("DROP MATERIALIZED VIEW \"acl.test\".\"chain.view\"").await
                .map_err(|error| format!("drop grant-chain fixture: {error:?}"))?;
            client.batch_execute(&chain_script).await.map_err(|error| format!("replay grant chains: {error:?}"))?;
            let chain_reimport = read_schema(&profile).await?;
            let recreated_chain = chain_reimport.views.iter().find(|view| view.schema_name.as_deref() == Some("acl.test") && view.name == "chain.view")
                .and_then(|view| view.postgres_materialized.as_ref()).ok_or("replayed chain view not found")?;
            if recreated_chain.grants.len() != chain_grants.len()
                || !chain_grants.iter().all(|grant| recreated_chain.grants.contains(grant))
            {
                return Err("grantors, grantees or grant options changed during chain replay".into());
            }
            let current_role: String = client.query_one("SELECT current_user::text", &[]).await
                .map_err(|error| error.to_string())?.get(0);
            if current_role != owner {
                return Err("ACL replay did not restore the executor role".into());
            }
            schema.views = vec![chain.clone()];
            schema.views[0].postgres_materialized.as_mut().unwrap().grants.retain(|grant| grant.grantee.as_deref() != Some(&leaf));
            let tampered_script = object_script::generate(&schema, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded)?;
            client.batch_execute("DROP MATERIALIZED VIEW \"acl.test\".\"chain.view\"").await
                .map_err(|error| error.to_string())?;
            match client.batch_execute(&tampered_script).await {
                Err(error) if error.as_db_error().is_some_and(|db| db.message().contains("raw and structured ACL metadata disagree")) => {}
                Err(error) => return Err(format!("unexpected inconsistent metadata failure: {error:?}")),
                Ok(()) => return Err("ACL replay accepted incomplete structured grants".into()),
            }
            let current_role: String = client.query_one("SELECT current_user::text", &[]).await
                .map_err(|error| error.to_string())?.get(0);
            if current_role != owner {
                return Err("failed ACL replay did not restore the executor role".into());
            }
            client.batch_execute(&format!("SET SESSION AUTHORIZATION {}", quote(&chain_owner))).await
                .map_err(|error| format!("select restricted fixture executor: {error:?}"))?;
            let restricted_result = client.batch_execute(&chain_script).await;
            let restricted_role = client.query_one("SELECT current_user::text", &[]).await;
            client.batch_execute("RESET SESSION AUTHORIZATION").await
                .map_err(|error| format!("restore fixture administrator: {error:?}"))?;
            match restricted_result {
                Err(error) if error.code() == Some(&tokio_postgres::error::SqlState::INSUFFICIENT_PRIVILEGE) => {}
                Err(error) => return Err(format!("unexpected restricted executor failure: {error:?}")),
                Ok(()) => return Err("restricted executor unexpectedly replayed another grantor's privileges".into()),
            }
            if restricted_role.map_err(|error| error.to_string())?.get::<_, String>(0) != chain_owner {
                return Err("ACL role switching leaked after a permission failure".into());
            }
            client.batch_execute(&chain_script).await.map_err(|error| format!("restore chain fixture after failed replay: {error:?}"))?;

            schema.views = vec![find("column_only")?.clone()];
            if schema.views[0].postgres_materialized.as_ref().unwrap().acl.is_some() {
                return Err("column-only fixture unexpectedly has an explicit relation ACL".into());
            }
            let column_replay = object_script::generate(&schema, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded)?;
            client.batch_execute("DROP MATERIALIZED VIEW \"acl.test\".column_only").await.map_err(|error| error.to_string())?;
            client.batch_execute(&column_replay).await.map_err(|error| format!("replay column-only ACL: {error:?}"))?;
            let column_import = read_schema(&profile).await?;
            let column_metadata = column_import.views.iter().find(|view| view.schema_name.as_deref() == Some("acl.test") && view.name == "column_only")
                .and_then(|view| view.postgres_materialized.as_ref()).ok_or("replayed column-only view not found")?;
            if column_metadata.acl.is_some() || !column_metadata.grants.iter().any(|grant| grant.column.as_deref() == Some("x.y")
                && grant.grantee.is_none() && grant.privilege == "SELECT" && !grant.grantable)
            {
                return Err("column-only ACL did not survive replay".into());
            }
            schema.views = vec![find("replay.view")?.clone()];
            let replay = object_script::generate(&schema, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded)?;
            client.batch_execute("DROP MATERIALIZED VIEW \"acl.test\".\"replay.view\"").await
                .map_err(|error| format!("drop view before script replay: {error}"))?;
            client.batch_execute(&replay).await.map_err(|error| format!("replay generated materialized-view script: {error}"))?;
            let replayed = read_schema(&profile).await?;
            let replayed_view = replayed.views.iter().find(|view| view.schema_name.as_deref() == Some("acl.test") && view.name == "replay.view")
                .ok_or("replayed view not found")?;
            let recreated = replayed_view.postgres_materialized.as_ref().ok_or("replayed materialized metadata not found")?;
            if recreated.owner.as_deref() != Some(&owner)
                || !replayed_view.definition.as_deref().is_some_and(|definition| definition.contains("WITH NO DATA"))
                || recreated.comment.as_deref() != Some("replay view")
                || !recreated.storage_options.iter().any(|option| option == "fillfactor=75")
                || !recreated.columns.iter().any(|column| column.name == "x.y" && column.comment.as_deref() == Some("replay column")
                    && column.statistics_target == Some(42) && column.options.iter().any(|option| option == "n_distinct=3"))
                || !recreated.indexes.iter().any(|index| index.name == "replay.index" && index.comment.as_deref() == Some("replay index"))
            {
                return Err("replayed materialized-view properties did not match".into());
            }
            schema.views = vec![find("empty_acl")?.clone()];
            let empty_replay = object_script::generate(&schema, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded)?;
            client.batch_execute(
                "DROP MATERIALIZED VIEW \"acl.test\".empty_acl; \
                 ALTER DEFAULT PRIVILEGES IN SCHEMA \"acl.test\" GRANT SELECT ON TABLES TO PUBLIC"
            ).await.map_err(|error| format!("prepare changed target defaults: {error}"))?;
            match client.batch_execute(&empty_replay).await {
                Err(error) if error.as_db_error().is_some_and(|db| db.message().contains("target default privileges")) => {}
                Err(error) => return Err(format!("unexpected changed-defaults failure: {error}")),
                Ok(()) => return Err("empty ACL replay accepted changed target defaults".into()),
            }
            client.batch_execute(
                "DROP MATERIALIZED VIEW IF EXISTS \"acl.test\".empty_acl; \
                 ALTER DEFAULT PRIVILEGES IN SCHEMA \"acl.test\" REVOKE SELECT ON TABLES FROM PUBLIC"
            ).await.map_err(|error| format!("restore target defaults: {error}"))?;
            client.batch_execute(&empty_replay).await.map_err(|error| format!("replay empty ACL: {error:?}"))?;
            let empty_reimport = read_schema(&profile).await?;
            let recreated_empty = empty_reimport.views.iter().find(|view| view.schema_name.as_deref() == Some("acl.test") && view.name == "empty_acl")
                .and_then(|view| view.postgres_materialized.as_ref()).ok_or("replayed empty ACL view not found")?;
            if recreated_empty.acl.as_deref() != Some("{}") || !recreated_empty.grants.is_empty() {
                return Err("empty ACL did not survive script replay".into());
            }
            drop(client);
            Ok(())
        }.await;

        let mut cleanup = Err("database cleanup was not attempted".to_owned());
        for _ in 0..20 {
            match admin.batch_execute(&format!("DROP DATABASE {quoted}")).await {
                Ok(()) => { cleanup = Ok(()); break; }
                Err(error) => {
                    cleanup = Err(error.to_string());
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
            }
        }
        cleanup.unwrap_or_else(|error| panic!("Could not drop temporary database {database}: {error}"));
        println!("Dropped temporary test database {database}.");
        for role in created_roles.iter().rev() {
            admin.batch_execute(&format!("DROP ROLE \"{}\"", role.replace('"', "\"\""))).await
                .unwrap_or_else(|error| panic!("Could not remove temporary grant-chain role {role}: {error}"));
        }
        result.expect("live materialized-view ACL fixture");
    });
}

#[test]
fn postgres_materialized_ownership_and_explicit_acls_are_not_lost() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::{PostgresMaterializedColumn, Schema},
    };
    use std::collections::HashMap;
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let mut view = view_from_catalog("a.b", "View", true, false, Some("SELECT 1 AS c".into()));
    view.postgres_materialized.as_mut().unwrap().owner = Some("own\"er".into());
    schema.views.push(view);
    let ids = HashMap::from([(41, 0)]);
    let script = |schema: &Schema| object_script::generate(schema, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded);
    let sql = script(&schema).unwrap();
    assert!(sql.contains("ALTER MATERIALIZED VIEW \"a.b\".\"View\" OWNER TO \"own\"\"er\";"), "{sql}");
    assert!(sql.contains("Privileges depend on target default privileges"), "{sql}");
    assert!(sql.find("WITH NO DATA;").unwrap() < sql.find("OWNER TO").unwrap());
    let before = schema.definition_key(true);
    let acl = r#"{"reader=r/owner","=r/owner"}"#;
    schema.views[0].postgres_materialized.as_mut().unwrap().acl = Some(acl.into());
    assert_ne!(before, schema.definition_key(true));
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert_eq!(restored.views[0].postgres_materialized.as_ref().unwrap().acl.as_deref(), Some(acl));
    assert!(script(&restored).unwrap().contains("raw and structured ACL metadata disagree"));
    schema.views[0].postgres_materialized.as_mut().unwrap().acl = Some("{}".into());
    let empty_script = script(&schema).unwrap();
    assert!(empty_script.contains("pg_catalog.acldefault") && empty_script.contains("REVOKE ALL PRIVILEGES ON TABLE \"a.b\".\"View\" FROM \"own\"\"er\""), "{empty_script}");
    let mut invalid_empty = schema.clone();
    invalid_empty.views[0].postgres_materialized.as_mut().unwrap().owner = None;
    assert!(script(&invalid_empty).is_err());
    invalid_empty = schema.clone();
    invalid_empty.views[0].definition = Some("CREATE MATERIALIZED VIEW \"a.b\".\"View\" AS SELECT 2 AS c".into());
    assert!(script(&invalid_empty).is_err());
    schema.views[0].postgres_materialized.as_mut().unwrap().acl = None;
    attach_materialized_view_column(&mut schema.views, &ids, 41, PostgresMaterializedColumn {
        name: "c".into(), comment: None, acl: Some("{}".into()), statistics_target: None,
        storage: None, compression: None, options: vec![],
    }).unwrap();
    assert_eq!(schema.views[0].postgres_materialized.as_ref().unwrap().columns.len(), 1);
    assert!(script(&schema).unwrap().contains("ACL replay"));
    schema.views[0].postgres_materialized.as_mut().unwrap().columns.clear();
    schema.views[0].name = "renamed".into();
    schema.views[0].definition = Some("CREATE MATERIALIZED VIEW \"a.b\".renamed AS SELECT 1".into());
    assert!(script(&schema).unwrap_err().contains("ownership"));
}

#[test]
fn postgres_materialized_comments_survive_import_save_and_script() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::{PostgresMaterializedColumn, PostgresMaterializedIndex, Schema},
    };
    use std::collections::HashMap;
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.views = vec![
        view_from_catalog("a.b", "v\"é", true, false, Some("SELECT 1 AS \"x.y\"".into())),
        view_from_catalog("a", "b.v\"é", true, true, Some("SELECT 2 AS \"x.y\"".into())),
    ];
    let ids = HashMap::from([(1, 0), (2, 1)]);
    schema.views[0].postgres_materialized.as_mut().unwrap().comment = Some("it's \\ path\nsecond".into());
    attach_materialized_view_column(&mut schema.views, &ids, 1, PostgresMaterializedColumn {
        name: "x.y".into(), comment: Some("column's é".into()), statistics_target: None,
        storage: None, compression: None, options: vec![], acl: None,
    }).unwrap();
    attach_materialized_view_index(&mut schema.views, &ids, 1, PostgresMaterializedIndex {
        name: "i\"x".into(), comment: Some("index\\comment".into()),
        definition: Some("CREATE INDEX \"i\"\"x\" ON \"a.b\".\"v\"\"é\" USING btree (\"x.y\")".into()),
        tablespace: None, valid: true, ready: true, live: true,
    }).unwrap();
    let key = schema.definition_key(true);
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert!(schema == restored);
    let text = object_script::generate(&restored, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded).unwrap();
    let view_comment = "COMMENT ON MATERIALIZED VIEW \"a.b\".\"v\"\"é\" IS E'it''s \\\\ path\nsecond';";
    let column_comment = "COMMENT ON COLUMN \"a.b\".\"v\"\"é\".\"x.y\" IS E'column''s é';";
    let index_comment = "COMMENT ON INDEX \"a.b\".\"i\"\"x\" IS E'index\\\\comment';";
    assert!(text.contains(view_comment), "{text}");
    assert!(text.contains(column_comment), "{text}");
    assert!(text.contains(index_comment), "{text}");
    assert!(text.find("CREATE MATERIALIZED VIEW \"a.b\"").unwrap() < text.find(view_comment).unwrap());
    assert!(text.find("CREATE INDEX \"i\"\"x\"").unwrap() < text.find(index_comment).unwrap());
    assert!(schema.views[1].postgres_materialized.as_ref().unwrap().columns.is_empty());
    schema.views[0].postgres_materialized.as_mut().unwrap().comment = None;
    assert_ne!(key, schema.definition_key(true));
}

#[test]
fn postgres_materialized_comments_reject_stale_or_invalid_metadata() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::{PostgresMaterializedColumn, PostgresMaterializedIndex, Schema},
    };
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let mut view = view_from_catalog("s", "v", true, true, Some("SELECT 1 AS c".into()));
    view.postgres_materialized.as_mut().unwrap().comment = Some("valid".into());
    schema.views.push(view);
    let script = |schema: &Schema| object_script::generate(schema, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded);
    let mut changed = schema.clone();
    changed.views[0].name = "other".into();
    changed.views[0].definition = Some("CREATE MATERIALIZED VIEW s.other AS SELECT 1 AS c".into());
    assert!(script(&changed).unwrap_err().contains("identity or kind changed"));
    for comment in ["", "invalid\0text"] {
        changed = schema.clone();
        changed.views[0].postgres_materialized.as_mut().unwrap().comment = Some(comment.into());
        assert!(script(&changed).unwrap_err().contains("comment cannot"));
    }
    changed = schema.clone();
    changed.views[0].postgres_materialized.as_mut().unwrap().columns.push(PostgresMaterializedColumn {
        name: "c".into(), comment: Some("valid".into()), statistics_target: None, storage: None,
        compression: None, options: vec![], acl: None,
    });
    changed.views[0].definition = Some("CREATE MATERIALIZED VIEW s.v AS SELECT 2 AS other".into());
    assert!(script(&changed).unwrap_err().contains("column settings"));
    changed = schema.clone();
    changed.views[0].postgres_materialized.as_mut().unwrap().indexes.push(PostgresMaterializedIndex {
        name: "idx".into(), comment: Some("invalid\0text".into()),
        definition: Some("CREATE INDEX idx ON s.v USING btree (c)".into()),
        tablespace: None, valid: true, ready: true, live: true,
    });
    assert!(script(&changed).unwrap_err().contains("comment cannot"));
}

#[test]
fn postgres_materialized_view_column_settings_round_trip_by_oid() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::{PostgresMaterializedColumn, PostgresMaterializedIndex, Schema},
    };
    use std::collections::HashMap;
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.views = vec![
        view_from_catalog("a.b", "c", true, false, Some("SELECT 'x' AS \"Col\"\"é\"".into())),
        view_from_catalog("a", "b.c", true, true, Some("SELECT 'x' AS \"Col\"\"é\"".into())),
        view_from_catalog("a", "plain", false, true, Some("SELECT 1".into())),
    ];
    let ids = HashMap::from([(1, 0), (2, 1), (3, 2)]);
    let column = PostgresMaterializedColumn {
        name: "Col\"é".into(), statistics_target: Some(0), storage: Some("m".into()),
        compression: Some("l".into()), options: vec!["n_distinct=-0.5".into(), "pg_attver=123".into()],
        comment: None, acl: None,
    };
    attach_materialized_view_column(&mut schema.views, &ids, 1, column.clone()).unwrap();
    assert_eq!(schema.views[0].postgres_materialized.as_ref().unwrap().columns[0].options, ["n_distinct=-0.5"]);
    schema.views[0].postgres_materialized.as_mut().unwrap().indexes.push(PostgresMaterializedIndex {
        name: "idx".into(),
        comment: None,
        definition: Some("CREATE INDEX idx ON \"a.b\".c USING btree (\"Col\"\"é\")".into()),
        tablespace: None, valid: true, ready: true, live: true,
    });
    assert!(attach_materialized_view_column(&mut schema.views, &ids, 3, column.clone()).is_err());
    assert!(attach_materialized_view_column(&mut schema.views, &ids, 4, column).is_err());
    let empty = PostgresMaterializedColumn {
        name: "unused".into(), statistics_target: None, storage: None,
        compression: None, options: vec![],
        comment: None, acl: None,
    };
    attach_materialized_view_column(&mut schema.views, &ids, 2, empty).unwrap();
    assert!(schema.views[1].postgres_materialized.as_ref().unwrap().columns.is_empty());
    let before = schema.definition_key(true);
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert!(restored == schema);
    let sql = object_script::generate(&restored, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded).unwrap();
    let target = "ALTER MATERIALIZED VIEW \"a.b\".\"c\" ALTER COLUMN \"Col\"\"é\"";
    for action in ["SET STATISTICS 0;", "SET STORAGE MAIN;", "SET COMPRESSION lz4;", "SET (\"n_distinct\" = E'-0.5');"] {
        assert!(sql.contains(&format!("{target} {action}")), "{sql}");
    }
    assert!(sql.find("WITH NO DATA;").unwrap() < sql.find(target).unwrap());
    assert!(sql.find("SET (\"n_distinct\" = E'-0.5');").unwrap() < sql.find("CREATE INDEX idx").unwrap());
    schema.views[0].postgres_materialized.as_mut().unwrap().columns[0].statistics_target = Some(42);
    assert_ne!(before, schema.definition_key(true));
}

#[test]
fn postgres_materialized_view_column_settings_reject_stale_or_unsupported_metadata() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::{PostgresMaterializedColumn, Schema},
    };
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let mut view = view_from_catalog("s", "v", true, true, Some("SELECT 1 AS c".into()));
    view.postgres_materialized.as_mut().unwrap().columns.push(PostgresMaterializedColumn {
        name: "c".into(), statistics_target: Some(10000), storage: Some("x".into()),
        compression: Some("p".into()), options: vec!["n_distinct=3".into()],
        comment: None, acl: None,
    });
    schema.views.push(view);
    let script = |schema: &Schema| object_script::generate(schema, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded);
    let sql = script(&schema).unwrap();
    assert!(sql.contains("SET STORAGE EXTENDED") && sql.contains("SET COMPRESSION pglz"));
    for (mode, expected) in [("p", "PLAIN"), ("e", "EXTERNAL")] {
        let mut changed = schema.clone();
        changed.views[0].postgres_materialized.as_mut().unwrap().columns[0].storage = Some(mode.into());
        assert!(script(&changed).unwrap().contains(&format!("SET STORAGE {expected}")));
    }
    let mut changed = schema.clone();
    changed.views[0].definition = Some("CREATE MATERIALIZED VIEW s.v AS SELECT 2 AS c".into());
    assert!(script(&changed).unwrap_err().contains("column settings") && script(&changed).unwrap_err().contains("changed"));
    changed = schema.clone();
    changed.views[0].name = "renamed".into();
    changed.views[0].definition = Some("CREATE MATERIALIZED VIEW s.renamed AS SELECT 1 AS c".into());
    assert!(script(&changed).is_err());
    for field in 0..7 {
        changed = schema.clone();
        let columns = &mut changed.views[0].postgres_materialized.as_mut().unwrap().columns;
        match field {
            0 => columns[0].statistics_target = Some(-1),
            1 => columns[0].statistics_target = Some(10001),
            2 => columns[0].storage = Some("z".into()),
            3 => columns[0].compression = Some("z".into()),
            4 => columns[0].options = vec!["pg_unknown=1".into()],
            5 => columns[0].options = vec!["n_distinct=1".into(), "n_distinct=2".into()],
            _ => columns.push(columns[0].clone()),
        }
        assert!(script(&changed).is_err(), "case {field}");
    }
    let mut legacy = schema.clone();
    legacy.views[0].postgres_materialized.as_mut().unwrap().columns[0].options = vec!["pg_attver=123".into()];
    let sql = script(&legacy).unwrap();
    assert!(!sql.contains("pg_attver") && !sql.contains("SET ();"), "{sql}");
}

#[test]
fn postgres_materialized_view_storage_properties_round_trip_and_script() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::Schema,
    };
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let mut view = view_from_catalog("a.b", "v\"é", true, false, Some("SELECT 'AS' AS label".into()));
    let properties = view.postgres_materialized.as_mut().unwrap();
    properties.access_method = Some("heap".into());
    properties.tablespace = Some("t\"é".into());
    properties.storage_options = vec!["fillfactor=75".into(), "custom=a'b\\c=d".into()];
    properties.toast_options = vec!["autovacuum_enabled=false".into()];
    schema.views.push(view);
    let original_key = schema.definition_key(true);
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert!(restored == schema);
    let script = |schema: &Schema| object_script::generate(schema, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded);
    let sql = script(&restored).unwrap();
    assert!(sql.contains("CREATE MATERIALIZED VIEW \"a.b\".\"v\"\"é\" USING \"heap\" WITH (\"fillfactor\" = E'75', \"custom\" = E'a''b\\\\c=d', toast.\"autovacuum_enabled\" = E'false') TABLESPACE \"t\"\"é\" AS"), "{sql}");
    assert!(sql.contains("SELECT 'AS' AS label\nWITH NO DATA;"), "{sql}");
    schema.views[0].postgres_materialized.as_mut().unwrap().storage_options[0] = "fillfactor=80".into();
    assert_ne!(original_key, schema.definition_key(true));
    schema.views[0].definition = Some("CREATE MATERIALIZED VIEW \"a.b\".\"v\"\"é\" AS SELECT 2 AS label WITH NO DATA".into());
    assert!(script(&schema).is_ok());
    schema.views[0].definition = Some("CREATE MATERIALIZED VIEW \"a.b\".\"v\"\"é\" AS SELECT 2 AS label -- end".into());
    let sql = script(&schema).unwrap();
    assert!(sql.contains("SELECT 2 AS label; -- end"), "{sql}");
}

#[test]
fn postgres_materialized_view_storage_properties_reject_unsafe_edits() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::Schema,
    };
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let mut view = view_from_catalog("s", "v", true, true, Some("SELECT 1".into()));
    view.postgres_materialized.as_mut().unwrap().access_method = Some("heap".into());
    schema.views.push(view);
    let script = |schema: &Schema| object_script::generate(schema, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded);
    assert!(script(&schema).is_ok());
    let mut changed = schema.clone();
    changed.views[0].name = "other".into();
    changed.views[0].definition = Some("CREATE MATERIALIZED VIEW s.other AS SELECT 1".into());
    assert!(script(&changed).unwrap_err().contains("identity or kind changed"));
    changed = schema.clone();
    changed.views[0].definition = Some("CREATE VIEW s.v AS SELECT 1".into());
    assert!(script(&changed).unwrap_err().contains("identity or kind changed"));
    changed = schema.clone();
    changed.views[0].definition = Some("CREATE MATERIALIZED VIEW s.v (x) AS SELECT 1".into());
    assert!(script(&changed).unwrap_err().contains("edited declaration"));
    for options in [vec!["malformed"], vec!["a=1", "a=2"], vec!["a.b=1"], vec!["a=x\0y"]] {
        changed = schema.clone();
        changed.views[0].postgres_materialized.as_mut().unwrap().storage_options = options.into_iter().map(str::to_owned).collect();
        assert!(script(&changed).is_err());
    }
}

#[test]
fn postgres_materialized_view_indexes_round_trip_and_script_after_their_view() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::{PostgresMaterializedIndex, Schema},
    };
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let mut view = view_from_catalog("a.b", "Mixed.Name", true, false, Some("SELECT 'A'::text AS label".into()));
    view.postgres_materialized.as_mut().unwrap().indexes.push(PostgresMaterializedIndex {
        name: "Mix\"idx".into(),
        comment: None,
        definition: Some("CREATE UNIQUE INDEX \"Mix\"\"idx\" ON \"a.b\".\"Mixed.Name\" USING btree (lower(label) text_pattern_ops) WITH (fillfactor='80') WHERE (label <> 'a;b')".into()),
        tablespace: Some("Space\"Name".into()), valid: true, ready: true, live: true,
    });
    schema.views.push(view);
    schema.views.push(view_from_catalog("a", "b.Mixed.Name", true, false, Some("SELECT 1".into())));
    let before = schema.definition_key(true);
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert!(restored == schema);
    let sql = object_script::generate(&restored, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded).unwrap();
    let view_at = sql.find("CREATE MATERIALIZED VIEW \"a.b\".\"Mixed.Name\"").unwrap();
    let index_at = sql.find("CREATE UNIQUE INDEX \"Mix\"\"idx\"").unwrap();
    assert!(view_at < index_at, "{sql}");
    assert!(sql.contains("lower(label) text_pattern_ops) WITH (fillfactor='80') \nTABLESPACE \"Space\"\"Name\"\nWHERE (label <> 'a;b')"), "{sql}");
    schema.views[0].postgres_materialized.as_mut().unwrap().indexes[0].tablespace = None;
    assert_ne!(before, schema.definition_key(true));
    let sql = object_script::generate(&schema, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded).unwrap();
    assert!(sql.contains("WITH (fillfactor='80') WHERE (label <> 'a;b')\n;"), "{sql}");
    let index = &mut schema.views[0].postgres_materialized.as_mut().unwrap().indexes[0];
    index.definition = Some("CREATE INDEX \"Mix\"\"idx\" ON \"a.b\".\"Mixed.Name\" USING btree (label); -- trailing comment".into());
    index.tablespace = Some("t é".into());
    let sql = object_script::generate(&schema, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded).unwrap();
    assert!(sql.contains("(label)\nTABLESPACE \"t é\"\n; -- trailing comment"), "{sql}");
}

#[test]
fn postgres_materialized_view_index_scripting_rejects_stale_or_unsafe_metadata() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::{PostgresMaterializedIndex, Schema},
    };
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let mut view = view_from_catalog("s", "v", true, true, Some("SELECT 1 AS id".into()));
    view.postgres_materialized.as_mut().unwrap().indexes.push(PostgresMaterializedIndex {
        name: "idx".into(), definition: Some("CREATE INDEX idx ON s.v USING btree (id)".into()),
        comment: None,
        tablespace: None, valid: true, ready: true, live: true,
    });
    schema.views.push(view);
    let script = |schema: &Schema| object_script::generate(schema, crate::system(Dbms::PostgreSql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded);
    assert!(script(&schema).is_ok());
    let mut changed = schema.clone();
    changed.views[0].definition = Some("CREATE MATERIALIZED VIEW s.v AS SELECT 2 AS id".into());
    assert!(script(&changed).unwrap_err().contains("changed since import"));
    changed = schema.clone();
    changed.views[0].schema_name = Some("other".into());
    assert!(script(&changed).is_err());
    for field in 0..3 {
        changed = schema.clone();
        let index = &mut changed.views[0].postgres_materialized.as_mut().unwrap().indexes[0];
        match field { 0 => index.valid = false, 1 => index.ready = false, _ => index.live = false }
        assert!(script(&changed).unwrap_err().contains("invalid, not ready, or being dropped"));
    }
    for sql in [
        "CREATE INDEX idx ON s.other USING btree (id)",
        "CREATE INDEX wrong ON s.v USING btree (id)",
        "CREATE INDEX idx ON s.v USING btree (id); DROP TABLE s.v",
        "CREATE INDEX idx ON s.v USING btree (id) TABLESPACE other",
        "CREATE INDEX idx ON s.v USING btree (id",
    ] {
        changed = schema.clone();
        changed.views[0].postgres_materialized.as_mut().unwrap().indexes[0].definition = Some(sql.into());
        assert!(script(&changed).is_err(), "{sql}");
    }
    changed = schema.clone();
    changed.views[0].postgres_materialized.as_mut().unwrap().indexes[0].definition = None;
    assert!(script(&changed).unwrap_err().contains("unavailable"));
}

#[test]
fn postgres_materialized_view_index_catalog_association_uses_oid() {
    use er_diagrams::test_support::diagram::models::PostgresMaterializedIndex;
    use std::collections::HashMap;
    let mut views = vec![
        view_from_catalog("a.b", "c", true, true, Some("SELECT 1".into())),
        view_from_catalog("a", "b.c", true, true, Some("SELECT 2".into())),
        view_from_catalog("a", "v", false, true, Some("SELECT 3".into())),
    ];
    let ids = HashMap::from([(10, 0), (11, 1), (12, 2)]);
    let index = PostgresMaterializedIndex {
        name: "idx".into(), definition: Some("CREATE INDEX idx ON a.\"b.c\" USING btree (id)".into()),
        comment: None,
        tablespace: None, valid: true, ready: true, live: true,
    };
    attach_materialized_view_index(&mut views, &ids, 11, index.clone()).unwrap();
    assert!(views[0].postgres_materialized.as_ref().unwrap().indexes.is_empty());
    assert_eq!(views[1].postgres_materialized.as_ref().unwrap().indexes[0].name, "idx");
    assert!(attach_materialized_view_index(&mut views, &ids, 12, index.clone()).is_err());
    assert!(attach_materialized_view_index(&mut views, &ids, 13, index).is_err());
}

#[test]
fn postgres_materialized_view_population_is_persisted_and_scripted() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::Schema,
    };
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.views = vec![
        view_from_catalog("odd.schema", "filled", true, true, Some("SELECT 1 AS id;".into())),
        view_from_catalog("odd.schema", "empty", true, false, Some("SELECT 2 AS id;".into())),
        view_from_catalog("odd.schema", "normal", false, false, Some("SELECT 3 AS id;".into())),
    ];
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert_eq!(restored.views[0].definition.as_deref(), Some("CREATE MATERIALIZED VIEW \"odd.schema\".filled AS\nSELECT 1 AS id"));
    assert_eq!(restored.views[1].definition.as_deref(), Some("CREATE MATERIALIZED VIEW \"odd.schema\".empty AS\nSELECT 2 AS id\nWITH NO DATA"));
    assert!(!restored.views[2].definition.as_deref().unwrap().contains("WITH NO DATA"));
    let system = crate::system(Dbms::PostgreSql);
    let sql = object_script::generate(&restored, system, &ObjectScript::Views, IdentifierQuoting::WhenNeeded).unwrap();
    assert!(sql.contains("SELECT 2 AS id\nWITH NO DATA;"), "{sql}");
    for view in &restored.views {
        let query = er_diagrams::test_support::editor::view_diagram::parse_view_query(
            view.definition.as_deref().unwrap(), system
        ).unwrap();
        assert!(query.to_string().contains("SELECT"));
    }
}

#[test]
fn postgres_materialized_view_population_dependencies_are_checked_transitively() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::Schema,
    };
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.views = vec![
        view_from_catalog("s", "result", true, true, Some("SELECT * FROM s.middle".into())),
        view_from_catalog("s", "middle", false, true, Some("SELECT * FROM s.empty".into())),
        view_from_catalog("s", "empty", true, false, Some("SELECT 1 AS id".into())),
    ];
    let system = crate::system(Dbms::PostgreSql);
    let script = |schema: &Schema| object_script::generate(schema, system, &ObjectScript::Views, IdentifierQuoting::WhenNeeded);
    assert!(script(&schema).unwrap_err().contains("depends on an unpopulated materialized view"));
    schema.views[0].definition.as_mut().unwrap().push_str("\nWITH NO DATA");
    let sql = script(&schema).unwrap();
    assert!(sql.find("CREATE MATERIALIZED VIEW s.empty").unwrap() < sql.find("CREATE VIEW s.middle").unwrap());
    assert!(sql.find("CREATE VIEW s.middle").unwrap() < sql.find("CREATE MATERIALIZED VIEW s.result").unwrap());
    schema.views[2].definition.as_mut().unwrap().push_str(" WITH DATA");
    assert!(script(&schema).is_err());
    schema.views[2].definition = Some("CREATE MATERIALIZED VIEW s.empty AS SELECT 1 AS id WITH DATA".into());
    schema.views[0].definition = Some("CREATE MATERIALIZED VIEW s.result AS SELECT * FROM s.middle WITH DATA".into());
    assert!(script(&schema).is_ok());
}

#[test]
fn postgres_population_clause_parsing_rejects_invalid_or_multiple_statements() {
    use er_diagrams::test_support::diagram::models::ViewIdentity;
    let system = crate::system(Dbms::PostgreSql);
    let identity = ViewIdentity { schema_name: Some("s".into()), name: "v".into() };
    let validate = |sql| er_diagrams::test_support::editor::view_diagram::validate_view_identity(sql, &identity, system);
    assert!(validate("CREATE MATERIALIZED VIEW s.v AS SELECT 'WITH NO DATA' AS x WITH /* state */ NO DATA;").is_ok());
    assert!(validate("CREATE MATERIALIZED VIEW s.v AS SELECT 1 WITH DATA;").is_ok());
    let quoted = ViewIdentity { schema_name: Some("s\"é".into()), name: "v\"é".into() };
    assert!(er_diagrams::test_support::editor::view_diagram::validate_view_identity(
        "CREATE MATERIALIZED VIEW \"s\"\"é\".\"v\"\"é\" AS SELECT 'it''s é' AS \"x\"\"y\" WITH NO DATA;", &quoted, system
    ).is_ok());
    assert!(validate("CREATE VIEW s.v AS SELECT 1 WITH NO DATA").is_err());
    assert!(validate("CREATE MATERIALIZED VIEW s.v AS SELECT 1 WITH NO DATA; SELECT 2").is_err());
    assert!(validate("CREATE MATERIALIZED VIEW s.other AS SELECT 1 WITH NO DATA").is_err());
    let parse = |sql| er_diagrams::test_support::editor::view_diagram::parse_view_query(sql, system);
    assert!(parse("CREATE VIEW s.v AS SELECT 1 WITH NO DATA").is_err());
    assert!(parse("SELECT 1 WITH NO DATA").is_err());
    assert!(parse("CREATE MATERIALIZED VIEW s.v AS SELECT 1 WITH NO DATA; SELECT 2").is_err());
}

#[test]
fn catalog_table_identity_survives_preview_and_physical_snapshot() {
    use er_diagrams::test_support::{
        editor::explorer::physical_schema,
        import::{ImportPreview, csv::InferredColumn, json::JsonColumn},
    };

    let mut first = table_from_catalog("a.b", "c");
    let mut second = table_from_catalog("a", "b.c");
    for table in [&mut first, &mut second] {
        table.columns.push(InferredColumn {
            name: "id".into(),
            data_type: "INTEGER".into(),
            length: None,
            nullable: false,
            primary_key: true,
            json: JsonColumn::default(),
        });
    }
    let preview = ImportPreview { database_properties: None,
        case_sensitive_names: true,
        tables: vec![first, second],
        native_types: vec![vec!["integer".into()], vec!["integer".into()]],
        selected: vec![true, true],
        warnings: vec![],
        views: vec![],
        sequences: vec![],
        synonyms: vec![],
        catalog: Default::default(),
        procedures: vec![],
        functions: vec![],
        table_definitions: vec![],
        links: vec![],
        layout: Default::default(),
    };
    let snapshot = physical_schema(&preview).unwrap();
    assert_eq!(snapshot.tables[0].schema_name.as_deref(), Some("a.b"));
    assert_eq!(snapshot.tables[0].name, "c");
    assert_eq!(snapshot.tables[1].schema_name.as_deref(), Some("a"));
    assert_eq!(snapshot.tables[1].name, "b.c");
    let saved: er_diagrams::test_support::diagram::models::Schema =
        serde_json::from_str(&serde_json::to_string(&snapshot).unwrap()).unwrap();
    let sql = er_diagrams::test_support::ddl::script_tables(
        &saved,
        er_diagrams::test_support::dbms::Registry::builtin().get(Dbms::PostgreSql),
        er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(sql.contains("CREATE TABLE \"a.b\".c ("), "{sql}");
    assert!(sql.contains("CREATE TABLE a.\"b.c\" ("), "{sql}");
}

#[test]
fn postgres_catalog_views_keep_names_and_script_in_dependency_order() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::Schema,
    };
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.views = vec![
        view_from_catalog("a.b", "nested", false, true, Some("SELECT * FROM \"a.b\".c".into())),
        view_from_catalog("a", "b.c", true, true, Some("SELECT 2 AS id".into())),
        view_from_catalog("a.b", "c", false, true, Some("SELECT 1 AS id".into())),
        view_from_catalog("quote\"schema", "view\"name", false, true, Some("SELECT 3 AS id".into())),
    ];
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert_eq!(restored.views[0].schema_name.as_deref(), Some("a.b"));
    assert_eq!(restored.views[1].name, "b.c");
    let system = crate::system(Dbms::PostgreSql);
    let text = object_script::generate(&restored, system, &ObjectScript::Views, IdentifierQuoting::WhenNeeded).unwrap();
    let base = text.find("CREATE VIEW \"a.b\".c AS").unwrap();
    let nested = text.find("CREATE VIEW \"a.b\".nested AS").unwrap();
    assert!(base < nested, "{text}");
    assert!(text.contains("CREATE MATERIALIZED VIEW a.\"b.c\" AS"), "{text}");
    assert!(text.contains("CREATE VIEW \"quote\"\"schema\".\"view\"\"name\" AS"), "{text}");
    assert!(er_diagrams::test_support::ddl::generate(&restored, system, IdentifierQuoting::WhenNeeded).is_ok());

    let mut changed = restored.clone();
    changed.views[0].name = "renamed".into();
    assert!(object_script::generate(&changed, system, &ObjectScript::Views, IdentifierQuoting::WhenNeeded).unwrap_err().contains("not the modeled"));
    changed = restored.clone();
    changed.views[0].definition = None;
    assert!(object_script::generate(&changed, system, &ObjectScript::Views, IdentifierQuoting::WhenNeeded).unwrap_err().contains("unavailable"));
    changed = restored.clone();
    changed.views[2].definition = Some("CREATE VIEW \"a.b\".c AS SELECT * FROM \"a.b\".nested".into());
    assert!(object_script::generate(&changed, system, &ObjectScript::Views, IdentifierQuoting::WhenNeeded).unwrap_err().contains("circular"));
}

#[test]
fn postgres_view_order_handles_search_path_and_identifier_folding_safely() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::{DatabaseView, Schema},
    };
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.views = vec![
        view_from_catalog("s", "dependent", false, true, Some("SELECT * FROM BASE".into())),
        view_from_catalog("s", "base", false, true, Some("SELECT 1 AS id".into())),
        view_from_catalog("s", "Base", false, true, Some("SELECT 2 AS id".into())),
    ];
    let system = crate::system(Dbms::PostgreSql);
    let text = object_script::generate(&schema, system, &ObjectScript::Views, IdentifierQuoting::WhenNeeded).unwrap();
    assert!(text.find("CREATE VIEW s.base").unwrap() < text.find("CREATE VIEW s.dependent").unwrap(), "{text}");
    schema.views[0].definition = Some("CREATE VIEW s.dependent AS WITH base AS (SELECT 1) SELECT * FROM base".into());
    assert!(object_script::generate(&schema, system, &ObjectScript::Views, IdentifierQuoting::WhenNeeded).unwrap_err().contains("shadow"));
    schema.views[0].definition = Some("CREATE VIEW s.dependent AS SELECT * FROM s.base".into());
    schema.views.push(DatabaseView { schema_name: None, name: "base".into(), definition: Some("CREATE VIEW base AS SELECT 1".into()), postgres_materialized: None, sql_server: None, triggers: vec![] });
    assert!(object_script::generate(&schema, system, &ObjectScript::Views, IdentifierQuoting::WhenNeeded).unwrap_err().contains("search-path"));
}

#[test]
fn postgres_view_declarations_preserve_quoted_identifier_case_and_are_single_statements() {
    use er_diagrams::test_support::diagram::models::ViewIdentity;
    let system = crate::system(Dbms::PostgreSql);
    let identity = ViewIdentity { schema_name: Some("Mixed.Schema".into()), name: "View.Name".into() };
    let validate = |sql| er_diagrams::test_support::editor::view_diagram::validate_view_identity(sql, &identity, system);
    assert!(validate("CREATE OR REPLACE VIEW \"Mixed.Schema\".\"View.Name\" AS SELECT 1").is_ok());
    assert!(validate("CREATE MATERIALIZED VIEW \"Mixed.Schema\".\"View.Name\" AS SELECT 1").is_ok());
    assert!(validate("CREATE VIEW \"Mixed.Schema\".\"view.name\" AS SELECT 1").is_err());
    assert!(validate("CREATE VIEW \"Mixed.Schema\".\"View.Name\" AS SELECT 1; SELECT 2").is_err());
    assert!(validate("CREATE VIEW \"View.Name\" AS SELECT 1").is_err());
}

#[test]
fn connection_settings_are_validated_and_mapped() {
    let mut profile = Profile::default();
    profile.dbms = Dbms::PostgreSql;
    profile.host = "localhost".into();
    profile.port = "5432".into();
    profile.database = "pagila".into();
    profile.username = "postgres".into();
    profile.windows_auth = false;
    profile.ssl_mode = PgSslMode::Require;
    let settings = config(&profile).unwrap();
    assert_eq!(settings.get_dbname(), Some("pagila"));
    assert_eq!(settings.get_ports(), &[5432]);
    assert_eq!(
        settings.get_ssl_mode(),
        tokio_postgres::config::SslMode::Require
    );
    profile.ssl_mode = PgSslMode::Disable;
    assert_eq!(
        config_ssl(&profile),
        tokio_postgres::config::SslMode::Disable
    );
    profile.port = "0".into();
    assert!(config(&profile).is_err());
    profile.port = "abc".into();
    assert!(config(&profile).is_err());
    profile.port = "5432".into();
    profile.username.clear();
    assert!(config(&profile).is_err());
    profile.username = "postgres".into();
    profile.database.clear();
    assert!(config(&profile).is_err());
}

fn config_ssl(profile: &Profile) -> tokio_postgres::config::SslMode {
    config(profile).unwrap().get_ssl_mode()
}
