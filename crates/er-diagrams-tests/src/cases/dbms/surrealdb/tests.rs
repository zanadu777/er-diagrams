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
fn surrealdb_scripts_modeled_and_complete_imported_tables() {
    let (profile, server) = fixture(vec![
        r#"[{"status":"OK","result":{"tables":[{"name":"person","view":null,"schemafull":true}]}}]"#
            .into(),
        r#"[{"status":"OK","result":{"fields":[{"name":"name","kind":"string"},{"name":"active","kind":"option<bool>"}]}}]"#
            .into(),
    ]);
    let registry = Registry::builtin();
    let source = DatabaseSource::from_profile(&profile);
    let preview = registry.read_source(&source, Some(&profile)).unwrap();
    preview.require_complete().unwrap();
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let system = registry.get(Dbms::SurrealDb);
    let quoting = er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting::Always;
    let script = system.script_tables(&schema, None, quoting).unwrap();
    assert!(script.contains("DEFINE TABLE `person` SCHEMAFULL;"));
    assert!(script.contains("DEFINE FIELD `active` ON TABLE `person` TYPE option<bool>;"));

    let mut modeled = schema.clone();
    modeled.refresh_baseline = None;
    for table in &mut modeled.tables {
        table.native = None;
    }
    let modeled_script = system.script_tables(&modeled, None, quoting).unwrap();
    assert!(modeled_script.contains("TYPE option<string>;"));
    let mut invalid_type = modeled.clone();
    invalid_type.tables[0].columns[0].data_type = "string DEFINE TABLE injected".into();
    assert!(system.script_tables(&invalid_type, None, quoting).is_err());

    let mut with_keys = modeled.clone();
    with_keys.tables[0].columns[0].primary_key = true;
    with_keys.tables[0].columns[0].nullable = false;
    assert!(
        system
            .script_tables(&with_keys, None, quoting)
            .unwrap_err()
            .contains("primary key")
    );

    let mut related = modeled;
    let mut target = related.tables[0].clone();
    target.id = 1000;
    target.name = "other".into();
    for (index, column) in target.columns.iter_mut().enumerate() {
        column.id = 1001 + index as u64;
    }
    target.columns[0].primary_key = true;
    target.columns[0].nullable = false;
    let source_id = related.tables[0].id;
    let source_column = related.tables[0].columns[0].id;
    let target_column = target.columns[0].id;
    related.tables.push(target);
    related.relationships.push(
        er_diagrams::test_support::diagram::Relationship {
            id: 2000,
            from_table: source_id,
            from_column: source_column,
            to_table: 1000,
            to_column: target_column,
            foreign_key: None,
        },
    );
    assert!(
        system
            .script_tables(&related, Some(source_id), quoting)
            .unwrap_err()
            .contains("relationships")
    );

    let mut edited = schema.clone();
    edited.tables[0].columns[0].name = "renamed".into();
    assert!(system.script_tables(&edited, None, quoting).is_err());
    server.join().unwrap();
}

#[test]
fn surrealdb_schemaless_and_database_metadata_make_import_incomplete() {
    let (profile, server) = fixture(vec![
        r#"[{"status":"OK","result":{"tables":[{"name":"person","view":null,"schemafull":false}],"functions":[{"name":"helper"}]}}]"#
            .into(),
        r#"[{"status":"OK","result":{"fields":[{"name":"name","kind":"string"}]}}]"#
            .into(),
    ]);
    let registry = Registry::builtin();
    let preview = registry
        .read_source(&DatabaseSource::from_profile(&profile), Some(&profile))
        .unwrap();
    let error = preview.require_complete().unwrap_err();
    assert!(error.contains("schemaless"), "{error}");
    assert!(error.contains("functions"), "{error}");
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    assert!(
        registry
            .get(Dbms::SurrealDb)
            .script_tables(
                &schema,
                None,
                er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting::Always,
            )
            .is_err()
    );
    server.join().unwrap();
}

