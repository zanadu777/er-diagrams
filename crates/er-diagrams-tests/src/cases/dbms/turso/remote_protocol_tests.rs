use er_diagrams::test_support::dbms::turso::remote_protocol::{CursorDecoder, CursorEvent};
use er_diagrams::test_support::dbms::turso::remote_transport::Connection;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

fn collect(event: CursorEvent, events: &mut Vec<String>) -> Result<(), String> {
    events.push(match event {
        CursorEvent::Header { baton, base_url } => {
            format!("header:{baton:?}:{base_url:?}")
        }

        CursorEvent::Columns(columns) => format!("columns:{columns:?}"),
        CursorEvent::Row(row) => format!("row:{row:?}"),
        CursorEvent::StepEnd => "end".into(),
        CursorEvent::Complete => "complete".into(),
    });
    Ok(())
}

struct SqlFixture {
    url: String,
    statements: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl SqlFixture {
    fn new() -> Self {
        Self::with_metadata_failure(false)
    }

    fn with_metadata_failure(fail_columns: bool) -> Self {
        Self::with_schema(fail_columns, "CREATE TABLE parent (id INTEGER PRIMARY KEY, code TEXT UNIQUE);
                CREATE TABLE child (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES parent(id));
                CREATE VIEW parent_view AS SELECT id FROM parent;")
    }

    fn with_schema(fail_columns: bool, schema: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let statements = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let recorded = statements.clone();
        let stopped = stop.clone();
        let worker = thread::spawn(move || {
            use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
            use rusqlite::types::ValueRef;
            use serde_json::json;
            let db = rusqlite::Connection::open_in_memory().unwrap();
            db.execute_batch(schema).unwrap();
            while !stopped.load(Ordering::Relaxed) {
                let mut stream = match listener.accept() {
                    Ok((stream, _)) => stream,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    Err(error) => panic!("Fixture listener failed: {error}"),
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let (header, request) = read_request(&mut stream);
                if header.starts_with("POST /v3/pipeline ") {
                    match request["requests"][0]["type"].as_str().unwrap() {
                        "get_autocommit" => {
                            assert_eq!(request["baton"], "fixture-baton");
                            respond(&mut stream, &json!({
                                "baton": "fixture-baton", "base_url": null,
                                "results": [{"type":"ok","response":{"type":"get_autocommit","is_autocommit":db.is_autocommit()}}]
                            }).to_string());
                        }
                        "close" => {
                            if !db.is_autocommit() {
                                db.execute_batch("ROLLBACK").unwrap();
                            }
                            respond(
                                &mut stream,
                                "{\"baton\":null,\"base_url\":null,\"results\":[{\"type\":\"ok\",\"response\":{\"type\":\"close\"}}]}",
                            );
                        }
                        other => panic!("Unexpected fixture request: {other}"),
                    }
                    continue;
                }
                assert!(header.starts_with("POST /v3/cursor "));
                let sql = request["batch"]["steps"][0]["stmt"]["sql"]
                    .as_str()
                    .unwrap();
                recorded.lock().unwrap().push(sql.to_owned());
                if fail_columns && sql.starts_with("PRAGMA table_xinfo") {
                    respond(
                        &mut stream,
                        "{\"baton\":\"fixture-baton\",\"base_url\":null}\n\
                         {\"type\":\"step_error\",\"step\":0,\"error\":{\"code\":\"ERROR\",\"message\":\"fixture metadata failure\"}}\n",
                    );
                    continue;
                }
                let mut stmt = db.prepare(sql).unwrap();
                let columns = stmt
                    .column_names()
                    .iter()
                    .map(|name| json!({"name": name, "decltype": null}))
                    .collect::<Vec<_>>();
                let count = stmt.column_count();
                let mut rows = stmt.query([]).unwrap();
                let mut entries = vec![
                    json!({"baton": "fixture-baton", "base_url": null}),
                    json!({"type": "step_begin", "step": 0, "cols": columns}),
                ];
                while let Some(row) = rows.next().unwrap() {
                    let values = (0..count).map(|index| match row.get_ref(index).unwrap() {
                        ValueRef::Null => json!({"type": "null"}),
                        ValueRef::Integer(value) => json!({"type": "integer", "value": value.to_string()}),
                        ValueRef::Real(value) => json!({"type": "float", "value": value}),
                        ValueRef::Text(value) => json!({"type": "text", "value": std::str::from_utf8(value).unwrap()}),
                        ValueRef::Blob(value) => json!({"type": "blob", "base64": STANDARD_NO_PAD.encode(value)}),
                    }).collect::<Vec<_>>();
                    entries.push(json!({"type": "row", "row": values}));
                }
                entries.push(
                    json!({"type": "step_end", "affected_row_count": 0, "last_insert_rowid": null}),
                );
                entries.push(json!({"type": "replication_index", "replication_index": null}));
                let body = entries
                    .into_iter()
                    .map(|entry| format!("{entry}\n"))
                    .collect::<String>();
                respond(&mut stream, &body);
            }
        });
        Self {
            url,
            statements,
            stop,
            worker: Some(worker),
        }
    }
}

impl Drop for SqlFixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let result = self.worker.take().unwrap().join();
        if !thread::panicking() {
            result.unwrap();
        }
    }
}

fn remote_profile(server: &SqlFixture) -> er_diagrams::test_support::vault::Profile {
    let mut profile = er_diagrams::test_support::vault::Profile::default();
    profile.dbms = er_diagrams::test_support::diagram::models::Dbms::TursoRemote;
    profile.name = "Turso fixture".into();
    profile.host = server.url.clone();
    profile.port = "443".into();
    profile.database = "fixture database".into();
    profile.password = "fixture-token".into();
    profile.windows_auth = false;
    profile
}

#[test]
fn turso_remote_scripts_complete_imports_and_guards_edits() {
    use er_diagrams::test_support::{
        dbms::Registry,
        ddl::{self, identifier_quoting::IdentifierQuoting, object_script::ObjectScript},
        diagram::models::DatabaseSource,
        editor::explorer::physical_schema,
    };

    let server = SqlFixture::with_schema(false,
        "CREATE TABLE parent (id INTEGER PRIMARY KEY, code TEXT NOT NULL DEFAULT 'fallback',
             CONSTRAINT ck_code CHECK (length(code) > 0));
         CREATE UNIQUE INDEX parent_code_idx ON parent(code);
         CREATE TABLE child (id INTEGER PRIMARY KEY, parent_id INTEGER,
             CONSTRAINT fk_parent FOREIGN KEY (parent_id) REFERENCES parent(id));
         CREATE TRIGGER parent_insert AFTER INSERT ON parent
             BEGIN UPDATE parent SET code = upper(code) WHERE id = NEW.id; END;");
    let profile = remote_profile(&server);
    let registry = Registry::builtin();
    let system = registry.get(profile.dbms);
    assert!(system.capabilities().detailed_metadata);
    let preview = registry.read_source(&DatabaseSource::from_profile(&profile), Some(&profile)).unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    let schema: er_diagrams::test_support::diagram::models::Schema =
        serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    let parent = schema.tables.iter().find(|table| table.name == "parent").unwrap();
    let quoting = IdentifierQuoting::Always;
    let script = system.script_tables(&schema, None, quoting).unwrap();
    assert!(script.contains("DEFAULT 'fallback'"), "{script}");
    assert!(script.contains("ck_code"), "{script}");
    assert!(script.contains("parent_code_idx"), "{script}");
    assert!(script.contains("fk_parent"), "{script}");
    assert!(ddl::generate(&schema, system, quoting).is_ok());
    let checks = system.script_object(&schema, &ObjectScript::Checks(Some(parent.id)), quoting).unwrap();
    assert!(checks.contains("ck_code"), "{checks}");
    let triggers = system.script_object(&schema, &ObjectScript::Triggers(Some(parent.id)), quoting).unwrap();
    assert!(triggers.contains("parent_insert"), "{triggers}");
    let target = rusqlite::Connection::open_in_memory().unwrap();
    target.execute_batch(&script).unwrap();
    target.execute_batch(&triggers).unwrap();
    target.execute("INSERT INTO parent(id) VALUES (1)", []).unwrap();
    assert_eq!(
        target.query_row("SELECT code FROM parent WHERE id = 1", [], |row| row.get::<_, String>(0)).unwrap(),
        "FALLBACK"
    );
    assert_eq!(
        target.query_row("SELECT COUNT(*) FROM pragma_foreign_key_list('child')", [], |row| row.get::<_, i64>(0)).unwrap(),
        1
    );

    let mut modeled = schema.clone();
    modeled.refresh_baseline = None;
    for table in &mut modeled.tables {
        table.native = None;
    }
    assert!(system.script_tables(&modeled, None, quoting).is_ok());
    assert!(ddl::generate(&modeled, system, quoting).is_ok());

    let mut edited = schema.clone();
    edited.tables.iter_mut().find(|table| table.name == "parent").unwrap().columns[0].name.push_str("_changed");
    assert!(system.script_tables(&edited, None, quoting).is_err());
    assert!(ddl::generate(&edited, system, quoting).is_err());
    assert!(system.script_object(&edited, &ObjectScript::Triggers(None), quoting).is_err());
    let mut without_baseline = schema;
    without_baseline.refresh_baseline = None;
    assert!(system.script_tables(&without_baseline, None, quoting).is_err());
}

#[test]
fn turso_import_warnings_block_scripting_across_variants() {
    use er_diagrams::test_support::{
        dbms::Registry,
        ddl::object_script::ObjectScript,
        diagram::models::{DatabaseSource, Dbms},
        editor::explorer::physical_schema,
    };

    let server = SqlFixture::with_schema(false,
        "CREATE TABLE parent (id INTEGER PRIMARY KEY);
         CREATE VIEW parent_view AS SELECT id FROM parent;
         CREATE TRIGGER view_insert INSTEAD OF INSERT ON parent_view BEGIN SELECT 1; END;");
    let profile = remote_profile(&server);
    let registry = Registry::builtin();
    let preview = registry.read_source(&DatabaseSource::from_profile(&profile), Some(&profile)).unwrap();
    assert!(preview.require_complete().is_err());
    let schema = physical_schema(&preview).unwrap();
    assert!(!schema.tables[0].native.as_ref().unwrap().unsupported.is_empty());
    for dbms in [Dbms::Turso, Dbms::TursoRemote, Dbms::LibSql] {
        let system = registry.get(dbms);
        assert!(system.script_tables(&schema, None, Default::default()).is_err());
        assert!(system.script_object(&schema, &ObjectScript::Keys(None), Default::default()).is_err());
    }
}

#[test]
fn turso_remote_registry_import_query_and_persistence() {
    use er_diagrams::test_support::{
        dbms::Registry, diagram::models::DatabaseSource, editor::connection_file,
    };
    let server = SqlFixture::new();
    let profile = remote_profile(&server);
    let source = DatabaseSource::from_profile(&profile);
    let serialized = serde_json::to_string(&source).unwrap();
    assert!(!serialized.contains("fixture-token"));
    assert_eq!(
        serde_json::from_str::<DatabaseSource>(&serialized).unwrap(),
        source
    );
    let registry = Registry::builtin();
    let mut mismatch = profile.clone();
    mismatch.database = "different database".into();
    assert!(registry.read_source(&source, Some(&mismatch)).is_err());
    assert!(
        registry
            .get(profile.dbms)
            .query_backend(&source, Some(mismatch))
            .is_none()
    );
    let preview = registry.read_source(&source, Some(&profile)).unwrap();
    assert_eq!(preview.tables.len(), 2);
    assert_eq!(preview.links.len(), 1);
    assert_eq!(preview.views[0].name, "parent_view");
    preview.require_complete().unwrap();
    {
        let statements = server.statements.lock().unwrap();
        assert_eq!(statements.first().unwrap().trim_end_matches(';'), "BEGIN");
        assert_eq!(statements.last().unwrap().trim_end_matches(';'), "ROLLBACK");
    }
    assert_eq!(
        registry.get(profile.dbms).list_databases(&profile).unwrap(),
        vec!["fixture database"]
    );
    let mut backend = registry
        .get(profile.dbms)
        .query_backend(&source, Some(profile.clone()))
        .unwrap();
    backend.connect().unwrap();
    let result = backend.execute("SELECT COUNT(*) FROM parent");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows, vec![vec!["0"]]);
    let result = backend.execute("SELECT id FROM parent NOT INDEXED");
    assert!(!result.failed, "{}", result.message);
    assert!(
        backend
            .execute("SELECT id FROM parent NOT INDEXED; DELETE FROM parent")
            .failed
    );
    assert!(backend.execute("SELECT 1; DELETE FROM parent").failed);
    let result = backend.execute("INSERT INTO parent VALUES (1, 'sample')");
    assert!(!result.failed, "{}", result.message);
    assert!(result.sets.is_empty());
    let result = backend.execute("UPDATE parent SET code = 'updated' WHERE id = 1 RETURNING code");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows, vec![vec!["updated"]]);
    let result = backend.execute("CREATE TABLE extra (id INTEGER)");
    assert!(!result.failed, "{}", result.message);
    let result = backend.execute("DELETE FROM parent WHERE id = 1");
    assert!(!result.failed, "{}", result.message);
    let result = backend.execute("SELECT COUNT(*) FROM parent");
    assert_eq!(result.sets[0].rows, vec![vec!["0"]]);
    let result = backend.execute("BEGIN");
    assert!(
        !result.failed && result.transaction_open == Some(true),
        "{}",
        result.message
    );
    assert!(
        !backend
            .execute("INSERT INTO parent VALUES (2, 'transaction')")
            .failed
    );
    let result = backend.execute("SELECT code FROM parent WHERE id = 2");
    assert_eq!(result.transaction_open, Some(true));
    assert_eq!(result.sets[0].rows, vec![vec!["transaction"]]);
    assert!(!backend.execute("SAVEPOINT inner_save").failed);
    assert!(!backend.execute("DELETE FROM parent WHERE id = 2").failed);
    assert!(!backend.execute("ROLLBACK TO SAVEPOINT inner_save").failed);
    assert!(!backend.execute("RELEASE SAVEPOINT inner_save").failed);
    let result = backend.execute("COMMIT");
    assert!(
        !result.failed && result.transaction_open == Some(false),
        "{}",
        result.message
    );
    assert!(!backend.execute("BEGIN").failed);
    assert!(!backend.execute("DELETE FROM parent").failed);
    let result = backend.execute("ROLLBACK");
    assert!(
        !result.failed && result.transaction_open == Some(false),
        "{}",
        result.message
    );
    assert!(!backend.execute("BEGIN").failed);
    assert!(!backend.execute("DELETE FROM parent").failed);
    backend.close();
    backend.connect().unwrap();
    let result = backend.execute("SELECT COUNT(*) FROM parent");
    assert_eq!(result.sets[0].rows, vec![vec!["1"]]);
    let result = backend.execute("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < 10001) SELECT i FROM n");
    assert!(!result.failed, "{}", result.message);
    assert!(result.truncated);
    assert_eq!(
        result.sets[0].rows.len(),
        er_diagrams::test_support::dbms::query::MAX_ROWS
    );
    backend.close();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("connections.toml");
    connection_file::export(&[profile.clone()], &path).unwrap();
    let contents = std::fs::read_to_string(&path).unwrap();
    assert!(contents.contains("plaintext passwords"));
    let restored = connection_file::parse(&contents).unwrap();
    assert!(connection_file::same_profile(&profile, &restored[0]));
    let mut unsafe_profile = profile;
    unsafe_profile.host = "https://example.com/?token=secret".into();
    assert!(connection_file::export(&[unsafe_profile], &path).is_err());
}

