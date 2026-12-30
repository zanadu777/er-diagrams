use er_diagrams::test_support::{
    dbms,
    ddl::identifier_quoting::IdentifierQuoting,
    diagram::models::{DatabaseSource, Dbms, PgSslMode},
    vault::Profile,
};

#[test]
fn clickhouse_database_creation_is_separate_and_rejects_unsupported_models() {
    use er_diagrams::test_support::diagram::{Diagram, models::Schema};
    let registry = dbms::Registry::builtin();
    let system = registry.get(Dbms::ClickHouse);
    assert!(system.database_creation_note().unwrap().contains("not database-wide"));
    let mut diagram = Diagram::new();
    diagram.add_table();
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.tables = diagram.tables;
    let sql = system.database_creation_script("analytics db", &Default::default(), &schema, "CREATE TABLE t (x Int64);\rSELECT 1;").unwrap().unwrap();
    assert!(sql.contains("CREATE DATABASE `analytics db`;"), "{sql}");
    assert!(sql.contains("-- CREATE TABLE t (x Int64);\n-- SELECT 1;"), "{sql}");
    assert!(sql.contains("execute each statement separately"), "{sql}");
    assert!(!sql.lines().any(|line| line.starts_with("CREATE TABLE") || line.starts_with("SELECT")));
    assert!(system.database_creation_script("db", &[("encoding".into(), "UTF8".into())].into_iter().collect(), &schema, "").is_err());
    for name in ["", "bad`name", "bad\\name", "bad\nname"] {
        assert!(system.database_creation_script(name, &Default::default(), &schema, "").is_err());
    }
    let mut qualified = schema.clone();
    qualified.tables[0].schema_name = Some("other".into());
    assert!(system.database_creation_script("db", &Default::default(), &qualified, "").unwrap_err().contains("qualifiers"));
    qualified.tables[0].schema_name = None;
    qualified.tables[0].native = Some(Default::default());
    assert!(system.database_creation_script("db", &Default::default(), &qualified, "").unwrap_err().contains("imported tables"));
    schema.views.push(er_diagrams::test_support::diagram::models::DatabaseView {
        name: "v".into(), schema_name: None, definition: None,
        postgres_materialized: None, sql_server: None, triggers: Vec::new(),
    });
    assert!(system.database_creation_script("db", &Default::default(), &schema, "").unwrap_err().contains("views"));
}

#[test]
fn clickhouse_database_creation_script_runs_as_one_http_statement() {
    use std::{io::{Read, Write}, net::TcpListener, time::{Duration, Instant}};
    use er_diagrams::test_support::diagram::models::Schema;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let worker = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut statements = Vec::new();
        while statements.len() < 2 && Instant::now() < deadline {
            let (mut stream, _) = match listener.accept() {
                Ok(connection) => connection,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                }
                Err(error) => panic!("HTTP listener: {error}"),
            };
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut request = Vec::new();
            let (header_end, length) = loop {
                let mut buf = [0; 4096];
                let count = stream.read(&mut buf).unwrap();
                assert!(count > 0);
                request.extend_from_slice(&buf[..count]);
                if let Some(pos) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                    let header = String::from_utf8_lossy(&request[..pos]);
                    let length = header.lines().find_map(|line| {
                        line.to_ascii_lowercase().strip_prefix("content-length:")
                            .map(|value| value.trim().parse::<usize>().unwrap())
                    }).unwrap();
                    break (pos + 4, length);
                }
            };
            while request.len() < header_end + length {
                let mut buf = [0; 4096];
                let count = stream.read(&mut buf).unwrap();
                assert!(count > 0);
                request.extend_from_slice(&buf[..count]);
            }
            statements.push(String::from_utf8(request[header_end..header_end + length].to_vec()).unwrap());
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        }
        statements
    });
    let registry = dbms::Registry::builtin();
    let system = registry.get(Dbms::ClickHouse);
    let schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let script = system.database_creation_script("analytics db", &Default::default(), &schema, "CREATE TABLE t (x Int64);").unwrap().unwrap();
    let mut profile = Profile::default();
    profile.dbms = Dbms::ClickHouse;
    profile.host = "127.0.0.1".into();
    profile.port = port.to_string();
    profile.database = "existing".into();
    profile.username = "test".into();
    profile.ssl_mode = PgSslMode::Disable;
    let source = DatabaseSource::from_profile(&profile);
    let mut backend = system.query_backend(&source, Some(profile)).unwrap();
    backend.connect().unwrap();
    let result = backend.execute(&script);
    let statements = worker.join().unwrap();
    assert!(!result.failed, "{}", result.message);
    assert_eq!(statements.len(), 2);
    assert!(statements[1].contains("CREATE DATABASE `analytics db`;"));
    assert!(statements[1].contains("-- CREATE TABLE t (x Int64)"));
}

