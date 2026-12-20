use er_diagrams::test_support::{
    dbms::Registry,
    diagram::models::{DatabaseSource, Dbms},
    editor::connection_file,
    vault::Profile,
};
use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::Duration,
};

fn profile() -> Profile {
    let mut profile = Profile::default();
    profile.dbms = Dbms::SurrealDb;
    profile.name = "surreal fixture".into();
    profile.host = "http://127.0.0.1:28761".into();
    profile.port = "8000".into();
    profile.namespace = "fixture".into();
    profile.database = "catalog".into();
    profile.username = "probe".into();
    profile.password = "fixture-only-password".into();
    profile.windows_auth = false;
    profile
}

#[test]
fn surrealdb_profile_security_and_connection_file_roundtrip() {
    let profile = profile();
    er_diagrams::test_support::dbms::surrealdb::validate_profile(&profile).unwrap();
    let source = DatabaseSource::from_profile(&profile);
    let serialized = serde_json::to_string(&source).unwrap();
    assert!(serialized.contains("fixture"));
    assert!(!serialized.contains("fixture-only-password"));
    assert_eq!(
        serde_json::from_str::<DatabaseSource>(&serialized).unwrap(),
        source
    );
    assert_eq!(source.connection_profile().unwrap().namespace, "fixture");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("connections.toml");
    connection_file::export(&[profile.clone()], &path).unwrap();
    let contents = std::fs::read_to_string(&path).unwrap();
    let restored = connection_file::parse(&contents).unwrap();
    assert!(connection_file::same_profile(&profile, &restored[0]));
    let mut legacy = serde_json::to_value(&profile).unwrap();
    legacy.as_object_mut().unwrap().remove("namespace");
    let restored_legacy: Profile = serde_json::from_value(legacy).unwrap();
    assert!(restored_legacy.namespace.is_empty());
    for url in [
        "http://example.com",
        "https://user:password@example.com",
        "https://example.com/path",
        "https://example.com/?token=secret",
    ] {
        let mut bad = profile.clone();
        bad.host = url.into();
        assert!(er_diagrams::test_support::dbms::surrealdb::validate_profile(&bad).is_err());
        assert!(connection_file::export(&[bad], &path).is_err());
    }
}

#[test]
fn surrealdb_connection_import_does_not_mix_namespaces() {
    let mut old = profile();
    old.databases = vec!["old-history".into()];
    let mut incoming = old.clone();
    incoming.namespace = "other".into();
    incoming.database = "new-catalog".into();
    let result = connection_file::prepare_import(vec![old.clone()], vec![incoming], |profile| {
        assert_eq!(profile.namespace, "other");
        Ok(vec!["new-catalog".into()])
    });
    assert!(result.changed);
    assert_eq!(result.updated[0].namespace, "other");
    assert!(result.updated[0].databases.is_empty());

    let mut wrong = old;
    wrong.dbms = Dbms::PostgreSql;
    assert!(er_diagrams::test_support::dbms::surrealdb::validate_profile(&wrong).is_err());
}

fn fixture(responses: Vec<String>) -> (Profile, thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut profile = profile();
    profile.host = format!("http://{}", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        let mut requests = Vec::new();
        for response in responses {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut data = Vec::new();
            let mut buf = [0; 4096];
            let (end, length) = loop {
                let count = stream.read(&mut buf).unwrap();
                assert!(count > 0);
                data.extend_from_slice(&buf[..count]);
                if let Some(pos) = data.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                    let end = pos + 4;
                    let headers = String::from_utf8_lossy(&data[..end]).to_lowercase();
                    assert!(headers.contains("surreal-ns: fixture\r\n"));
                    assert!(headers.contains("surreal-db: catalog\r\n"));
                    assert!(headers.contains("authorization: basic "));
                    let length = headers
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length:"))
                        .unwrap()
                        .trim()
                        .parse::<usize>()
                        .unwrap();
                    break (end, length);
                }
            };
            while data.len() < end + length {
                let count = stream.read(&mut buf).unwrap();
                assert!(count > 0);
                data.extend_from_slice(&buf[..count]);
            }
            requests.push(String::from_utf8(data[end..end + length].to_vec()).unwrap());
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                response.len()
            );
            stream.write_all(header.as_bytes()).unwrap();
            if let Err(error) = stream.write_all(response.as_bytes()) {
                assert!(matches!(
                    error.kind(),
                    std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset
                ));
            }
        }
        requests
    });
    (profile, handle)
}