#[test]
fn turso_remote_import_reports_metadata_failure_and_unreleased_session() {
    use er_diagrams::test_support::{dbms::Registry, diagram::models::DatabaseSource};
    let server = SqlFixture::with_metadata_failure(true);
    let profile = remote_profile(&server);
    let source = DatabaseSource::from_profile(&profile);
    let error = match Registry::builtin().read_source(&source, Some(&profile)) {
        Ok(_) => panic!("Metadata failure should not produce an import"),
        Err(error) => error,
    };
    assert!(error.contains("fixture metadata failure"), "{error}");
    assert!(error.contains("transaction may remain open"), "{error}");
    assert!(!error.contains("fixture-token"));
    let statements = server.statements.lock().unwrap();
    assert_eq!(statements.first().unwrap().trim_end_matches(';'), "BEGIN");
}

#[test]
fn turso_remote_cursor_handles_fragmentation_and_values() {
    let response = concat!(
        "{\"baton\":\"abc\",\"base_url\":null}\n",
        "{\"type\":\"step_begin\",\"step\":0,\"cols\":[",
        "{\"name\":\"value\"},{\"name\":null},{\"name\":\"text\"},",
        "{\"name\":\"blob\"},{\"name\":\"null\"}]}\n",
        "{\"type\":\"row\",\"row\":[",
        "{\"type\":\"integer\",\"value\":\"-9223372036854775808\"},",
        "{\"type\":\"float\",\"value\":null},",
        "{\"type\":\"text\",\"value\":\"é\"},",
        "{\"type\":\"blob\",\"base64\":\"AQI\"},{\"type\":\"null\"}]}\n",
        "{\"type\":\"future_extension\",\"ignored\":true}\n",
        "{\"type\":\"step_end\",\"affected_row_count\":0,\"last_insert_rowid\":null}\n",
        "{\"type\":\"replication_index\",\"replication_index\":null}"
    );
    for size in [1, 2, 7, 64, response.len()] {
        let mut decoder = CursorDecoder::default();
        let mut events = Vec::new();
        for chunk in response.as_bytes().chunks(size) {
            decoder
                .push(chunk, |event| collect(event, &mut events))
                .unwrap();
        }
        decoder.finish(|event| collect(event, &mut events)).unwrap();
        assert_eq!(events[0], "header:Some(\"abc\"):None");
        assert_eq!(
            events[1],
            "columns:[Some(\"value\"), None, Some(\"text\"), Some(\"blob\"), Some(\"null\")]"
        );
        assert_eq!(
            events[2],
            "row:[Integer(-9223372036854775808), Real(NaN), Text(\"é\"), Blob([1, 2]), Null]"
        );
        assert_eq!(&events[3..], ["end", "complete"]);
    }
}

