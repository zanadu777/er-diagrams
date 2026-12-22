use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{Connection, types::ValueRef};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

struct TestServer {
    url: String,
    statements: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl TestServer {
    fn new(fail_columns: bool) -> Self {
        Self::with_options(fail_columns, None, false)
    }

    fn with_redirect(fail_columns: bool, redirect: Option<String>) -> Self {
        Self::with_options(fail_columns, redirect, false)
    }

    fn with_options(fail_columns: bool, redirect: Option<String>, delay_metadata: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let statements = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let recorded = statements.clone();
        let stopped = stop.clone();
        let thread = thread::spawn(move || {
            let db = Connection::open_in_memory().unwrap();
            db.execute_batch(
                "CREATE TABLE parent (id INTEGER PRIMARY KEY, code TEXT UNIQUE);
                 CREATE TABLE child (id INTEGER PRIMARY KEY, parent_id INTEGER,
                     CONSTRAINT fk_parent FOREIGN KEY (parent_id) REFERENCES parent(id));
                 CREATE VIEW parent_view AS SELECT id FROM parent;",
            )
            .unwrap();
            while !stopped.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => serve(
                        stream,
                        &db,
                        &recorded,
                        fail_columns,
                        redirect.as_deref(),
                        delay_metadata,
                    ),
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("Fixture listener failed: {error}"),
                }
            }
        });
        Self {
            url,
            statements,
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let result = self.thread.take().unwrap().join();
        if !thread::panicking() {
            result.unwrap();
        }
    }
}

