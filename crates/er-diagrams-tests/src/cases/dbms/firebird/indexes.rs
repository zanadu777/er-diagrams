use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::{Dbms, Schema};
use rsfbclient::{Execute, Queryable};

#[test]
fn firebird5_partial_indexes_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let source_path = dir.path().join("partial-source.fdb");
    let replay_path = dir.path().join("partial-replay.fdb");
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
        "CREATE TABLE ITEMS (ID INTEGER PRIMARY KEY, CODE INTEGER, ACTIVE INTEGER)",
        "CREATE UNIQUE INDEX IX_ACTIVE_CODE ON ITEMS (CODE) WHERE ACTIVE = 1",
        "CREATE DESCENDING INDEX IX_ACTIVE_PAIR ON ITEMS (CODE, ACTIVE) WHERE CODE IS NOT NULL",
        "CREATE INDEX IX_ACTIVE_EXPR ON ITEMS COMPUTED BY (CODE + 1) WHERE ACTIVE = 1",
        "CREATE INDEX \"Mixed Index\" ON ITEMS (CODE)",
        "ALTER INDEX IX_ACTIVE_PAIR INACTIVE",
        "CREATE TABLE FILTER_ONLY (ID INTEGER PRIMARY KEY, CODE INTEGER, FLAG INTEGER)",
        "CREATE INDEX IX_FILTER_ONLY ON FILTER_ONLY (CODE) WHERE FLAG = 1",
    ] {
        source
            .execute(sql, ())
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(source_path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let mut schema: Schema =
        serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    let items = schema
        .tables
        .iter()
        .find(|table| table.name == "ITEMS")
        .unwrap()
        .id;
    let filtered = schema
        .tables
        .iter()
        .find(|table| table.name == "FILTER_ONLY")
        .unwrap()
        .id;
    let one = generate(
        &schema,
        system,
        &ObjectScript::Index(items, Some("IX_ACTIVE_PAIR".into())),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(one.contains("CREATE DESCENDING INDEX IX_ACTIVE_PAIR"));
    assert!(one.contains("ALTER INDEX IX_ACTIVE_PAIR INACTIVE;"));
    assert!(!one.contains("CREATE TABLE"));
    assert!(!one.contains("IX_ACTIVE_CODE"));
    let quoted = generate(
        &schema,
        system,
        &ObjectScript::Index(items, Some("Mixed Index".into())),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(quoted.contains("CREATE INDEX \"Mixed Index\" ON ITEMS (CODE);"));
    let group = generate(
        &schema,
        system,
        &ObjectScript::Indexes(Some(items)),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(group.contains("IX_ACTIVE_CODE") && group.contains("IX_ACTIVE_EXPR"));
    assert!(!group.contains("IX_FILTER_ONLY"));
    let all = generate(
        &schema,
        system,
        &ObjectScript::Indexes(None),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(all.contains("IX_FILTER_ONLY"));
    assert!(
        generate(
            &schema,
            system,
            &ObjectScript::Index(items, Some("MISSING".into())),
            IdentifierQuoting::WhenNeeded
        )
        .is_err()
    );
    assert!(
        generate(
            &schema,
            system,
            &ObjectScript::Indexes(Some(u64::MAX)),
            IdentifierQuoting::WhenNeeded
        )
        .is_err()
    );
    let separate_path = dir.path().join("indexes-only.fdb");
    let mut separate = rsfbclient::builder_native()
        .with_dyn_load(library.to_str().unwrap())
        .with_embedded()
        .user("SYSDBA")
        .db_name(separate_path.to_str().unwrap())
        .create_database()
        .unwrap();
    separate
        .execute(
            "CREATE TABLE ITEMS (ID INTEGER PRIMARY KEY, CODE INTEGER, ACTIVE INTEGER)",
            (),
        )
        .unwrap();
    separate
        .execute(
            "CREATE TABLE FILTER_ONLY (ID INTEGER PRIMARY KEY, CODE INTEGER, FLAG INTEGER)",
            (),
        )
        .unwrap();
    let ddl = all
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
    for statement in ddl.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        separate
            .execute(statement, ())
            .unwrap_or_else(|e| panic!("{statement}: {e}"));
    }
    let count: Option<(i64,)> = separate.query_first("SELECT COUNT(*) FROM RDB$INDICES WHERE RDB$INDEX_NAME IN ('IX_ACTIVE_CODE','IX_ACTIVE_PAIR','IX_ACTIVE_EXPR','IX_FILTER_ONLY','Mixed Index')", ()).unwrap();
    assert_eq!(count, Some((5,)));
    let mut incomplete = schema.clone();
    incomplete
        .tables
        .iter_mut()
        .find(|table| table.id == items)
        .unwrap()
        .native
        .as_mut()
        .unwrap()
        .unsupported
        .push("missing index metadata".into());
    let error = generate(
        &incomplete,
        system,
        &ObjectScript::Indexes(Some(items)),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap_err();
    assert!(error.contains("missing index metadata"), "{error}");
    let script = system
        .script_tables(&schema, None, IdentifierQuoting::WhenNeeded)
        .unwrap();
    for expected in [
        "CREATE UNIQUE INDEX IX_ACTIVE_CODE ON ITEMS (CODE) WHERE ACTIVE = 1;",
        "CREATE DESCENDING INDEX IX_ACTIVE_PAIR ON ITEMS (CODE, ACTIVE) WHERE CODE IS NOT NULL;",
        "CREATE INDEX IX_ACTIVE_EXPR ON ITEMS COMPUTED BY (CODE + 1) WHERE ACTIVE = 1;",
        "CREATE INDEX IX_FILTER_ONLY ON FILTER_ONLY (CODE) WHERE FLAG = 1;",
        "ALTER INDEX IX_ACTIVE_PAIR INACTIVE;",
    ] {
        assert!(script.contains(expected), "Missing {expected}:\n{script}");
    }
    let mut replay =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
    let ddl = script
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
    for statement in ddl.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        replay
            .execute(statement, ())
            .unwrap_or_else(|e| panic!("{statement}: {e}"));
    }
    let indexes: Vec<(String, Option<String>, i32)> = replay.query(
        "SELECT TRIM(RDB$INDEX_NAME), RDB$CONDITION_SOURCE, COALESCE(RDB$INDEX_INACTIVE, 0) FROM RDB$INDICES WHERE RDB$INDEX_NAME STARTING WITH 'IX_ACTIVE_' ORDER BY RDB$INDEX_NAME",
        (),
    ).unwrap();
    assert_eq!(indexes.len(), 3);
    assert!(
        indexes
            .iter()
            .all(|(_, condition, _)| condition.as_ref().is_some_and(|s| !s.trim().is_empty()))
    );
    assert_eq!(
        indexes
            .iter()
            .find(|(name, _, _)| name == "IX_ACTIVE_PAIR")
            .unwrap()
            .2,
        1
    );
    replay
        .execute("INSERT INTO ITEMS (ID, CODE, ACTIVE) VALUES (1, 42, 0)", ())
        .unwrap();
    replay
        .execute("INSERT INTO ITEMS (ID, CODE, ACTIVE) VALUES (2, 42, 0)", ())
        .unwrap();
    replay
        .execute("INSERT INTO ITEMS (ID, CODE, ACTIVE) VALUES (3, 42, 1)", ())
        .unwrap();
    assert!(
        replay
            .execute("INSERT INTO ITEMS (ID, CODE, ACTIVE) VALUES (4, 42, 1)", ())
            .is_err()
    );
    let mut empty_filter = schema.clone();
    let index = empty_filter
        .tables
        .iter_mut()
        .find(|table| table.name == "FILTER_ONLY")
        .unwrap()
        .native
        .as_mut()
        .unwrap()
        .indexes
        .iter_mut()
        .find(|index| index.name == "IX_FILTER_ONLY")
        .unwrap();
    index.filter = Some(" ".into());
    let error = system
        .script_tables(&empty_filter, None, IdentifierQuoting::WhenNeeded)
        .unwrap_err();
    assert!(error.contains("empty condition"), "{error}");
    let table = schema
        .tables
        .iter_mut()
        .find(|table| table.name == "FILTER_ONLY")
        .unwrap();
    table
        .columns
        .iter_mut()
        .find(|column| column.name == "FLAG")
        .unwrap()
        .name = "RENAMED".into();
    let error = system
        .script_tables(&schema, None, IdentifierQuoting::WhenNeeded)
        .unwrap_err();
    assert!(error.contains("renamed/deleted columns"), "{error}");
    let error = generate(
        &schema,
        system,
        &ObjectScript::Index(filtered, Some("IX_FILTER_ONLY".into())),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap_err();
    assert!(error.contains("renamed/deleted columns"), "{error}");
}