#[test]
fn surrealdb_fixture_imports_declared_fields_and_views() {
    let (profile, server) = fixture(vec![
        r#"[{"status":"OK","result":{"tables":[{"name":"person","view":null},{"name":"summary","view":{}}]}}]"#.into(),
        r#"[{"status":"OK","result":{"fields":[{"name":"name","kind":"string"},{"name":"friend","kind":"record<person>"},{"name":"nested.part","kind":"int"}]}}]"#.into(),
        r#"[{"status":"OK","result":{"tables":{"person":"DEFINE TABLE person SCHEMAFULL","summary":"DEFINE TABLE summary AS SELECT name FROM person"}}}]"#.into(),
    ]);
    let source = DatabaseSource::from_profile(&profile);
    let preview = Registry::builtin()
        .read_source(&source, Some(&profile))
        .unwrap();
    assert_eq!(preview.tables.len(), 1);
    assert_eq!(preview.tables[0].columns.len(), 2);
    assert_eq!(preview.views[0].name, "summary");
    assert_eq!(
        preview.views[0].definition.as_deref(),
        Some("DEFINE TABLE summary AS SELECT name FROM person")
    );
    assert!(preview.links.is_empty());
    assert!(preview.require_complete().is_err());
    assert!(
        preview
            .warnings
            .iter()
            .any(|warning| warning.contains("nested.part"))
    );
    assert_eq!(
        server.join().unwrap(),
        [
            "INFO FOR DB STRUCTURE;",
            "INFO FOR TABLE `person` STRUCTURE;",
            "INFO FOR DB;"
        ]
    );
}

#[test]
fn surrealdb_imports_quoted_table_names_without_allowing_statement_injection() {
    let names = [
        "order items",
        "order-items",
        "caf\u{e9}",
        "person`; DELETE person; --",
        "back\\slash",
        "line\nbreak",
        " trailing ",
    ];
    let tables: Vec<_> = names
        .iter()
        .map(|name| serde_json::json!({"name": name, "view": null}))
        .collect();
    let (profile, server) = fixture(vec![
        serde_json::json!([{"status": "OK", "result": {"tables": tables}}]).to_string(),
        r#"[{"status":"OK","result":{"fields":[{"name":"amount","kind":"int"}]}}]"#.into(),
        r#"[{"status":"OK","result":{"fields":[{"name":"amount","kind":"int"}]}}]"#.into(),
        r#"[{"status":"OK","result":{"fields":[{"name":"amount","kind":"int"}]}}]"#.into(),
    ]);
    let preview = Registry::builtin()
        .read_source(&DatabaseSource::from_profile(&profile), Some(&profile))
        .unwrap();
    assert_eq!(
        preview
            .tables
            .iter()
            .map(|table| table.name.as_str())
            .collect::<Vec<_>>(),
        &names[..3]
    );
    assert_eq!(
        preview
            .warnings
            .iter()
            .filter(|warning| warning.contains("cannot be safely quoted"))
            .count(),
        4
    );
    preview.plan().unwrap();
    assert!(preview.require_complete().is_err());
    assert_eq!(
        server.join().unwrap(),
        [
            "INFO FOR DB STRUCTURE;",
            "INFO FOR TABLE `order items` STRUCTURE;",
            "INFO FOR TABLE `order-items` STRUCTURE;",
            "INFO FOR TABLE `caf\u{e9}` STRUCTURE;"
        ]
    );
}

#[test]
fn surrealdb_import_reports_missing_or_invalid_view_definitions() {
    for (definitions, expected_error) in [
        (serde_json::json!({}), false),
        (serde_json::json!({"summary": ""}), false),
        (serde_json::json!({"summary": 42}), true),
    ] {
        let (profile, server) = fixture(vec![
            r#"[{"status":"OK","result":{"tables":[{"name":"person","view":null},{"name":"summary","view":{}}]}}]"#.into(),
            r#"[{"status":"OK","result":{"fields":[]}}]"#.into(),
            serde_json::json!([{"status": "OK", "result": {"tables": definitions}}]).to_string(),
        ]);
        let result = Registry::builtin()
            .read_source(&DatabaseSource::from_profile(&profile), Some(&profile));
        if expected_error {
            assert!(result.err().unwrap().contains("Invalid definition"));
        } else {
            let preview = result.unwrap();
            assert!(preview.views[0].definition.is_none());
            assert!(
                preview
                    .warnings
                    .iter()
                    .any(|warning| warning.contains("without its definition"))
            );
            assert!(preview.require_complete().is_err());
        }
        server.join().unwrap();
    }
}

