use er_diagrams::test_support::{
    dbms::{self, Dialect, query::QueryBackend},
    ddl::identifier_quoting::IdentifierQuoting,
    diagram::models::{DatabaseSource, Dbms, PgSslMode},
    vault::Profile,
};

#[test]
fn address_cache_uses_last_successful_ip_only_when_resolution_fails() {
    use er_diagrams::test_support::dbms::address_cache;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("addresses.json");
    let host = "missing-host.invalid";
    let missing = address_cache::resolve_for_test(&path, host, 3306).unwrap_err();
    assert!(missing.contains("No previously successful address"));
    let ip = "127.0.0.1".parse().unwrap();
    address_cache::remember_at(&path, host, 3306, ip).unwrap();
    assert_eq!(
        address_cache::get_at(&path, "MISSING-HOST.INVALID", 3306).unwrap(),
        Some(ip)
    );
    assert_eq!(address_cache::get_at(&path, host, 3307).unwrap(), None);
    let (addresses, cached) = address_cache::resolve_for_test(&path, host, 3306).unwrap();
    assert_eq!(addresses, vec![ip]);
    assert!(cached);
    address_cache::remember_at(&path, "localhost", 3306, "192.0.2.1".parse().unwrap()).unwrap();
    let (addresses, cached) = address_cache::resolve_for_test(&path, "localhost", 3306).unwrap();
    assert!(!cached);
    assert!(!addresses.contains(&"192.0.2.1".parse().unwrap()));
    assert!(
        address_cache::failed(host, 3306, true, "connection refused")
            .contains("last successful IP address also failed")
    );
}
#[test]
fn mysql_family_registry_and_source_round_trip() {
    let registry = dbms::Registry::builtin();
    for dbms in [Dbms::MySql, Dbms::MariaDb] {
        let system = registry.get(dbms);
        assert_eq!(system.dbms(), dbms);
        assert_eq!(system.quote_identifier("a`b"), "`a``b`");
        let mut profile = Profile::default();
        profile.dbms = dbms;
        profile.database = "example".into();
        profile.host = "host".into();
        profile.port = "3306".into();
        profile.ssl_mode = PgSslMode::Require;
        let source = DatabaseSource::from_profile(&profile);
        assert_eq!(source.dbms(), dbms);
        let restored = source.connection_profile().unwrap();
        assert_eq!(restored.dbms, dbms);
        assert_eq!(restored.database, "example");
        assert_eq!(restored.ssl_mode, PgSslMode::Require);
    }
}
#[test]
fn mysql_native_types_do_not_accept_clauses() {
    let mut column = er_diagrams::test_support::diagram::Column {
        id: 1,
        name: "value".into(),
        data_type: String::new(),
        length: None,
        primary_key: false,
        nullable: true,
    };
    for name in [
        "int unsigned",
        "varchar(30)",
        "enum('M','F')",
        "decimal(10,2)",
    ] {
        column.data_type = name.into();
        assert!(
            dbms::mysql::MySql.type_declaration(&column).is_ok(),
            "{name}"
        );
    }
    for name in ["int; DROP TABLE t", "int NOT NULL", "int /* comment */"] {
        column.data_type = name.into();
        assert!(
            dbms::mysql::MySql.type_declaration(&column).is_err(),
            "{name}"
        );
    }
}
#[test]
#[ignore = "requires the sample servers and MYSQL_TEST_PASSWORD and MARIADB_TEST_PASSWORD"]
fn live_import_and_query_sample_databases() {
    let host = std::env::var("MYSQL_TEST_HOST").unwrap_or_else(|_| "127.0.0.1".into());
    for (dbms, port_var, default_port, database, password, expected_tables, expected_views) in [
        (
            Dbms::MySql,
            "MYSQL_TEST_PORT",
            "3306",
            "sakila",
            "MYSQL_TEST_PASSWORD",
            16,
            7,
        ),
        (
            Dbms::MariaDb,
            "MARIADB_TEST_PORT",
            "3307",
            "employees",
            "MARIADB_TEST_PASSWORD",
            6,
            2,
        ),
    ] {
        let mut profile = Profile::default();
        profile.dbms = dbms;
        profile.host = host.clone();
        profile.port = std::env::var(port_var).unwrap_or_else(|_| default_port.into());
        profile.database = database.into();
        profile.username = "root".into();
        profile.password = std::env::var(password).expect("missing test password");
        profile.ssl_mode = PgSslMode::Require;
        profile.trust_server_certificate = true;
        let system = dbms::Registry::builtin();
        let mut discovery_profile = profile.clone();
        discovery_profile.database.clear();
        let databases = system
            .get(dbms)
            .list_databases(&discovery_profile)
            .expect("database discovery");
        assert!(databases.iter().any(|name| name == database));
        discovery_profile.database = "nonexistent_discovery_database".into();
        let databases = system
            .get(dbms)
            .list_databases(&discovery_profile)
            .expect("discovery ignores selected database");
        assert!(databases.iter().any(|name| name == database));
        let preview = dbms::mysql::import::import(&profile, dbms).expect("import");
        assert_eq!(preview.tables.len(), expected_tables);
        assert_eq!(preview.views.len(), expected_views);
        assert!(!preview.links.is_empty());
        assert!(
            preview
                .table_definitions
                .iter()
                .all(|d| d.definition.is_some())
        );
        assert!(
            preview
                .table_definitions
                .iter()
                .any(|d| !d.indexes.is_empty())
        );
        assert!(preview.views.iter().all(|view| {
            view.definition
                .as_deref()
                .is_some_and(|sql| sql.contains("VIEW"))
        }));
        preview.plan().expect("import plan");
        let mut schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview)
            .expect("physical schema");
        let invalid = schema
            .tables
            .iter()
            .flat_map(|table| {
                table.columns.iter().filter_map(|column| {
                    system
                        .get(dbms)
                        .type_declaration(column)
                        .err()
                        .map(|error| {
                            format!(
                                "{}.{} {}: {error}",
                                table.name, column.name, column.data_type
                            )
                        })
                })
            })
            .collect::<Vec<_>>();
        assert!(invalid.is_empty(), "Invalid imported types: {invalid:?}");
        let selected = schema.tables[0].id;
        let sql = system
            .get(dbms)
            .script_tables(&schema, Some(selected), IdentifierQuoting::WhenNeeded)
            .expect("script imported table");
        assert_eq!(sql.matches("CREATE TABLE").count(), 1);
        schema.tables[0].columns[0].name.push_str("_changed");
        assert!(
            system
                .get(dbms)
                .script_tables(&schema, Some(selected), IdentifierQuoting::WhenNeeded)
                .is_err()
        );
        let mut backend = dbms::mysql::query::MySqlBackend::new(profile, dbms);
        backend.connect().expect("query connection");
        let result = backend.execute("SELECT 1 AS one; SELECT 2 AS two");
        assert!(!result.failed, "{}", result.message);
        assert_eq!(result.sets.len(), 2);
        assert_eq!(result.sets[0].rows[0][0], "1");
        assert_eq!(result.sets[1].rows[0][0], "2");
        let empty = backend.execute("SELECT 1 AS one WHERE 1=0; SELECT 2 AS two");
        assert!(!empty.failed, "{}", empty.message);
        assert_eq!(empty.sets.len(), 2);
        assert!(empty.sets[0].rows.is_empty());
        assert_eq!(empty.sets[1].rows[0][0], "2");
    }
}