#[test]
fn surrealdb_recognizes_v4_default_metadata_without_losing_nondefaults() {
    let table = serde_json::json!({
        "name": "person", "view": null, "schemafull": true, "id": 1,
        "drop": false, "kind": {"kind": "NORMAL"},
        "permissions": {"create": false, "delete": false, "select": false, "update": false}
    });
    let info = serde_json::json!({
        "fields": [{
            "name": "name", "kind": "string", "table": "person", "readonly": false,
            "permissions": {"create": true, "select": true, "update": true}
        }],
        "indexes": [], "events": [], "tables": [], "lives": [{"id": "live-query"}],
        "migrations": {"generation": 2, "guaranteed": [], "migrations": []}
    });
    let mut cases = vec![(table.clone(), info.clone(), true)];
    let mut changed = table.clone();
    changed["permissions"]["select"] = true.into();
    cases.push((changed, info.clone(), false));
    let mut changed = table.clone();
    changed["kind"] = serde_json::json!({"kind": "RELATION"});
    cases.push((changed, info.clone(), false));
    let mut changed = info.clone();
    changed["fields"][0]["readonly"] = true.into();
    cases.push((table.clone(), changed, false));
    let mut changed = info.clone();
    changed["fields"][0]["permissions"]["select"] = false.into();
    cases.push((table.clone(), changed, false));
    let mut changed = info.clone();
    changed["fields"][0]["table"] = "other".into();
    cases.push((table.clone(), changed, false));
    let mut changed = info.clone();
    changed["fields"][0]["kind"] = serde_json::Value::Null;
    cases.push((table.clone(), changed, false));
    let mut changed = info.clone();
    changed["migrations"]["migrations"] = serde_json::json!([{"name": "pending"}]);
    cases.push((table.clone(), changed, false));
    let mut changed = info;
    changed["indexes"] = serde_json::json!({});
    cases.push((table, changed, false));

    let registry = Registry::builtin();
    for (table, info, complete) in cases {
        let (profile, server) = fixture(vec![
            serde_json::json!([{"status": "OK", "result": {"tables": [table]}}]).to_string(),
            serde_json::json!([{"status": "OK", "result": info}]).to_string(),
        ]);
        let preview = registry
            .read_source(&DatabaseSource::from_profile(&profile), Some(&profile))
            .unwrap();
        assert_eq!(
            preview.require_complete().is_ok(),
            complete,
            "{:?}",
            preview.warnings
        );
        let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
        let scripted = registry.get(Dbms::SurrealDb).script_tables(
            &schema,
            None,
            er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting::Always,
        );
        assert_eq!(scripted.is_ok(), complete);
        server.join().unwrap();
    }
}