fn serve(
    mut stream: TcpStream,
    db: &Connection,
    recorded: &Mutex<Vec<String>>,
    fail_columns: bool,
    redirect: Option<&str>,
    delay_metadata: bool,
) {
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut buffer = Vec::new();
    let mut chunk = [0; 4096];
    let (header_end, length) = loop {
        let n = stream.read(&mut chunk).unwrap();
        assert!(n > 0, "Incomplete fixture request headers");
        buffer.extend_from_slice(&chunk[..n]);
        if let Some(position) = buffer.windows(4).position(|part| part == b"\r\n\r\n") {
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
    while buffer.len() < header_end + length {
        let n = stream.read(&mut chunk).unwrap();
        assert!(n > 0, "Incomplete fixture request body");
        buffer.extend_from_slice(&chunk[..n]);
    }
    let header = std::str::from_utf8(&buffer[..header_end]).unwrap();
    let request: Value = serde_json::from_slice(&buffer[header_end..header_end + length]).unwrap();
    let body = if header.starts_with("POST /v3/cursor ") {
        let sql = request["batch"]["steps"][0]["stmt"]["sql"]
            .as_str()
            .unwrap();
        recorded.lock().unwrap().push(sql.into());
        if sql.trim_end_matches(';') == "SELECT 987654321"
            || (delay_metadata && sql.starts_with("PRAGMA table_list"))
        {
            thread::sleep(Duration::from_millis(750));
            return;
        }
        if fail_columns && sql.starts_with("PRAGMA table_xinfo") {
            let body = format!(
                "{}\n{}\n",
                json!({"baton": "fixture", "base_url": null}),
                json!({"type": "step_error", "step": 0, "error": {"code": "TEST_FAILURE", "message": "fixture column failure"}})
            );
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
            return;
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
            json!({"baton": "fixture", "base_url": null}),
            json!({"type": "step_begin", "step": 0, "cols": columns}),
        ];
        while let Some(row) = rows.next().unwrap() {
            let values = (0..count)
                .map(|index| match row.get_ref(index).unwrap() {
                    ValueRef::Null => json!({"type": "null"}),
                    ValueRef::Integer(value) => {
                        json!({"type": "integer", "value": value.to_string()})
                    }
                    ValueRef::Real(value) => json!({"type": "float", "value": value}),
                    ValueRef::Text(value) => {
                        json!({"type": "text", "value": std::str::from_utf8(value).unwrap()})
                    }
                    ValueRef::Blob(value) => {
                        json!({"type": "blob", "base64": STANDARD.encode(value)})
                    }
                })
                .collect::<Vec<_>>();
            entries.push(json!({"type": "row", "row": values}));
        }
        entries
            .push(json!({"type": "step_end", "affected_row_count": 0, "last_insert_rowid": null}));
        entries
            .into_iter()
            .map(|entry| format!("{entry}\n"))
            .collect::<String>()
    } else {
        assert!(header.starts_with("POST /v3/pipeline "));
        let requests = request["requests"].as_array().unwrap();
        let results = requests.iter().map(|request| {
            let response = match request["type"].as_str().unwrap() {
                "batch" => {
                    let sql = request["batch"]["steps"][0]["stmt"]["sql"].as_str().unwrap();
                    recorded.lock().unwrap().push(sql.into());
                    db.execute_batch(sql).unwrap();
                    json!({"type": "batch", "result": {"step_results": [{"cols": [], "rows": [], "affected_row_count": 0, "last_insert_rowid": null}], "step_errors": [null]}})
                }
                "describe" => {
                    let sql = request["sql"].as_str().unwrap();
                    let stmt = db.prepare(sql).unwrap();
                    let cols = stmt.column_names().iter().map(|name| json!({"name": name, "decltype": null})).collect::<Vec<_>>();
                    json!({"type": "describe", "result": {"params": [], "cols": cols, "is_explain": false, "is_readonly": true}})
                }
                "get_autocommit" => json!({"type": "get_autocommit", "is_autocommit": db.is_autocommit()}),
                "close" => json!({"type": "close"}),
                other => panic!("Unexpected fixture request: {other}"),
            };
            json!({"type": "ok", "response": response})
        }).collect::<Vec<_>>();
        json!({"baton": "fixture", "base_url": redirect, "results": results}).to_string()
    };
    write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
}

#[test]
fn libsql_remote_schema_uses_transactional_metadata_reader() {
    let server = TestServer::new(false);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let preview = runtime.block_on(async {
        let db = libsql::Builder::new_remote(server.url.clone(), "fixture-token".into())
            .build()
            .await
            .unwrap();
        let connection = db.connect().unwrap();
        er_diagrams::test_support::dbms::libsql::import_connection(&connection)
            .await
            .unwrap()
    });
    assert_eq!(preview.tables.len(), 2);
    assert_eq!(preview.links.len(), 1);
    assert_eq!(preview.views[0].name, "parent_view");
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let child = schema
        .tables
        .iter()
        .find(|table| table.name == "child")
        .unwrap();
    assert_eq!(
        child
            .native
            .as_ref()
            .unwrap()
            .foreign_keys
            .values()
            .next()
            .unwrap()
            .name,
        "fk_parent"
    );
    preview.require_complete().unwrap();
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let script = registry
        .get(er_diagrams::test_support::diagram::models::Dbms::LibSql)
        .script_tables(
            &schema,
            None,
            er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting::Always,
        )
        .unwrap();
    assert!(script.contains("CREATE TABLE parent"));
    let statements = server.statements.lock().unwrap();
    assert_eq!(statements.first().unwrap().trim_end_matches(';'), "BEGIN");
    assert_eq!(statements.last().unwrap().trim_end_matches(';'), "ROLLBACK");
}

#[test]
fn libsql_remote_schema_rolls_back_after_metadata_error() {
    let server = TestServer::new(true);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let error = runtime.block_on(async {
        let db = libsql::Builder::new_remote(server.url.clone(), "fixture-token".into())
            .build()
            .await
            .unwrap();
        let connection = db.connect().unwrap();
        match er_diagrams::test_support::dbms::libsql::import_connection(&connection).await {
            Ok(_) => panic!("Metadata error was not returned"),
            Err(error) => error,
        }
    });
    assert!(error.contains("fixture column failure"), "{error}");
    let statements = server.statements.lock().unwrap();
    assert_eq!(statements.last().unwrap().trim_end_matches(';'), "ROLLBACK");
}

fn profile(server: &TestServer) -> er_diagrams::test_support::vault::Profile {
    let mut profile = er_diagrams::test_support::vault::Profile::default();
    profile.dbms = er_diagrams::test_support::diagram::models::Dbms::LibSql;
    profile.name = "fixture".into();
    profile.host = server.url.clone();
    profile.port = "443".into();
    profile.database = "fixture database".into();
    profile.password = "fixture-token".into();
    profile.windows_auth = false;
    profile
}

#[test]
fn libsql_registry_import_query_and_source_persistence() {
    use er_diagrams::test_support::{dbms::Registry, diagram::models::DatabaseSource};
    let server = TestServer::new(false);
    let profile = profile(&server);
    let source = DatabaseSource::from_profile(&profile);
    let serialized = serde_json::to_string(&source).unwrap();
    assert!(!serialized.contains("fixture-token"));
    assert_eq!(
        serde_json::from_str::<DatabaseSource>(&serialized).unwrap(),
        source
    );
    let registry = Registry::builtin();
    let preview = registry.read_source(&source, Some(&profile)).unwrap();
    assert_eq!(preview.tables.len(), 2);
    assert_eq!(preview.links.len(), 1);
    preview.require_complete().unwrap();
    assert_eq!(
        registry.get(profile.dbms).list_databases(&profile).unwrap(),
        vec!["fixture database"]
    );
    let mut backend = registry
        .get(profile.dbms)
        .query_backend(&source, Some(profile))
        .unwrap();
    backend.connect().unwrap();
    let result = backend.execute("SELECT id, code FROM parent");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].columns, vec!["id", "code"]);
    assert!(backend.execute("SELECT 1; DELETE FROM parent").failed);
    let result = backend.execute("INSERT INTO parent VALUES (1, 'sample')");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(false));
    let result = backend.execute("SELECT id FROM parent NOT INDEXED");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows, vec![vec!["1"]]);
    assert!(
        backend
            .execute("SELECT id FROM parent NOT INDEXED; DELETE FROM parent")
            .failed
    );
    let result = backend.execute("BEGIN");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(true));
    let result = backend.execute("UPDATE parent SET code = 'changed' WHERE id = 1");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(true));
    let result = backend.execute("SELECT code FROM parent WHERE id = 1");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, None);
    assert_eq!(result.sets[0].rows, vec![vec!["changed"]]);
    let result = backend.execute("ROLLBACK");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(false));
    let result = backend.execute("SELECT code FROM parent WHERE id = 1");
    assert_eq!(result.sets[0].rows, vec![vec!["sample"]]);
    let result = backend.execute("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < 10001) SELECT i FROM n");
    assert!(!result.failed, "{}", result.message);
    assert!(result.truncated);
    assert_eq!(
        result.sets[0].rows.len(),
        er_diagrams::test_support::dbms::query::MAX_ROWS
    );
    let result = backend.execute("SELECT COUNT(*) FROM parent");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows, vec![vec!["1"]]);
    backend.close();
}