fn rejected(response: &str) -> String {
    let mut decoder = CursorDecoder::default();
    match decoder.push(response.as_bytes(), |_| Ok(())) {
        Ok(()) => decoder.finish(|_| Ok(())).unwrap_err(),
        Err(error) => error,
    }
}

#[test]
fn turso_remote_cursor_rejects_truncation_and_invalid_order() {
    for response in [
        "",
        "{\"baton\":null,\"base_url\":null}\n",
        "{\"baton\":null,\"base_url\":null}\n{\"type\":\"step_begin\",\"step\":0,\"cols\":[]}\n",
        "{\"baton\":null,\"base_url\":null}\n{\"type\":\"step_begin\",\"step\":0,\"cols\":[]}\n{\"type\":\"step_end\"}\n",
        "{\"baton\":null,\"base_url\":null}\n{\"type\":\"row\",\"row\":[]}\n",
        "{\"baton\":null,\"base_url\":null}\n{\"type\":\"step_begin\",\"step\":1,\"cols\":[]}\n",
        "{\"baton\":null,\"base_url\":null}\n{\"type\":\"replication_index\"}\n",
        "{\"baton\":null,\"base_url\":null}\n{\"type\":\"step_begin\",\"step\":0,\"cols\":[]}\n{\"type\":\"row\",\"row\":[{\"type\":\"null\"}]}\n",
        "{\"baton\":null,\"base_url\":null}\n{\"type\":\"step_begin\",\"step\":0,\"cols\":[]}\n{\"type\":\"step_end\"}\n{\"type\":\"replication_index\"}\n{\"type\":\"row\",\"row\":[]}\n",
    ] {
        assert!(!rejected(response).is_empty(), "{response}");
    }
}

