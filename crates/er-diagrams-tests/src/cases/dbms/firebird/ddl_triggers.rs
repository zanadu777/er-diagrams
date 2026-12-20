use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::metadata::CatalogKind;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::{Execute, Queryable};

#[test]
fn every_firebird_ddl_trigger_event_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let source_path = dir.path().join("all-events-source.fdb");
    let replay_path = dir.path().join("all-events-replay.fdb");
    for path in [&source_path, &replay_path] {
        drop(
            rsfbclient::builder_native()
                .with_dyn_load(library.to_str().unwrap())
                .with_embedded()
                .user("SYSDBA")
                .db_name(path.to_str().unwrap())
                .create_database()
                .unwrap(),
        );
    }
    let events = [
        "CREATE TABLE",
        "ALTER TABLE",
        "DROP TABLE",
        "CREATE PROCEDURE",
        "ALTER PROCEDURE",
        "DROP PROCEDURE",
        "CREATE FUNCTION",
        "ALTER FUNCTION",
        "DROP FUNCTION",
        "CREATE TRIGGER",
        "ALTER TRIGGER",
        "DROP TRIGGER",
        "CREATE EXCEPTION",
        "ALTER EXCEPTION",
        "DROP EXCEPTION",
        "CREATE VIEW",
        "ALTER VIEW",
        "DROP VIEW",
        "CREATE DOMAIN",
        "ALTER DOMAIN",
        "DROP DOMAIN",
        "CREATE ROLE",
        "ALTER ROLE",
        "DROP ROLE",
        "CREATE INDEX",
        "ALTER INDEX",
        "DROP INDEX",
        "CREATE SEQUENCE",
        "ALTER SEQUENCE",
        "DROP SEQUENCE",
        "CREATE USER",
        "ALTER USER",
        "DROP USER",
        "CREATE COLLATION",
        "DROP COLLATION",
        "ALTER CHARACTER SET",
        "CREATE PACKAGE",
        "ALTER PACKAGE",
        "DROP PACKAGE",
        "CREATE PACKAGE BODY",
        "DROP PACKAGE BODY",
        "CREATE MAPPING",
        "ALTER MAPPING",
        "DROP MAPPING",
    ];
    let mut source =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&source_path).unwrap();
    for (index, event) in events.iter().enumerate() {
        let phase = if index % 2 == 0 { "BEFORE" } else { "AFTER" };
        let sql =
            format!("CREATE TRIGGER TR_{index:02} INACTIVE {phase} {event} AS BEGIN EXIT; END");
        source
            .execute(sql.as_str(), ())
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    let catalog_sql = "SELECT TRIM(RDB$TRIGGER_NAME), RDB$TRIGGER_TYPE FROM RDB$TRIGGERS WHERE RDB$TRIGGER_NAME STARTING WITH 'TR_' ORDER BY 1";
    let original: Vec<(String, i64)> = source.query(catalog_sql, ()).unwrap();
    assert_eq!(original.len(), events.len());
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(source_path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let mut replay =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
    for (index, event) in events.iter().enumerate() {
        let name = format!("TR_{index:02}");
        let script = generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::DatabaseTrigger, Some(name)),
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap();
        assert!(script.contains(event), "{script}");
        let ddl = script
            .lines()
            .filter(|line| !line.starts_with("--"))
            .collect::<Vec<_>>()
            .join("\n");
        replay
            .execute(ddl.trim().trim_end_matches(';'), ())
            .unwrap_or_else(|e| panic!("{ddl}: {e}"));
    }
    let actual: Vec<(String, i64)> = replay.query(catalog_sql, ()).unwrap();
    assert_eq!(actual, original);
}

#[test]
fn ddl_triggers_round_trip_all_events_and_large_event_masks() {
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let source_path = dir.path().join("ddl-triggers-source.fdb");
    let replay_path = dir.path().join("ddl-triggers-replay.fdb");
    for path in [&source_path, &replay_path] {
        drop(
            rsfbclient::builder_native()
                .with_dyn_load(library.to_str().unwrap())
                .with_embedded()
                .user("SYSDBA")
                .db_name(path.to_str().unwrap())
                .create_database()
                .unwrap(),
        );
    }
    let mut source =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&source_path).unwrap();
    for sql in [
        "CREATE TRIGGER TR_ANY INACTIVE BEFORE ANY DDL STATEMENT POSITION 17 SQL SECURITY DEFINER AS BEGIN EXIT; END",
        "CREATE TRIGGER TR_MULTI INACTIVE AFTER CREATE TABLE OR DROP FUNCTION OR ALTER SEQUENCE OR CREATE PACKAGE BODY OR DROP MAPPING POSITION 9 SQL SECURITY INVOKER AS BEGIN EXIT; END",
        "CREATE TRIGGER TR_CONN INACTIVE ON CONNECT POSITION 4 AS BEGIN EXIT; END",
    ] {
        source
            .execute(sql, ())
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    let sql = "SELECT TRIM(RDB$TRIGGER_NAME), RDB$TRIGGER_TYPE, RDB$TRIGGER_SEQUENCE, RDB$TRIGGER_INACTIVE, CASE WHEN RDB$SQL_SECURITY IS NULL THEN CAST(NULL AS INTEGER) WHEN RDB$SQL_SECURITY THEN 1 ELSE 0 END FROM RDB$TRIGGERS WHERE RDB$TRIGGER_NAME IN ('TR_ANY','TR_MULTI','TR_CONN') ORDER BY 1";
    type Row = (String, i64, i32, i32, Option<i32>);
    let original: Vec<Row> = source.query(sql, ()).unwrap();
    assert!(original.iter().any(|row| row.1 > i64::from(i32::MAX)));
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(source_path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let mut replay =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
    for name in ["TR_ANY", "TR_MULTI", "TR_CONN"] {
        let script = generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::DatabaseTrigger, Some(name.into())),
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap();
        if name == "TR_ANY" {
            assert!(script.contains("BEFORE ANY DDL STATEMENT"), "{script}");
        } else if name == "TR_MULTI" {
            for event in [
                "AFTER CREATE TABLE",
                "DROP FUNCTION",
                "ALTER SEQUENCE",
                "CREATE PACKAGE BODY",
                "DROP MAPPING",
            ] {
                assert!(script.contains(event), "{script}");
            }
        }
        let ddl = script
            .lines()
            .filter(|line| !line.starts_with("--"))
            .collect::<Vec<_>>()
            .join("\n");
        replay
            .execute(ddl.trim().trim_end_matches(';'), ())
            .unwrap_or_else(|e| panic!("{ddl}: {e}"));
    }
    let actual: Vec<Row> = replay.query(sql, ()).unwrap();
    assert_eq!(actual, original);
}