#[test]
fn surrealdb_import_maps_v4_and_optional_scalar_types() {
    let fields = [
        ("small", "u16", "INTEGER"),
        ("large", "u64", "INTEGER"),
        ("measurement", "f32", "REAL"),
        ("amount", "bigdecimal", "DECIMAL"),
        ("day", "date", "DATE"),
        ("clock", "time", "TIME"),
        ("created", "timestamp", "DATETIME"),
        ("active", "option<bool>", "BOOLEAN"),
        ("optional_day", "option<date>", "DATE"),
        ("mixed", "option<int|string>", "TEXT"),
        ("link", "record<person>", "TEXT"),
    ];
    let metadata: Vec<_> = fields
        .iter()
        .map(|(name, kind, _)| serde_json::json!({"name": name, "kind": kind}))
        .collect();
    let (profile, server) = fixture(vec![
        r#"[{"status":"OK","result":{"tables":[{"name":"person","view":null}]}}]"#.into(),
        serde_json::json!([{"status": "OK", "result": {"fields": metadata}}]).to_string(),
    ]);
    let preview = Registry::builtin()
        .read_source(&DatabaseSource::from_profile(&profile), Some(&profile))
        .unwrap();
    for (index, (_, native, logical)) in fields.iter().enumerate() {
        assert_eq!(&preview.native_types[0][index], native);
        assert_eq!(&preview.tables[0].columns[index].data_type, logical);
        assert!(preview.tables[0].columns[index].nullable);
    }
    preview.plan().unwrap();
    assert!(preview.require_complete().is_err());
    let registry = Registry::builtin();
    let dialect = registry.get(Dbms::SurrealDb);
    use er_diagrams::test_support::physical_generation::LogicalKind;
    assert_eq!(dialect.native_type(LogicalKind::Date, None, None), "date");
    assert_eq!(dialect.native_type(LogicalKind::Time, None, None), "time");
    assert_eq!(
        dialect.native_type(LogicalKind::DateTime, None, None),
        "datetime"
    );
    server.join().unwrap();
}

#[test]
fn surrealdb_fixture_rejects_bad_metadata_and_redacts_errors() {
    for (response, expected) in [
        (
            r#"[{"status":"OK","result":{"tables":{}}}]"#.to_owned(),
            "structured table metadata",
        ),
        (
            r#"[{"status":"ERR","result":"fixture-only-password rejected"}]"#.to_owned(),
            "[redacted]",
        ),
        ("x".repeat(8 * 1024 * 1024 + 1), "size limit"),
    ] {
        let (profile, server) = fixture(vec![response]);
        let source = DatabaseSource::from_profile(&profile);
        let error = Registry::builtin()
            .read_source(&source, Some(&profile))
            .err()
            .unwrap();
        assert!(error.contains(expected), "{error}");
        assert!(!error.contains(&profile.password));
        server.join().unwrap();
    }
}