#[test]
fn turso_remote_cursor_rejects_invalid_values_and_large_entries() {
    for value in [
        "{\"type\":\"integer\",\"value\":\"9223372036854775808\"}",
        "{\"type\":\"blob\",\"base64\":\"!!\"}",
        "{\"type\":\"blob\",\"base64\":\"AQI====\"}",
        "{\"type\":\"unsupported\"}",
    ] {
        let response = format!(
            "{{\"baton\":null,\"base_url\":null}}\n{{\"type\":\"step_begin\",\"step\":0,\"cols\":[{{\"name\":\"v\"}}]}}\n{{\"type\":\"row\",\"row\":[{value}]}}\n"
        );
        assert!(!rejected(&response).is_empty(), "{value}");
    }
    let mut decoder = CursorDecoder::default();
    let oversized = vec![b'x'; 8 * 1024 * 1024 + 1];
    assert!(
        decoder
            .push(&oversized, |_| Ok(()))
            .unwrap_err()
            .contains("size limit")
    );
    assert!(
        decoder
            .push(b"{}\n", |_| Ok(()))
            .unwrap_err()
            .contains("no longer usable")
    );
}

#[test]
fn turso_remote_cursor_surfaces_server_and_consumer_errors() {
    let server = concat!(
        "{\"baton\":null,\"base_url\":null}\n",
        "{\"type\":\"step_error\",\"step\":0,",
        "\"error\":{\"code\":\"SQL_PARSE_ERROR\",\"message\":\"bad query\"}}\n"
    );
    assert!(rejected(server).contains("bad query"));
    let mut decoder = CursorDecoder::default();
    let error = decoder
        .push(b"{\"baton\":null,\"base_url\":null}\n", |_| {
            Err("stop".into())
        })
        .unwrap_err();
    assert_eq!(error, "stop");
    assert!(decoder.push(b"{}\n", |_| Ok(())).is_err());
}