fn metadata_fixture(
    tables: serde_json::Value,
    columns: serde_json::Value,
) -> (Profile, std::thread::JoinHandle<()>) {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let worker = std::thread::spawn(move || {
        for (expected, rows) in [("system.tables", tables), ("system.columns", columns)] {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
            let mut request = Vec::new();
            let (header_end, length) = loop {
                let mut buf = [0; 4096];
                let count = stream.read(&mut buf).unwrap();
                assert!(count > 0);
                request.extend_from_slice(&buf[..count]);
                if let Some(pos) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                    let header = String::from_utf8_lossy(&request[..pos]);
                    let length = header.lines().find_map(|line| {
                        line.to_ascii_lowercase().strip_prefix("content-length:")
                            .map(|value| value.trim().parse::<usize>().unwrap())
                    }).unwrap();
                    break (pos + 4, length);
                }
            };
            while request.len() < header_end + length {
                let mut buf = [0; 4096];
                let count = stream.read(&mut buf).unwrap();
                assert!(count > 0);
                request.extend_from_slice(&buf[..count]);
            }
            let sql = std::str::from_utf8(&request[header_end..header_end + length]).unwrap();
            assert!(sql.contains(expected), "{sql}");
            let body = serde_json::json!({"data": rows}).to_string();
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
        }
    });
    let mut profile = Profile::default();
    profile.dbms = Dbms::ClickHouse;
    profile.host = "127.0.0.1".into();
    profile.port = port.to_string();
    profile.database = "analytics".into();
    profile.username = "test".into();
    profile.ssl_mode = PgSslMode::Disable;
    (profile, worker)
}

#[test]
fn clickhouse_imports_empty_and_view_only_databases() {
    use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};

    let registry = dbms::Registry::builtin();
    let system = registry.get(Dbms::ClickHouse);
    for (tables, columns, view_count) in [
        (serde_json::json!([]), serde_json::json!([]), 0),
        (
            serde_json::json!([{"name":"v","engine":"View","create_table_query":"CREATE VIEW analytics.v AS SELECT 1 AS n"}]),
            serde_json::json!([{"table":"v","name":"n","type":"UInt8"}]),
            1,
        ),
    ] {
        let (profile, worker) = metadata_fixture(tables, columns);
        let source = DatabaseSource::from_profile(&profile);
        let mut preview = system.import(&source, Some(&profile)).unwrap();
        preview.require_complete().unwrap();
        assert!(preview.tables.is_empty());
        assert!(preview.plan().is_err());
        assert!(preview.database_plan().unwrap().tables.is_empty());
        let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
        assert_eq!(schema.views.len(), view_count);
        if view_count != 0 {
            let sql = generate(&schema, system, &ObjectScript::Views, IdentifierQuoting::Always).unwrap();
            assert!(sql.contains("CREATE VIEW analytics.v AS SELECT 1 AS n"));
        }
        preview.selected.push(false);
        assert!(preview.database_plan().is_err());
        worker.join().unwrap();
    }
}

