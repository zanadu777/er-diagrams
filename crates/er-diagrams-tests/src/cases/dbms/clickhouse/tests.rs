use er_diagrams::test_support::{
    dbms,
    ddl::identifier_quoting::IdentifierQuoting,
    diagram::models::{DatabaseSource, Dbms, PgSslMode},
    vault::Profile,
};

#[test]
fn clickhouse_http_discovery_import_query_and_scripts() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let worker = std::thread::spawn(move || {
        for _ in 0..5 {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            let (header_end, length) = loop {
                let mut buf = [0; 4096];
                let count = stream.read(&mut buf).unwrap();
                assert!(count > 0);
                request.extend_from_slice(&buf[..count]);
                if let Some(pos) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                    let header = String::from_utf8_lossy(&request[..pos]);
                    let len = header
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap())
                        })
                        .unwrap();
                    break (pos + 4, len);
                }
            };
            while request.len() < header_end + length {
                let mut buf = [0; 4096];
                let count = stream.read(&mut buf).unwrap();
                assert!(count > 0);
                request.extend_from_slice(&buf[..count]);
            }
            let header = std::str::from_utf8(&request[..header_end]).unwrap();
            let request_line = header.lines().next().unwrap();
            assert!(request_line.contains("wait_end_of_query=1"));
            assert!(
                header
                    .to_ascii_lowercase()
                    .contains("authorization: basic ")
            );
            let sql = std::str::from_utf8(&request[header_end..header_end + length]).unwrap();
            assert_eq!(
                request_line.contains("database=analytics"),
                !sql.contains("system.databases")
            );
            let body = if sql.contains("system.databases") {
                r#"{"data":[{"name":"analytics"},{"name":"system"}]}"#
            } else if sql.contains("system.tables") {
                r#"{"data":[{"name":"events","engine":"MergeTree","create_table_query":"CREATE TABLE analytics.events (id UInt64, name Nullable(String)) ENGINE = MergeTree ORDER BY id"},{"name":"events_view","engine":"View","create_table_query":"CREATE VIEW analytics.events_view AS SELECT id FROM analytics.events"}]}"#
            } else if sql.contains("system.columns") {
                r#"{"data":[{"table":"events","name":"id","type":"UInt64"},{"table":"events","name":"name","type":"Nullable(String)"}]}"#
            } else if sql.contains("JSONCompact") {
                r#"{"meta":[{"name":"n"},{"name":"n"}],"data":[["1","2"]]}"#
            } else {
                "1\n"
            };
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        }
    });
    let registry = dbms::Registry::builtin();
    let system = registry.get(Dbms::ClickHouse);
    let mut profile = Profile::default();
    profile.dbms = Dbms::ClickHouse;
    profile.name = "test".into();
    profile.host = "127.0.0.1".into();
    profile.port = port.to_string();
    profile.database = "analytics".into();
    profile.username = "test".into();
    profile.password = "secret".into();
    profile.windows_auth = false;
    profile.ssl_mode = PgSslMode::Disable;
    let source = DatabaseSource::from_profile(&profile);
    assert_eq!(source.dbms(), Dbms::ClickHouse);
    assert!(!source.connection_profile().unwrap().windows_auth);
    assert_eq!(
        system.list_databases(&profile).unwrap(),
        ["analytics", "system"]
    );
    let preview = system.import(&source, Some(&profile)).unwrap();
    assert_eq!(preview.tables.len(), 1);
    assert_eq!(preview.views.len(), 1);
    assert!(preview.links.is_empty());
    assert!(preview.tables[0].columns.iter().all(|c| !c.primary_key));
    assert!(preview.tables[0].columns[1].nullable);
    assert_eq!(preview.native_types[0], ["UInt64", "Nullable(String)"]);
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let script = system
        .script_tables(&schema, None, IdentifierQuoting::WhenNeeded)
        .unwrap();
    assert!(script.contains("ENGINE = MergeTree ORDER BY id"));
    let mut changed = schema.clone();
    changed.tables[0].columns[0].name.push_str("_changed");
    assert!(
        system
            .script_tables(&changed, None, IdentifierQuoting::WhenNeeded)
            .is_err()
    );
    let mut backend = system.query_backend(&source, Some(profile)).unwrap();
    backend.connect().unwrap();
    let result = backend.execute("SELECT 1 AS n, 2 AS n");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows[0], ["1", "2"]);
    backend.close();
    worker.join().unwrap();
}
#[test]
fn clickhouse_http_errors_are_reported_and_passwords_redacted() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let worker = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let mut buffer = [0; 4096];
        assert!(stream.read(&mut buffer).unwrap() > 0);
        let body = "Query failed; test-password must not be exposed";
        write!(stream, "HTTP/1.1 500 Internal Server Error\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
    });
    let mut profile = Profile::default();
    profile.host = "127.0.0.1".into();
    profile.port = port.to_string();
    profile.username = "test".into();
    profile.password = "test-password".into();
    profile.ssl_mode = PgSslMode::Disable;
    let error = dbms::clickhouse::transport::execute_for_test(&profile, "SELECT 1").unwrap_err();
    assert!(error.contains("500"));
    assert!(error.contains("Query failed"));
    assert!(error.contains("[redacted]"));
    assert!(!error.contains("test-password"));
    worker.join().unwrap();
}
#[test]
fn clickhouse_connection_toml_and_tls_defaults() {
    use er_diagrams::test_support::editor::{connection_file, server::ServerState};
    let system = dbms::Registry::builtin();
    let mut state = ServerState::default();
    state.set_dbms(system.get(Dbms::ClickHouse));
    assert_eq!(state.profile.port, "8123");
    assert_eq!(state.profile.ssl_mode, PgSslMode::Require);
    assert!(!state.profile.windows_auth);
    let text = "[[server]]\nname='Asgard'\ntype='ClickHouse'\nhost='192.168.1.248'\nport=8123\nauthentication='password'\nusername='default'\npassword='test'\nssl_mode='disable'\n";
    let profiles = connection_file::parse(text).unwrap();
    assert_eq!(profiles[0].dbms, Dbms::ClickHouse);
    assert_eq!(profiles[0].ssl_mode, PgSslMode::Disable);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("servers.toml");
    connection_file::export(&profiles, &path).unwrap();
    let restored = connection_file::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert!(connection_file::same_profile(&profiles[0], &restored[0]));
    assert!(connection_file::parse(&text.replace("disable", "prefer")).is_err());
}
#[test]
fn clickhouse_types_preserve_nested_nullability_and_validate_declarations() {
    use er_diagrams::test_support::dbms::clickhouse::{dialect, import::metadata};
    use er_diagrams::test_support::diagram::Column;
    for (native, logical, nullable) in [
        ("UInt64", "INTEGER", false),
        ("Nullable(Int32)", "INTEGER", true),
        ("LowCardinality(Nullable(String))", "TEXT", true),
        ("Nullable(LowCardinality(String))", "TEXT", true),
        ("Array(Nullable(Int32))", "TEXT", false),
        ("Decimal(18, 2)", "DECIMAL", false),
        ("DateTime64(3)", "DATETIME", false),
    ] {
        assert_eq!(metadata::logical_type(native), logical, "{native}");
        assert_eq!(metadata::nullable(native), nullable, "{native}");
    }
    let mut column = Column {
        id: 1,
        name: "value".into(),
        data_type: "UInt64".into(),
        length: None,
        primary_key: false,
        nullable: false,
    };
    for native in ["UInt64", "String", "Nullable(String)", "Decimal(18, 2)"] {
        column.data_type = native.into();
        assert!(dialect::type_declaration(&column).is_ok(), "{native}");
    }
    for invalid in [
        "UInt64; DROP TABLE data",
        "UInt64 DEFAULT 1",
        "UInt64 /* comment */",
    ] {
        column.data_type = invalid.into();
        assert!(dialect::type_declaration(&column).is_err(), "{invalid}");
    }
}