fn accept(listener: &TcpListener) -> TcpStream {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                return stream;
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < deadline, "Expected Turso request");
                thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("Fixture listener failed: {error}"),
        }
    }
}

fn read_request(stream: &mut TcpStream) -> (String, serde_json::Value) {
    let mut buffer = Vec::new();
    let mut chunk = [0; 1024];
    let (end, length) = loop {
        let count = stream.read(&mut chunk).unwrap();
        assert!(count > 0);
        buffer.extend_from_slice(&chunk[..count]);
        if let Some(position) = buffer.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
            let end = position + 4;
            let headers = std::str::from_utf8(&buffer[..end])
                .unwrap()
                .to_ascii_lowercase();
            assert!(headers.contains("authorization: bearer fixture-token\r\n"));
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
    while buffer.len() < end + length {
        let count = stream.read(&mut chunk).unwrap();
        assert!(count > 0);
        buffer.extend_from_slice(&chunk[..count]);
    }
    (
        String::from_utf8(buffer[..end].to_vec()).unwrap(),
        serde_json::from_slice(&buffer[end..end + length]).unwrap(),
    )
}

fn respond(stream: &mut TcpStream, body: &str) {
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    )
    .unwrap();
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn turso_remote_transport_preserves_baton_and_same_origin_base_path() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let worker = thread::spawn(move || {
        let mut first = accept(&listener);
        let (header, request) = read_request(&mut first);
        assert!(header.starts_with("POST /v3/cursor "));
        assert!(request["baton"].is_null());
        assert_eq!(request["batch"]["steps"][0]["stmt"]["sql"], "SELECT 1");
        respond(
            &mut first,
            &format!(
                "{{\"baton\":\"baton-one\",\"base_url\":\"http://{address}/node\"}}\n\
                 {{\"type\":\"step_begin\",\"step\":0,\"cols\":[{{\"name\":\"v\"}}]}}\n\
                 {{\"type\":\"row\",\"row\":[{{\"type\":\"integer\",\"value\":\"1\"}}]}}\n\
                 {{\"type\":\"step_end\"}}\n{{\"type\":\"replication_index\"}}\n"
            ),
        );
        let mut state = accept(&listener);
        let (header, request) = read_request(&mut state);
        assert!(header.starts_with("POST /node/v3/pipeline "));
        assert_eq!(request["baton"], "baton-one");
        assert_eq!(request["requests"][0]["type"], "get_autocommit");
        respond(
            &mut state,
            &format!(
                "{{\"baton\":\"baton-state\",\"base_url\":\"http://{address}/other\",\
                 \"results\":[{{\"type\":\"ok\",\"response\":{{\"type\":\"get_autocommit\",\"is_autocommit\":false}}}}]}}"
            ),
        );
        let mut second = accept(&listener);
        let (header, request) = read_request(&mut second);
        assert!(header.starts_with("POST /other/v3/cursor "));
        assert_eq!(request["baton"], "baton-state");
        respond(
            &mut second,
            "{\"baton\":\"baton-two\",\"base_url\":null}\n\
             {\"type\":\"step_begin\",\"step\":0,\"cols\":[]}\n\
             {\"type\":\"step_end\"}\n{\"type\":\"replication_index\"}\n",
        );
        let mut close = accept(&listener);
        let (header, request) = read_request(&mut close);
        assert!(header.starts_with("POST /other/v3/pipeline "));
        assert_eq!(request["baton"], "baton-two");
        assert_eq!(request["requests"][0]["type"], "close");
        respond(
            &mut close,
            "{\"baton\":null,\"base_url\":null,\"results\":[{\"type\":\"ok\",\"response\":{\"type\":\"close\"}}]}",
        );
    });
    runtime().block_on(async {
        let mut connection =
            Connection::new(&format!("http://{address}"), "fixture-token".into()).unwrap();
        let mut events = Vec::new();
        connection
            .query("SELECT 1", |event| collect(event, &mut events))
            .await
            .unwrap();
        assert_eq!(
            events,
            [
                "columns:[Some(\"v\")]",
                "row:[Integer(1)]",
                "end",
                "complete"
            ]
        );
        assert!(!connection.is_autocommit().await.unwrap());
        connection.query("SELECT 2", |_| Ok(())).await.unwrap();
        connection.close().await.unwrap();
        assert!(connection.query("SELECT 3", |_| Ok(())).await.is_err());
    });
    worker.join().unwrap();
}