#[test]
fn surrealdb_queries_execute_unmodified_and_render_schemaless_rows() {
    let (profile, server) = fixture(vec![
        r#"[{"status":"OK","result":{}}]"#.into(),
        r#"[{"status":"OK","result":[{"name":"Ada","nested":{"n":1}},{"name":null,"other":3}]}]"#
            .into(),
    ]);
    let source = DatabaseSource::from_profile(&profile);
    let registry = Registry::builtin();
    let system = registry.get(Dbms::SurrealDb);
    assert!(system.capabilities().query_tabs);
    let mut wrong = profile.clone();
    wrong.namespace = "wrong".into();
    assert!(system.query_backend(&source, Some(wrong)).is_none());
    assert!(
        system
            .row_count_backend(&source, Some(profile.clone()))
            .is_none()
    );
    let mut backend = system.query_backend(&source, Some(profile)).unwrap();
    backend.connect().unwrap();
    let result = backend.execute("select * from `person` WHERE active = true;");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].columns, ["name", "nested", "other"]);
    assert_eq!(result.sets[0].rows[0], ["Ada", r#"{"n":1}"#, "NONE"]);
    assert_eq!(result.sets[0].rows[1], ["null", "NONE", "3"]);
    backend.close();
    assert!(backend.execute("SELECT * FROM person").failed);
    assert_eq!(
        server.join().unwrap(),
        [
            "INFO FOR DB;",
            "select * from `person` WHERE active = true;"
        ]
    );
}

#[test]
fn surrealdb_queries_support_multiple_statements_and_report_partial_errors() {
    let response = r#"[{"status":"OK","result":[{"n":1}]},{"status":"ERR","result":"fixture-only-password rejected"},{"status":"OK","result":42},{"status":"OK","result":[1,{"n":2}]},{"status":"OK","result":null}]"#;
    let (profile, server) = fixture(vec![
        r#"[{"status":"OK","result":{}}]"#.into(),
        response.into(),
    ]);
    let source = DatabaseSource::from_profile(&profile);
    let registry = Registry::builtin();
    let mut backend = registry
        .get(Dbms::SurrealDb)
        .query_backend(&source, Some(profile))
        .unwrap();
    backend.connect().unwrap();
    let sql = "CREATE person:one SET n = 1; DELETE person:one; RETURN 42; RETURN [1, { n: 2 }]; RETURN NULL;";
    let result = backend.execute(sql);
    assert!(result.failed);
    assert!(result.message.contains("Statement 2: [redacted] rejected"));
    assert!(!result.message.contains("fixture-only-password"));
    assert!(
        result
            .message
            .contains("Other statements may have succeeded")
    );
    assert_eq!(result.sets.len(), 4);
    assert_eq!(result.sets[0].rows[0], ["1"]);
    assert_eq!(result.sets[1].columns, ["value"]);
    assert_eq!(result.sets[1].rows[0], ["42"]);
    assert_eq!(result.sets[2].rows, [vec!["1"], vec![r#"{"n":2}"#]]);
    assert_eq!(result.sets[3].rows[0], ["null"]);
    assert_eq!(server.join().unwrap(), ["INFO FOR DB;", sql]);
}

#[test]
fn surrealdb_queries_check_errors_after_result_set_limit() {
    let mut responses = vec![serde_json::json!({"status": "OK", "result": 1}); 101];
    responses.push(serde_json::json!({"status": "ERR", "result": "late failure"}));
    let (profile, server) = fixture(vec![
        r#"[{"status":"OK","result":{}}]"#.into(),
        serde_json::to_string(&responses).unwrap(),
    ]);
    let registry = Registry::builtin();
    let mut backend = registry
        .get(Dbms::SurrealDb)
        .query_backend(
            &DatabaseSource::from_profile(&profile),
            Some(profile.clone()),
        )
        .unwrap();
    backend.connect().unwrap();
    let result = backend.execute("RETURN 1;");
    assert!(result.failed);
    assert!(result.truncated);
    assert_eq!(result.sets.len(), 100);
    assert!(result.message.contains("Statement 102: late failure"));
    server.join().unwrap();
}

#[test]
fn surrealdb_queries_report_invalid_responses_and_possible_writes() {
    for response in [
        r#"[]"#,
        r#"[{"status":"OK"}]"#,
        r#"[{"status":"UNKNOWN","result":null}]"#,
        r#"[{"status":"ERR","result":{}}]"#,
        "invalid JSON",
    ] {
        let (profile, server) = fixture(vec![
            r#"[{"status":"OK","result":{}}]"#.into(),
            response.into(),
        ]);
        let registry = Registry::builtin();
        let mut backend = registry
            .get(Dbms::SurrealDb)
            .query_backend(
                &DatabaseSource::from_profile(&profile),
                Some(profile.clone()),
            )
            .unwrap();
        backend.connect().unwrap();
        let result = backend.execute("CREATE person;");
        assert!(result.failed);
        assert!(result.message.contains("verify"), "{}", result.message);
        server.join().unwrap();
    }
}

#[test]
fn surrealdb_query_enforces_row_limit() {
    let rows = vec![serde_json::json!({"n": 1}); 10_001];
    let response = serde_json::json!([{"status": "OK", "result": rows}]).to_string();
    let (profile, server) = fixture(vec![r#"[{"status":"OK","result":{}}]"#.into(), response]);
    let source = DatabaseSource::from_profile(&profile);
    let registry = Registry::builtin();
    let mut backend = registry
        .get(Dbms::SurrealDb)
        .query_backend(&source, Some(profile))
        .unwrap();
    backend.connect().unwrap();
    let result = backend.execute("SELECT * FROM person");
    assert!(!result.failed, "{}", result.message);
    assert!(result.truncated);
    assert_eq!(result.sets[0].rows.len(), 10_000);
    server.join().unwrap();
}

#[test]
fn surrealdb_query_rejects_excessive_columns_and_large_responses() {
    let columns = (0..513)
        .map(|index| (format!("col{index}"), serde_json::json!(1)))
        .collect::<serde_json::Map<_, _>>();
    for (response, expected) in [
        (
            serde_json::json!([{"status": "OK", "result": [columns]}]).to_string(),
            "too many columns",
        ),
        ("x".repeat(8 * 1024 * 1024 + 1), "size limit"),
    ] {
        let (profile, server) = fixture(vec![r#"[{"status":"OK","result":{}}]"#.into(), response]);
        let source = DatabaseSource::from_profile(&profile);
        let registry = Registry::builtin();
        let mut backend = registry
            .get(Dbms::SurrealDb)
            .query_backend(&source, Some(profile))
            .unwrap();
        backend.connect().unwrap();
        let result = backend.execute("SELECT * FROM person");
        assert!(
            result.failed && result.message.contains(expected),
            "{}",
            result.message
        );
        server.join().unwrap();
    }
}

#[test]
#[ignore = "requires a prepared SurrealDB 4.x fixture server"]
fn surrealdb_real_server_query() {
    let profile = profile();
    let source = DatabaseSource::from_profile(&profile);
    let registry = Registry::builtin();
    let mut backend = registry
        .get(Dbms::SurrealDb)
        .query_backend(&source, Some(profile))
        .unwrap();
    backend.connect().unwrap();
    let result = backend.execute("SELECT * FROM person");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].columns, ["id", "name"]);
    assert_eq!(result.sets[0].rows, [vec!["person:one", "Ada"]]);
    backend.close();
}

#[test]
#[ignore = "requires a prepared SurrealDB 4.x fixture server; writes and removes a temporary record"]
fn surrealdb_real_server_write_and_transaction() {
    let profile = profile();
    let source = DatabaseSource::from_profile(&profile);
    let registry = Registry::builtin();
    let mut backend = registry
        .get(Dbms::SurrealDb)
        .query_backend(&source, Some(profile))
        .unwrap();
    backend.connect().unwrap();
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let id = format!("person:copilot_test_{unique}");
    let sql = format!(
        "BEGIN TRANSACTION; CREATE {id} SET name = 'temporary'; COMMIT TRANSACTION; SELECT * FROM {id};"
    );
    let result = backend.execute(&sql);
    let cleanup = backend.execute(&format!("DELETE {id};"));
    assert!(!cleanup.failed, "cleanup failed: {}", cleanup.message);
    assert!(!result.failed, "{}", result.message);
    assert!(result.sets.iter().any(|set| {
        set.rows
            .iter()
            .any(|row| row.iter().any(|value| value == "temporary"))
    }));
    backend.close();
}

#[test]
#[ignore = "requires a prepared SurrealDB 4.x fixture server"]
fn surrealdb_real_server_schema_import() {
    let profile = profile();
    let source = DatabaseSource::from_profile(&profile);
    let registry = Registry::builtin();
    assert_eq!(
        registry
            .get(Dbms::SurrealDb)
            .list_databases(&profile)
            .unwrap(),
        vec!["catalog"]
    );
    let preview = registry.read_source(&source, Some(&profile)).unwrap();
    assert_eq!(preview.tables.len(), 2);
    assert!(preview.links.is_empty());
    assert!(preview.views.iter().any(|view| {
        view.name == "summary"
            && view
                .definition
                .as_deref()
                .is_some_and(|definition| definition.contains("DEFINE TABLE"))
    }));
    assert!(preview.require_complete().is_err());
    let person = preview
        .tables
        .iter()
        .position(|table| table.name == "person")
        .unwrap();
    assert!(
        preview.tables[person]
            .columns
            .iter()
            .any(|column| column.name == "name")
    );
    assert!(
        preview.tables[person]
            .columns
            .iter()
            .any(|column| column.name == "friend")
    );
    assert!(
        preview.native_types[person]
            .iter()
            .any(|kind| kind == "string")
    );
    let knows = preview
        .tables
        .iter()
        .find(|table| table.name == "knows")
        .unwrap();
    assert!(knows.columns.iter().any(|column| column.name == "in"));
    assert!(knows.columns.iter().any(|column| column.name == "out"));
    let physical = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    assert_eq!(physical.tables.len(), 2);
    assert!(physical.relationships.is_empty());
    preview.plan().unwrap();
    let mut wrong = profile.clone();
    wrong.namespace = "different".into();
    assert!(registry.read_source(&source, Some(&wrong)).is_err());
    let mut bad_auth = profile;
    bad_auth.password = "incorrect".into();
    assert!(registry.read_source(&source, Some(&bad_auth)).is_err());
}
