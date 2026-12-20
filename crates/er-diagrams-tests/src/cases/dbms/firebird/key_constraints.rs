use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::{Execute, Queryable};

#[test]
fn primary_and_unique_keys_can_be_scripted_separately() {
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let path = dir.path().join("key-source.fdb");
    let replay_path = dir.path().join("key-replay.fdb");
    for path in [&path, &replay_path] {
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
    let mut source = er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
    for sql in [
        "CREATE TABLE \"Mixed Table\" (A INTEGER NOT NULL, B INTEGER NOT NULL, V INTEGER, CONSTRAINT \"Mixed PK\" PRIMARY KEY (A, B) USING DESCENDING INDEX \"Mixed Index\", CONSTRAINT UQ_VAL UNIQUE (V), UNIQUE (A, V) USING DESCENDING INDEX IX_ALT)",
        "CREATE TABLE OTHER_TABLE (ID INTEGER NOT NULL CONSTRAINT PK_OTHER PRIMARY KEY)",
        "CREATE TABLE EMPTY_TABLE (ID INTEGER)",
    ] {
        source
            .execute(sql, ())
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let table = schema
        .tables
        .iter()
        .find(|table| table.name == "Mixed Table")
        .unwrap()
        .id;
    let empty = schema
        .tables
        .iter()
        .find(|table| table.name == "EMPTY_TABLE")
        .unwrap()
        .id;
    let one = generate(
        &schema,
        system,
        &ObjectScript::Key(table, "Mixed PK".into()),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(one.contains("ALTER TABLE \"Mixed Table\" ADD CONSTRAINT \"Mixed PK\" PRIMARY KEY (A, B) USING DESCENDING INDEX \"Mixed Index\";"), "{one}");
    assert!(!one.contains("CREATE TABLE"));
    let scoped = generate(
        &schema,
        system,
        &ObjectScript::Keys(Some(table)),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        scoped.contains("UNIQUE (A, V) USING DESCENDING INDEX IX_ALT;"),
        "{scoped}"
    );
    assert!(!scoped.contains("PK_OTHER"));
    let all = generate(
        &schema,
        system,
        &ObjectScript::Keys(None),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(all.contains("PK_OTHER"));
    for object in [
        ObjectScript::Keys(Some(empty)),
        ObjectScript::Keys(Some(u64::MAX)),
        ObjectScript::Key(table, "MISSING".into()),
    ] {
        assert!(generate(&schema, system, &object, IdentifierQuoting::WhenNeeded).is_err());
    }
    let mut replay =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
    replay
        .execute(
            "CREATE TABLE \"Mixed Table\" (A INTEGER NOT NULL, B INTEGER NOT NULL, V INTEGER)",
            (),
        )
        .unwrap();
    replay
        .execute("CREATE TABLE OTHER_TABLE (ID INTEGER NOT NULL)", ())
        .unwrap();
    let ddl = all
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
    for statement in ddl.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        replay
            .execute(statement, ())
            .unwrap_or_else(|e| panic!("{statement}: {e}"));
    }
    let index: Option<(String, i32)> = replay.query_first("SELECT TRIM(i.RDB$INDEX_NAME), COALESCE(i.RDB$INDEX_TYPE,0) FROM RDB$RELATION_CONSTRAINTS rc JOIN RDB$INDICES i ON i.RDB$INDEX_NAME=rc.RDB$INDEX_NAME WHERE rc.RDB$CONSTRAINT_NAME = 'Mixed PK'", ()).unwrap();
    assert_eq!(index, Some(("Mixed Index".into(), 1)));
    replay
        .execute("INSERT INTO \"Mixed Table\" VALUES (1, 2, 3)", ())
        .unwrap();
    assert!(
        replay
            .execute("INSERT INTO \"Mixed Table\" VALUES (1, 2, 4)", ())
            .is_err()
    );
    assert!(
        replay
            .execute("INSERT INTO \"Mixed Table\" VALUES (2, 2, 3)", ())
            .is_err()
    );
    let mut changed = schema.clone();
    changed
        .tables
        .iter_mut()
        .find(|t| t.id == table)
        .unwrap()
        .columns
        .iter_mut()
        .find(|c| c.name == "A")
        .unwrap()
        .primary_key = false;
    assert!(
        generate(
            &changed,
            system,
            &ObjectScript::Key(table, "Mixed PK".into()),
            IdentifierQuoting::WhenNeeded
        )
        .unwrap_err()
        .contains("changed")
    );
    let mut deleted = schema.clone();
    deleted
        .tables
        .iter_mut()
        .find(|t| t.id == table)
        .unwrap()
        .columns
        .retain(|c| c.name != "V");
    assert!(
        generate(
            &deleted,
            system,
            &ObjectScript::Key(table, "UQ_VAL".into()),
            IdentifierQuoting::WhenNeeded
        )
        .is_err()
    );
    let mut unsupported = schema.clone();
    unsupported
        .tables
        .iter_mut()
        .find(|t| t.id == table)
        .unwrap()
        .native
        .as_mut()
        .unwrap()
        .unsupported
        .push("missing source".into());
    assert!(
        generate(
            &unsupported,
            system,
            &ObjectScript::Keys(Some(table)),
            IdentifierQuoting::WhenNeeded
        )
        .unwrap_err()
        .contains("missing source")
    );
}