#[test]
fn turso_remote_transaction_state_failures_invalidate_stream_and_redact_secrets() {
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    other.set_nonblocking(true).unwrap();
    let redirected = other.local_addr().unwrap();
    let responses = [
        "{\"baton\":\"next-secret\",\"results\":[{\"type\":\"ok\",\"response\":{\"type\":\"get_autocommit\",\"is_autocommit\":\"false\"}}]}".to_owned(),
        "{\"baton\":null,\"results\":[]}".to_owned(),
        "{\"baton\":\"next-secret\",\"results\":[{\"type\":\"error\",\"error\":{\"message\":\"fixture-token old-secret next-secret\"}}]}".to_owned(),
        format!("{{\"baton\":\"next-secret\",\"base_url\":\"http://{redirected}\",\"results\":[{{\"type\":\"ok\",\"response\":{{\"type\":\"get_autocommit\",\"is_autocommit\":true}}}}]}}"),
    ];
    for (index, response) in responses.into_iter().enumerate() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let worker = thread::spawn(move || {
            let mut query = accept(&listener);
            read_request(&mut query);
            respond(
                &mut query,
                "{\"baton\":\"old-secret\",\"base_url\":null}\n{\"type\":\"step_begin\",\"step\":0,\"cols\":[]}\n{\"type\":\"step_end\"}\n{\"type\":\"replication_index\"}\n",
            );
            let mut state = accept(&listener);
            let (_, request) = read_request(&mut state);
            assert_eq!(request["baton"], "old-secret");
            respond(&mut state, &response);
        });
        runtime().block_on(async {
            let mut connection =
                Connection::new(&format!("http://{address}"), "fixture-token".into()).unwrap();
            connection.query("BEGIN", |_| Ok(())).await.unwrap();
            let error = connection.is_autocommit().await.unwrap_err();
            assert!(!error.contains("fixture-token"), "{error}");
            assert!(!error.contains("old-secret"), "{error}");
            assert!(!error.contains("next-secret"), "{error}");
            if index == 2 {
                assert!(error.contains("[redacted]"), "{error}");
            }
            if index == 3 {
                assert!(error.contains("different origin"), "{error}");
            }
            assert!(
                connection
                    .query("SELECT 1", |_| Ok(()))
                    .await
                    .unwrap_err()
                    .contains("no longer usable")
            );
            assert!(connection.close().await.is_err());
        });
        worker.join().unwrap();
    }
    assert!(other.accept().is_err());
}