#[test]
fn clickhouse_rejects_incomplete_empty_and_view_only_snapshots() {
    let registry = dbms::Registry::builtin();
    let system = registry.get(Dbms::ClickHouse);
    for (tables, columns, warning) in [
        (
            serde_json::json!([]),
            serde_json::json!([{"table":"vanished","name":"n","type":"UInt8"}]),
            "vanished",
        ),
        (
            serde_json::json!([{"name":"v","engine":"View","create_table_query":null}]),
            serde_json::json!([]),
            "no readable definition",
        ),
        (
            serde_json::json!([{"name":"t","engine":"MergeTree","create_table_query":"CREATE TABLE t (n UInt8) ENGINE = MergeTree ORDER BY n"}]),
            serde_json::json!([]),
            "no readable column metadata",
        ),
    ] {
        let (profile, worker) = metadata_fixture(tables, columns);
        let preview = system.import(&DatabaseSource::from_profile(&profile), Some(&profile)).unwrap();
        assert!(preview.require_complete().unwrap_err().contains(warning));
        worker.join().unwrap();
    }
}

#[test]
#[ignore = "requires an automatically unlocked vault with a saved ClickHouse connection"]
fn clickhouse_saved_server_read_only_import() {
    use er_diagrams::test_support::editor::explorer::physical_schema;
    let profile = saved_clickhouse_profile();
    let registry = dbms::Registry::builtin();
    let system = registry.get(Dbms::ClickHouse);
    let databases = system.list_databases(&profile).expect("list ClickHouse databases");
    let mut inspected = 0;
    let mut empty = 0;
    let mut views_only = 0;
    let mut incomplete = 0;
    for database in databases.iter()
        .filter(|name| !matches!(name.to_ascii_lowercase().as_str(), "system" | "information_schema"))
        .take(32)
    {
        let mut profile = profile.clone();
        profile.database = database.clone();
        let source = DatabaseSource::from_profile(&profile);
        let preview = system.import(&source, Some(&profile)).expect("import ClickHouse schema");
        inspected += 1;
        if preview.tables.is_empty() {
            if preview.views.is_empty() { empty += 1; } else { views_only += 1; }
        }
        if preview.require_complete().is_err() {
            incomplete += 1;
        }
        let schema = physical_schema(&preview).expect("construct ClickHouse physical snapshot");
        assert_eq!(schema.tables.len(), preview.tables.len());
        assert_eq!(schema.views.len(), preview.views.len());
        if let Some(table) = schema.tables.iter().find(|table| {
            table.native.as_ref().is_some_and(|native| native.unsupported.is_empty())
        }) {
            let sql = system.script_tables(&schema, Some(table.id), IdentifierQuoting::Always)
                .expect("script an unchanged imported ClickHouse table");
            assert!(sql.to_ascii_uppercase().contains("CREATE TABLE"));
        }
        if let Some(view) = schema.views.iter().find(|view| {
            view.definition.as_deref().is_some_and(|sql| !sql.trim().is_empty())
        }) {
            let sql = system.script_stored_view(view, IdentifierQuoting::Always)
                .expect("script an imported ClickHouse view");
            assert!(!sql.trim().is_empty());
        }
    }
    assert!(inspected > 0, "no non-system ClickHouse databases were visible");
    println!("Inspected {inspected} databases: {empty} empty, {views_only} view-only, {incomplete} incomplete.");
}

fn saved_clickhouse_profile() -> Profile {
    use er_diagrams::test_support::vault::Vault;
    let path = std::env::var_os("ER_DIAGRAMS_TEST_VAULT")
        .expect("set ER_DIAGRAMS_TEST_VAULT to the automatically unlocked vault path");
    let vault = Vault::unlock(std::path::Path::new(&path), None).expect("unlock saved connections");
    let name = std::env::var("ER_DIAGRAMS_TEST_CLICKHOUSE_PROFILE").ok();
    let profiles: Vec<_> = vault.profiles.iter()
        .filter(|profile| profile.dbms == Dbms::ClickHouse)
        .filter(|profile| name.as_ref().is_none_or(|name| profile.name == *name))
        .collect();
    assert_eq!(profiles.len(), 1, "select exactly one saved ClickHouse connection with ER_DIAGRAMS_TEST_CLICKHOUSE_PROFILE");
    profiles[0].clone()
}