#[test]
fn surrealdb_preserves_supported_relation_table_definitions() {
    let table = serde_json::json!({
        "name": "likes", "schemafull": true, "view": null,
        "kind": {"kind": "RELATION", "in": ["person"], "out": ["post", "photo"], "enforced": true},
        "permissions": {"create": false, "delete": false, "select": false, "update": false},
        "drop": false, "id": 2
    });
    let info = serde_json::json!({
        "fields": [
            {"name": "in", "kind": "record<person>"},
            {"name": "out", "kind": "record<post | photo>"},
            {"name": "weight", "kind": "int"}
        ],
        "indexes": [], "events": [], "tables": [],
        "migrations": {"generation": 1, "guaranteed": [], "migrations": []}
    });
    let (profile, server) = fixture(vec![
        serde_json::json!([{"status": "OK", "result": {"compatibility": 4, "tables": [table.clone()]}}]).to_string(),
        serde_json::json!([{"status": "OK", "result": info.clone()}]).to_string(),
    ]);
    let registry = Registry::builtin();
    let preview = registry
        .read_source(&DatabaseSource::from_profile(&profile), Some(&profile))
        .unwrap();
    assert!(preview.require_complete().unwrap_err().contains("graph table"));
    assert!(preview.links.is_empty());
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let restored: er_diagrams::test_support::diagram::models::Schema =
        serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    let quoting = er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting::Always;
    let system = registry.get(Dbms::SurrealDb);
    let script = system.script_tables(&restored, None, quoting).unwrap();
    assert!(script.contains("Requires SurrealDB database compatibility level 4"));
    assert!(script.contains("Relation endpoint tables must already exist"));
    assert!(system.script_tables(&restored, Some(u64::MAX), quoting).is_err());
    assert!(
        script.contains("DEFINE TABLE `likes` TYPE RELATION IN `person` OUT `post` | `photo` ENFORCED SCHEMAFULL;"),
        "{script}"
    );
    assert!(script.contains("DEFINE FIELD `weight` ON TABLE `likes` TYPE int;"));
    assert!(!script.contains("DEFINE FIELD `in`"), "{script}");
    assert!(!script.contains("DEFINE FIELD `out`"), "{script}");
    let mut edited = restored;
    edited.tables[0].columns[0].data_type = "record<other>".into();
    assert!(system.script_tables(&edited, None, quoting).is_err());
    edited.remember_database_state();
    assert!(system.script_tables(&edited, None, quoting).is_err());
    server.join().unwrap();

    let mut invalid_cases = Vec::new();
    let mut changed = info.clone();
    changed["fields"][1]["kind"] = "record<post>".into();
    invalid_cases.push((table.clone(), changed));
    let mut changed = table.clone();
    changed["kind"]["lightweight"] = true.into();
    invalid_cases.push((changed, info.clone()));
    let mut changed = table.clone();
    changed["kind"]["in"] = serde_json::json!(["person`; DELETE person; --"]);
    invalid_cases.push((changed, info.clone()));
    let mut changed = info;
    changed["fields"][0]["readonly"] = true.into();
    invalid_cases.push((table, changed));
    for (table, info) in invalid_cases {
        let (profile, server) = fixture(vec![
            serde_json::json!([{"status": "OK", "result": {"tables": [table]}}]).to_string(),
            serde_json::json!([{"status": "OK", "result": info}]).to_string(),
        ]);
        let preview = registry
            .read_source(&DatabaseSource::from_profile(&profile), Some(&profile))
            .unwrap();
        let schema =
            er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
        assert!(system.script_tables(&schema, None, quoting).is_err());
        server.join().unwrap();
    }
}

#[test]
fn surrealdb_scripts_complete_schemaless_and_lightweight_metadata() {
    let registry = Registry::builtin();
    let system = registry.get(Dbms::SurrealDb);
    let quoting = er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting::Always;
    let relation = serde_json::json!({
        "kind": "RELATION", "in": ["person"], "out": ["post"], "enforced": true
    });
    let endpoints = serde_json::json!([
        {"name": "in", "kind": "record<person>"},
        {"name": "out", "kind": "record<post>"}
    ]);
    let mut lightweight = relation.clone();
    lightweight["lightweight"] = true.into();
    let mut unenforced = relation.clone();
    unenforced["enforced"] = false.into();
    let cases = [
        (serde_json::json!({"kind": "ANY"}), serde_json::json!([]),
         "DEFINE TABLE `items` TYPE ANY SCHEMALESS;"),
        (serde_json::json!({"kind": "ANY"}), serde_json::json!([{"name": "title", "kind": "string"}]),
         "DEFINE FIELD `title` ON TABLE `items` TYPE string;"),
        (relation, endpoints.clone(),
         "DEFINE TABLE `items` TYPE RELATION IN `person` OUT `post` ENFORCED SCHEMALESS;"),
        (unenforced, endpoints.clone(),
         "DEFINE TABLE `items` TYPE RELATION IN `person` OUT `post` SCHEMALESS;"),
        (lightweight, endpoints,
         "DEFINE TABLE `items` TYPE RELATION IN `person` OUT `post` ENFORCED LIGHTWEIGHT SCHEMALESS;"),
    ];
    for (kind, fields, expected) in cases {
        let (profile, server) = fixture(vec![
            serde_json::json!([{"status": "OK", "result": {"tables": [
                {"name": "items", "schemafull": false, "kind": kind}
            ]}}]).to_string(),
            serde_json::json!([{"status": "OK", "result": {
                "fields": fields, "indexes": [], "events": [], "tables": []
            }}]).to_string(),
        ]);
        let preview = registry.read_source(&DatabaseSource::from_profile(&profile), Some(&profile)).unwrap();
        assert!(preview.require_complete().is_err());
        let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
        let restored: er_diagrams::test_support::diagram::models::Schema =
            serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
        let script = system.script_tables(&restored, None, quoting).unwrap();
        assert!(script.contains(expected), "{script}");
        assert!(script.contains("Data and any undeclared fields are not included"));
        assert!(!script.contains("DEFINE FIELD `in`"));
        assert!(!script.contains("DEFINE FIELD `out`"));
        let mut edited = restored;
        edited.tables[0].name = "changed".into();
        assert!(system.script_tables(&edited, None, quoting).is_err());
        server.join().unwrap();
    }
}