#[test]
fn libsql_timeout_closes_connection_and_allows_reconnect() {
    let server = TestServer::new(false);
    let mut backend = er_diagrams::test_support::dbms::libsql::test_query_backend(
        profile(&server),
        Duration::from_millis(150),
    );
    backend.connect().unwrap();
    let result = backend.execute("SELECT 987654321");
    assert!(
        result.failed,
        "result: {}; statements: {:?}",
        result.message,
        server.statements.lock().unwrap()
    );
    assert!(result.message.contains("timed out"), "{}", result.message);
    let result = backend.execute("SELECT 1");
    assert!(result.failed);
    assert!(
        result.message.contains("Not connected"),
        "{}",
        result.message
    );
    backend.connect().unwrap();
    let result = backend.execute("SELECT 1");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows, vec![vec!["1"]]);
}

#[test]
fn libsql_import_timeout_reports_possible_server_transaction() {
    let server = TestServer::with_options(false, None, true);
    let error = match er_diagrams::test_support::dbms::libsql::test_import_with_timeout(
        &profile(&server),
        Duration::from_millis(150),
    ) {
        Ok(_) => panic!("A delayed metadata request should time out"),
        Err(error) => error,
    };
    assert!(error.contains("timed out"), "{error}");
    assert!(error.contains("transaction may remain open"), "{error}");
    assert!(!error.contains("fixture-token"));
    let statements = server.statements.lock().unwrap();
    assert_eq!(statements.first().unwrap().trim_end_matches(';'), "BEGIN");
    assert!(
        statements
            .iter()
            .any(|sql| sql.starts_with("PRAGMA table_list"))
    );
}

#[test]
fn libsql_rejects_cross_origin_baton_redirect() {
    use er_diagrams::test_support::{dbms::Registry, diagram::models::DatabaseSource};
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    other.set_nonblocking(true).unwrap();
    let server = TestServer::with_redirect(
        false,
        Some(format!("http://{}", other.local_addr().unwrap())),
    );
    let profile = profile(&server);
    let source = DatabaseSource::from_profile(&profile);
    let mut backend = Registry::builtin()
        .get(profile.dbms)
        .query_backend(&source, Some(profile))
        .unwrap();
    let error = backend.connect().unwrap_err();
    assert!(!error.contains("fixture-token"));
    assert!(
        other.accept().is_err(),
        "The token must not be sent to a different origin"
    );
}

#[test]
fn libsql_rejects_unsafe_urls() {
    let server = TestServer::new(false);
    let mut profile = profile(&server);
    for url in [
        "http://example.com",
        "https://user:secret@example.com",
        "https://example.com/?token=secret",
        "https://example.com/path",
        "https://example.com/#secret",
    ] {
        profile.host = url.into();
        let error =
            er_diagrams::test_support::dbms::libsql::validate_profile(&profile).unwrap_err();
        assert!(!error.contains("secret"));
    }
}

#[test]
fn libsql_connection_file_roundtrip() {
    use er_diagrams::test_support::editor::connection_file;
    let server = TestServer::new(false);
    let profile = profile(&server);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("connections.toml");
    connection_file::export(&[profile.clone()], &path).unwrap();
    let contents = std::fs::read_to_string(path).unwrap();
    assert!(contents.contains("plaintext passwords"));
    let restored = connection_file::parse(&contents).unwrap();
    assert_eq!(restored.len(), 1);
    assert!(connection_file::same_profile(&profile, &restored[0]));
}