#[test]
fn turso_remote_query_reports_uncertain_write_when_state_check_fails() {
    use er_diagrams::test_support::{
        dbms::Registry, diagram::models::DatabaseSource, vault::Profile,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let worker = thread::spawn(move || {
        for index in 0..2 {
            let mut stream = accept(&listener);
            let (_, request) = read_request(&mut stream);
            assert_eq!(request["baton"].is_null(), index == 0);
            let body = if index == 0 {
                "{\"baton\":\"fixture-baton\"}\n{\"type\":\"step_begin\",\"step\":0,\"cols\":[{\"name\":\"1\"}]}\n{\"type\":\"row\",\"row\":[{\"type\":\"integer\",\"value\":\"1\"}]}\n{\"type\":\"step_end\"}\n{\"type\":\"replication_index\"}\n"
            } else {
                assert_eq!(
                    request["batch"]["steps"][0]["stmt"]["sql"],
                    "DELETE FROM parent"
                );
                "{\"baton\":\"fixture-baton\"}\n{\"type\":\"step_begin\",\"step\":0,\"cols\":[]}\n{\"type\":\"step_end\"}\n{\"type\":\"replication_index\"}\n"
            };
            respond(&mut stream, body);
        }
        let mut state = accept(&listener);
        let (_, request) = read_request(&mut state);
        assert_eq!(request["requests"][0]["type"], "get_autocommit");
        respond(&mut state, "{\"baton\":\"fixture-baton\",\"results\":[]}");
    });
    let mut profile = Profile::default();
    profile.dbms = er_diagrams::test_support::diagram::models::Dbms::TursoRemote;
    profile.host = format!("http://{address}");
    profile.port = "443".into();
    profile.database = "fixture".into();
    profile.password = "fixture-token".into();
    let source = DatabaseSource::from_profile(&profile);
    let mut backend = Registry::builtin()
        .get(profile.dbms)
        .query_backend(&source, Some(profile))
        .unwrap();
    backend.connect().unwrap();
    let result = backend.execute("DELETE FROM parent");
    assert!(result.failed);
    assert!(
        result.message.contains("may have changed the database"),
        "{}",
        result.message
    );
    assert!(
        result.message.contains("transaction may remain"),
        "{}",
        result.message
    );
    assert_eq!(result.transaction_open, None);
    backend.close();
    worker.join().unwrap();
}

#[test]
fn turso_remote_transaction_state_timeout_invalidates_stream() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let worker = thread::spawn(move || {
        let mut query = accept(&listener);
        read_request(&mut query);
        respond(
            &mut query,
            "{\"baton\":\"fixture-baton\"}\n{\"type\":\"step_begin\",\"step\":0,\"cols\":[]}\n{\"type\":\"step_end\"}\n{\"type\":\"replication_index\"}\n",
        );
        let mut state = accept(&listener);
        read_request(&mut state);
        thread::sleep(Duration::from_millis(300));
    });
    runtime().block_on(async {
        let mut connection =
            Connection::new(&format!("http://{address}"), "fixture-token".into()).unwrap();
        connection.query("BEGIN", |_| Ok(())).await.unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(100), connection.is_autocommit())
                .await
                .is_err()
        );
        assert!(
            connection
                .close()
                .await
                .unwrap_err()
                .contains("no longer usable")
        );
    });
    worker.join().unwrap();
}

#[test]
fn turso_remote_transport_rejects_cross_origin_and_invalidates_stream() {
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    other.set_nonblocking(true).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let redirected = other.local_addr().unwrap();
    let worker = thread::spawn(move || {
        let mut stream = accept(&listener);
        read_request(&mut stream);
        respond(
            &mut stream,
            &format!("{{\"baton\":\"abc\",\"base_url\":\"http://{redirected}\"}}\n"),
        );
    });
    runtime().block_on(async {
        let mut connection =
            Connection::new(&format!("http://{address}"), "fixture-token".into()).unwrap();
        let error = connection.query("SELECT 1", |_| Ok(())).await.unwrap_err();
        assert!(error.contains("different origin"), "{error}");
        assert!(!error.contains("fixture-token"));
        assert!(
            connection
                .query("SELECT 1", |_| Ok(()))
                .await
                .unwrap_err()
                .contains("no longer usable")
        );
    });
    worker.join().unwrap();
    assert!(
        other.accept().is_err(),
        "Cross-origin listener received a request"
    );
}