#[test]
fn surrealdb_rejects_incomplete_schemaless_and_lightweight_metadata() {
    let table = serde_json::json!({
        "name": "items", "schemafull": false,
        "kind": {"kind": "RELATION", "in": ["person"], "out": ["post"],
                 "enforced": true, "lightweight": true}
    });
    let info = serde_json::json!({
        "fields": [{"name": "in", "kind": "record<person>"},
                   {"name": "out", "kind": "record<post>"}],
        "indexes": [], "events": [], "tables": []
    });
    let mut cases = Vec::new();
    let mut changed = table.clone();
    changed.as_object_mut().unwrap().remove("kind");
    cases.push((changed, info.clone()));
    let mut changed = table.clone();
    changed["kind"] = serde_json::json!({"kind": "NORMAL"});
    cases.push((changed, info.clone()));
    let mut changed = table.clone();
    changed["kind"]["enforced"] = false.into();
    cases.push((changed, info.clone()));
    let mut changed = table.clone();
    changed["schemafull"] = true.into();
    cases.push((changed, info.clone()));
    let mut changed = table.clone();
    changed["kind"]["lightweight"] = "true".into();
    cases.push((changed, info.clone()));
    let mut changed = table.clone();
    changed["kind"].as_object_mut().unwrap().remove("in");
    cases.push((changed, info.clone()));
    let mut changed = info.clone();
    changed["fields"].as_array_mut().unwrap().push(serde_json::json!({"name": "extra", "kind": "int"}));
    cases.push((table.clone(), changed));
    let mut changed = info.clone();
    changed["fields"][1]["kind"] = "record<other>".into();
    cases.push((table.clone(), changed));
    for key in ["indexes", "events", "tables"] {
        let mut changed = info.clone();
        changed.as_object_mut().unwrap().remove(key);
        cases.push((table.clone(), changed));
        let mut changed = info.clone();
        changed[key] = serde_json::json!([{"name": "unexpected"}]);
        cases.push((table.clone(), changed));
        let mut changed = info.clone();
        changed[key] = serde_json::json!({});
        cases.push((table.clone(), changed));
    }
    let mut any_table = table.clone();
    any_table["kind"] = serde_json::json!({"kind": "ANY"});
    let mut any_info = info.clone();
    any_info["fields"] = serde_json::json!([]);
    any_info.as_object_mut().unwrap().remove("indexes");
    cases.push((any_table, any_info));
    let registry = Registry::builtin();
    for (table, info) in cases {
        let (profile, server) = fixture(vec![
            serde_json::json!([{"status": "OK", "result": {"tables": [table]}}]).to_string(),
            serde_json::json!([{"status": "OK", "result": info}]).to_string(),
        ]);
        let preview = registry.read_source(&DatabaseSource::from_profile(&profile), Some(&profile)).unwrap();
        let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
        assert!(registry.get(Dbms::SurrealDb).script_tables(&schema, None, Default::default()).is_err());
        server.join().unwrap();
    }
}

