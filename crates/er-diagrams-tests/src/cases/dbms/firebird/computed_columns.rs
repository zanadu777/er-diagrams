use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::{Execute, Queryable};

#[test]
fn computed_column_result_types_are_preserved() {
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let source_path = dir.path().join("computed-source.fdb");
    let replay_path = dir.path().join("computed-replay.fdb");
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
    source.execute("CREATE TABLE COMPUTED_VALUES (ID INTEGER PRIMARY KEY, VAL INTEGER, TEXT_VALUE VARCHAR(20) CHARACTER SET UTF8 COMPUTED BY (VAL * 2), INTEGER_VALUE SMALLINT COMPUTED BY (VAL * 2), INFERRED COMPUTED BY (VAL * 2), AMOUNT DECIMAL(9,2) COMPUTED BY (VAL / 3.0))", ()).unwrap();
    source
        .execute("INSERT INTO COMPUTED_VALUES (ID, VAL) VALUES (1, 21)", ())
        .unwrap();
    let expected: Option<(String, i32, i32)> = source
        .query_first(
            "SELECT TEXT_VALUE, INTEGER_VALUE, INFERRED FROM COMPUTED_VALUES",
            (),
        )
        .unwrap();
    let catalog_sql = "SELECT TRIM(rf.RDB$FIELD_NAME), f.RDB$FIELD_TYPE, COALESCE(f.RDB$FIELD_SUB_TYPE, 0), COALESCE(f.RDB$FIELD_SCALE, 0), COALESCE(f.RDB$FIELD_PRECISION, 0), COALESCE(f.RDB$CHARACTER_LENGTH, 0), COALESCE(f.RDB$CHARACTER_SET_ID, 0) FROM RDB$RELATION_FIELDS rf JOIN RDB$FIELDS f ON f.RDB$FIELD_NAME = rf.RDB$FIELD_SOURCE WHERE rf.RDB$RELATION_NAME = 'COMPUTED_VALUES' AND f.RDB$COMPUTED_BLR IS NOT NULL ORDER BY rf.RDB$FIELD_NAME";
    let expected_types: Vec<(String, i32, i32, i32, i32, i32, i32)> =
        source.query(catalog_sql, ()).unwrap();
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(source_path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let script = system
        .script_tables(&schema, None, IdentifierQuoting::WhenNeeded)
        .unwrap();
    assert!(script.contains("TEXT_VALUE VARCHAR(20)"), "{script}");
    assert!(
        script.contains("INTEGER_VALUE SMALLINT COMPUTED BY"),
        "{script}"
    );
    let ddl = script
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut replay =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
    for statement in ddl.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        replay
            .execute(statement, ())
            .unwrap_or_else(|e| panic!("{statement}: {e}"));
    }
    replay
        .execute("INSERT INTO COMPUTED_VALUES (ID, VAL) VALUES (1, 21)", ())
        .unwrap();
    let actual: Option<(String, i32, i32)> = replay
        .query_first(
            "SELECT TEXT_VALUE, INTEGER_VALUE, INFERRED FROM COMPUTED_VALUES",
            (),
        )
        .unwrap();
    assert_eq!(actual, expected);
    let actual_types: Vec<(String, i32, i32, i32, i32, i32, i32)> =
        replay.query(catalog_sql, ()).unwrap();
    assert_eq!(actual_types, expected_types);
}

#[test]
fn typed_computed_columns_work_on_firebird_25() {
    let dir = tempfile::tempdir().unwrap();
    let source_path = dir.path().join("computed25-source.fdb");
    let replay_path = dir.path().join("computed25-replay.fdb");
    for path in [&source_path, &replay_path] {
        std::fs::write(
            path,
            include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb"),
        )
        .unwrap();
    }
    let mut source =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&source_path).unwrap();
    source.execute("CREATE TABLE COMPUTED_VALUES (ID INTEGER PRIMARY KEY, VAL INTEGER, TEXT_VALUE VARCHAR(20) COMPUTED BY (VAL * 2), INFERRED COMPUTED BY (VAL * 2))", ()).unwrap();
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(source_path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let table = schema
        .tables
        .iter()
        .find(|table| table.name == "COMPUTED_VALUES")
        .unwrap()
        .id;
    let script = system
        .script_tables(&schema, Some(table), IdentifierQuoting::WhenNeeded)
        .unwrap();
    let ddl = script
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut replay =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
    for statement in ddl.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        replay
            .execute(statement, ())
            .unwrap_or_else(|e| panic!("{statement}: {e}"));
    }
    replay
        .execute("INSERT INTO COMPUTED_VALUES (ID, VAL) VALUES (1, 21)", ())
        .unwrap();
    let values: Option<(String, i32)> = replay
        .query_first("SELECT TEXT_VALUE, INFERRED FROM COMPUTED_VALUES", ())
        .unwrap();
    assert_eq!(values, Some(("42".into(), 42)));
}