#[test]
#[ignore = "creates and drops an isolated ClickHouse database using a saved connection"]
fn clickhouse_saved_server_empty_and_view_only_round_trip() -> Result<(), String> {
    use er_diagrams::test_support::editor::explorer::physical_schema;

    let mut admin = saved_clickhouse_profile();
    admin.database.clear();
    let execute = |profile: &Profile, sql: &str| {
        dbms::clickhouse::transport::execute_for_test(profile, sql).and_then(|bytes| {
            String::from_utf8(bytes).map_err(|error| format!("Invalid ClickHouse response: {error}"))
        })
    };
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    let database = format!("er_diagrams_verify_{}_{timestamp}", std::process::id());
    execute(&admin, &format!("CREATE DATABASE `{database}` ENGINE = Atomic"))
        .map_err(|error| format!("Could not create temporary database '{database}'; check whether it was created before retrying: {error}"))?;

    let uuid_sql = format!(
        "SELECT toString(uuid) FROM system.databases WHERE name = '{database}' FORMAT TSV"
    );
    let uuid = execute(&admin, &uuid_sql).map_err(|error| {
        format!("Could not identify temporary database '{database}'; manual cleanup may be required: {error}")
    })?;
    let uuid = uuid.trim();
    if uuid.is_empty() || uuid == "00000000-0000-0000-0000-000000000000" {
        return Err(format!("Temporary database '{database}' has no usable UUID; manual cleanup is required."));
    }

    let registry = dbms::Registry::builtin();
    let system = registry.get(Dbms::ClickHouse);
    let result = (|| -> Result<(), String> {
        let mut profile = admin.clone();
        profile.database = database.clone();
        let source = DatabaseSource::from_profile(&profile);
        let preview = system.import(&source, Some(&profile))?;
        preview.require_complete()?;
        if !preview.tables.is_empty() || !preview.views.is_empty() {
            return Err("The new ClickHouse database was not empty.".into());
        }
        physical_schema(&preview)?;

        execute(&profile, &format!("CREATE VIEW `{database}`.`sample_view` AS SELECT 1 AS value"))?;
        let preview = system.import(&source, Some(&profile))?;
        preview.require_complete()?;
        if !preview.tables.is_empty() || preview.views.len() != 1
            || preview.views[0].name != "sample_view"
        {
            return Err("The ClickHouse view-only import returned unexpected objects.".into());
        }
        let schema = physical_schema(&preview)?;
        let script = system.script_stored_view(&schema.views[0], IdentifierQuoting::Always)?;
        execute(&profile, &format!("DROP VIEW `{database}`.`sample_view`"))?;
        execute(&profile, &script)?;
        let recreated = system.import(&source, Some(&profile))?;
        recreated.require_complete()?;
        if !recreated.tables.is_empty() || recreated.views.len() != 1
            || recreated.views[0].name != "sample_view"
        {
            return Err("The recreated ClickHouse view was not imported correctly.".into());
        }
        let value = execute(&profile, &format!("SELECT value FROM `{database}`.`sample_view` FORMAT TSV"))?;
        if value.trim() != "1" {
            return Err("The recreated ClickHouse view returned an unexpected result.".into());
        }
        let mut query = system.query_backend(&source, Some(profile.clone()))
            .ok_or("The ClickHouse query backend is unavailable.")?;
        query.connect()?;
        let result = query.execute("SELECT value FROM sample_view");
        query.close();
        if result.failed
            || result.sets.first().and_then(|set| set.rows.first()).map(Vec::as_slice)
                != Some(&["1".to_owned()][..])
        {
            return Err(format!("The ClickHouse query backend returned an unexpected result: {}", result.message));
        }

        execute(&profile, &format!(
            "CREATE TABLE `{database}`.`sample_table` (id UInt64, label Nullable(String) DEFAULT 'sample', derived UInt64 MATERIALIZED id + 1) ENGINE = MergeTree ORDER BY id"
        ))?;
        let columns_sql = format!(
            "SELECT name, type, default_kind, default_expression FROM system.columns WHERE database = '{database}' AND table = 'sample_table' ORDER BY position FORMAT TSV"
        );
        let table_sql = format!(
            "SELECT engine, sorting_key FROM system.tables WHERE database = '{database}' AND name = 'sample_table' FORMAT TSV"
        );
        let columns_before = execute(&profile, &columns_sql)?;
        let table_before = execute(&profile, &table_sql)?;
        let preview = system.import(&source, Some(&profile))?;
        preview.require_complete()?;
        let schema = physical_schema(&preview)?;
        let table = schema.tables.iter().find(|table| table.name == "sample_table")
            .ok_or("The ClickHouse table was not imported.")?;
        if table.columns.len() != 3 {
            return Err("The ClickHouse table has an unexpected number of imported columns.".into());
        }
        let script = system.script_tables(&schema, Some(table.id), IdentifierQuoting::Always)?;
        execute(&profile, &format!("DROP TABLE `{database}`.`sample_table` SYNC"))?;
        execute(&profile, &script)?;
        if execute(&profile, &columns_sql)? != columns_before
            || execute(&profile, &table_sql)? != table_before
        {
            return Err("Recreated ClickHouse table metadata differs from the original.".into());
        }
        Ok(())
    })();

    let cleanup = (|| -> Result<(), String> {
        let current_uuid = execute(&admin, &uuid_sql)?;
        if current_uuid.trim() != uuid {
            return Err("The temporary database identity changed; refusing to remove it.".into());
        }
        let unknown = execute(&admin, &format!(
            "SELECT count() FROM system.tables WHERE database = '{database}' AND name NOT IN ('sample_view', 'sample_table') FORMAT TSV"
        ))?;
        if unknown.trim() != "0" {
            return Err("The temporary database contains unexpected objects; refusing to remove it.".into());
        }
        execute(&admin, &format!("DROP DATABASE `{database}` SYNC"))?;
        Ok(())
    })();
    match (result, cleanup) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(error), Ok(())) => Err(error),
        (Ok(()), Err(cleanup)) => Err(format!("Temporary database '{database}' requires manual cleanup: {cleanup}")),
        (Err(error), Err(cleanup)) => Err(format!("{error}; temporary database '{database}' requires manual cleanup: {cleanup}")),
    }
}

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
                r#"{"data":[{"name":"events","engine":"MergeTree","create_table_query":"CREATE TABLE analytics.events (id UInt64, name Nullable(String)) ENGINE = MergeTree ORDER BY id"},{"name":"empty_ddl","engine":"MergeTree","create_table_query":""},{"name":"events_view","engine":"View","create_table_query":"CREATE VIEW analytics.events_view AS SELECT id FROM analytics.events"},{"name":"empty_view","engine":"View","create_table_query":null}]}"#
            } else if sql.contains("system.columns") {
                r#"{"data":[{"table":"events","name":"id","type":"UInt64"},{"table":"events","name":"name","type":"Nullable(String)"},{"table":"empty_ddl","name":"id","type":"UInt64"}]}"#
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
    assert_eq!(preview.tables.len(), 2);
    assert_eq!(preview.views.len(), 2);
    assert!(preview.links.is_empty());
    assert!(preview.tables[0].columns.iter().all(|c| !c.primary_key));
    assert!(preview.tables[0].columns[1].nullable);
    assert_eq!(preview.native_types[0], ["UInt64", "Nullable(String)"]);
    assert!(
        preview
            .warnings
            .iter()
            .any(|warning| warning.contains("empty_ddl") && warning.contains("definition"))
    );
    assert!(
        preview
            .warnings
            .iter()
            .any(|warning| warning.contains("empty_view") && warning.contains("definition"))
    );
    assert!(preview.require_complete().is_err());
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let events = schema
        .tables
        .iter()
        .find(|table| table.name == "events")
        .unwrap();
    let empty_ddl = schema
        .tables
        .iter()
        .find(|table| table.name == "empty_ddl")
        .unwrap();
    assert!(
        system
            .script_tables(&schema, Some(empty_ddl.id), IdentifierQuoting::WhenNeeded)
            .is_err()
    );
    let script = system
        .script_tables(&schema, Some(events.id), IdentifierQuoting::WhenNeeded)
        .unwrap();
    assert!(script.contains("ENGINE = MergeTree ORDER BY id"));
    let mut changed = schema.clone();
    changed
        .tables
        .iter_mut()
        .find(|table| table.name == "events")
        .unwrap()
        .columns[0]
        .name
        .push_str("_changed");
    assert!(
        system
            .script_tables(&changed, Some(events.id), IdentifierQuoting::WhenNeeded)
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