#[test]
fn surrealdb_empty_tables_and_old_relation_metadata_remain_supported() {
    let old = serde_json::json!({
        "in_tables": ["person"], "out_tables": ["post"], "enforced": true
    });
    let relation: er_diagrams::test_support::ddl::metadata::SurrealDbRelationDefinition =
        serde_json::from_value(old.clone()).unwrap();
    assert!(!relation.lightweight);
    assert_eq!(serde_json::to_value(relation).unwrap(), old);

    let registry = Registry::builtin();
    for (schemafull, kind, expected) in [
        (true, "NORMAL", "SCHEMAFULL"),
        (false, "ANY", "TYPE ANY SCHEMALESS"),
    ] {
        let (profile, server) = fixture(vec![
            serde_json::json!([{"status": "OK", "result": {"tables": [
                {"name": "empty_table", "schemafull": schemafull, "kind": {"kind": kind}}
            ]}}]).to_string(),
            r#"[{"status":"OK","result":{"fields":[],"indexes":[],"events":[],"tables":[]}}]"#.into(),
        ]);
        let preview = registry.read_source(&DatabaseSource::from_profile(&profile), Some(&profile)).unwrap();
        let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
        let script = registry.get(Dbms::SurrealDb).script_tables(&schema, None, Default::default()).unwrap();
        assert!(script.contains(expected), "{script}");
        assert!(registry.get(Dbms::Sqlite).script_tables(&schema, None, Default::default()).is_err());
        server.join().unwrap();
    }
}

#[test]
fn surrealdb_database_compatibility_remains_an_import_warning() {
    let (profile, server) = fixture(vec![
        r#"[{"status":"OK","result":{"compatibility":4,"tables":[{"name":"person","view":null,"schemafull":true}]}}]"#.into(),
        r#"[{"status":"OK","result":{"fields":[{"name":"name","kind":"string"}]}}]"#.into(),
    ]);
    let preview = Registry::builtin()
        .read_source(&DatabaseSource::from_profile(&profile), Some(&profile))
        .unwrap();
    assert!(preview.require_complete().unwrap_err().contains("compatibility"));
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    assert_eq!(schema.catalog.surrealdb_compatibility, Some(4));
    let script = Registry::builtin()
        .get(Dbms::SurrealDb)
        .script_tables(&schema, None, Default::default())
        .unwrap();
    assert!(script.contains("Requires SurrealDB database compatibility level 4"));
    server.join().unwrap();
}

#[test]
fn surrealdb_rejects_invalid_database_compatibility_metadata() {
    for compatibility in [serde_json::json!(null), serde_json::json!(2), serde_json::json!("4")] {
        let (profile, server) = fixture(vec![
            serde_json::json!([{"status": "OK", "result": {
                "compatibility": compatibility,
                "tables": [{"name": "person", "view": null, "schemafull": true}]
            }}]).to_string(),
            r#"[{"status":"OK","result":{"fields":[{"name":"name","kind":"string"}]}}]"#.into(),
        ]);
        let registry = Registry::builtin();
        let preview = registry
            .read_source(&DatabaseSource::from_profile(&profile), Some(&profile))
            .unwrap();
        assert!(preview.require_complete().unwrap_err().contains("compatibility"));
        let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
        assert!(
            registry
                .get(Dbms::SurrealDb)
                .script_tables(&schema, None, Default::default())
                .is_err()
        );
        server.join().unwrap();
    }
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