#[test]
fn turso_remote_transport_rejects_unsafe_urls_and_tokens() {
    for url in [
        "http://example.com",
        "https://user:pass@example.com",
        "https://example.com/path",
        "https://example.com/?token=secret",
        "https://example.com/#secret",
    ] {
        assert!(
            Connection::new(url, "fixture-token".into()).is_err(),
            "{url}"
        );
    }

    assert!(Connection::new("https://example.com", String::new()).is_err());
    assert!(Connection::new("https://example.com", "bad\r\ntoken".into()).is_err());
}

#[test]
fn turso_remote_transport_cancellation_invalidates_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let worker = thread::spawn(move || {
        let mut stream = accept(&listener);
        read_request(&mut stream);
        thread::sleep(Duration::from_millis(300));
    });
    runtime().block_on(async {
        let mut connection =
            Connection::new(&format!("http://{address}"), "fixture-token".into()).unwrap();
        let result = tokio::time::timeout(
            Duration::from_millis(100),
            connection.query("SELECT 1", |_| Ok(())),
        )
        .await;
        assert!(result.is_err());
        assert!(
            connection
                .query("SELECT 1", |_| Ok(()))
                .await
                .unwrap_err()
                .contains("no longer usable")
        );
    });
    worker.join().unwrap();
}

#[test]
fn turso_remote_transport_redacts_server_errors_and_rejects_truncation() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let worker = thread::spawn(move || {
        let mut first = accept(&listener);
        read_request(&mut first);
        respond(
            &mut first,
            "{\"baton\":\"secret-baton\",\"base_url\":null}\n\
             {\"type\":\"step_error\",\"step\":0,\"error\":\
             {\"code\":\"ERROR\",\"message\":\"fixture-token secret-baton\"}}\n",
        );
        let mut second = accept(&listener);
        read_request(&mut second);
        respond(
            &mut second,
            "{\"baton\":\"secret-baton\",\"base_url\":null}\n\
             {\"type\":\"step_begin\",\"step\":0,\"cols\":[]}\n\
             {\"type\":\"step_end\"}\n",
        );
    });
    runtime().block_on(async {
        let url = format!("http://{address}");
        let mut connection = Connection::new(&url, "fixture-token".into()).unwrap();
        let error = connection.query("SELECT 1", |_| Ok(())).await.unwrap_err();
        assert!(error.contains("[redacted]"), "{error}");
        assert!(!error.contains("fixture-token"));
        assert!(!error.contains("secret-baton"));
        let mut connection = Connection::new(&url, "fixture-token".into()).unwrap();
        let error = connection.query("SELECT 1", |_| Ok(())).await.unwrap_err();
        assert!(error.contains("completion marker"), "{error}");
    });
    worker.join().unwrap();
}

#[test]
fn turso_remote_transport_does_not_follow_http_redirects() {
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    other.set_nonblocking(true).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let redirected = other.local_addr().unwrap();
    let worker = thread::spawn(move || {
        let mut stream = accept(&listener);
        read_request(&mut stream);
        write!(
            stream,
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{redirected}/v3/cursor\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
    });
    runtime().block_on(async {
        let mut connection =
            Connection::new(&format!("http://{address}"), "fixture-token".into()).unwrap();
        assert!(
            connection
                .query("SELECT 1", |_| Ok(()))
                .await
                .unwrap_err()
                .contains("307")
        );
    });
    worker.join().unwrap();
    assert!(
        other.accept().is_err(),
        "Redirect listener received a request"
    );
}

#[test]
fn turso_remote_transport_requires_a_retained_cursor_stream() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let worker = thread::spawn(move || {
        let mut stream = accept(&listener);
        read_request(&mut stream);
        respond(
            &mut stream,
            "{\"baton\":null,\"base_url\":null}\n\
             {\"type\":\"step_begin\",\"step\":0,\"cols\":[]}\n\
             {\"type\":\"step_end\"}\n{\"type\":\"replication_index\"}\n",
        );
    });
    runtime().block_on(async {
        let mut connection =
            Connection::new(&format!("http://{address}"), "fixture-token".into()).unwrap();
        let error = connection.query("BEGIN", |_| Ok(())).await.unwrap_err();
        assert!(error.contains("did not retain its stream"), "{error}");
    });
    worker.join().unwrap();
}
