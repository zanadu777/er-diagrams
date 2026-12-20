use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::{Execute, Queryable};

#[test]
fn foreign_keys_can_be_scripted_separately() {
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let path = dir.path().join("fk-source.fdb");
    let replay_path = dir.path().join("fk-replay.fdb");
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
        "CREATE TABLE PARENT (A INTEGER NOT NULL, B INTEGER NOT NULL, PRIMARY KEY (A, B))",
        "CREATE TABLE \"Child Table\" (ID INTEGER PRIMARY KEY, X INTEGER, Y INTEGER, CONSTRAINT \"Mixed FK\" FOREIGN KEY (X, Y) REFERENCES PARENT (A, B) ON DELETE CASCADE ON UPDATE CASCADE USING DESCENDING INDEX \"Mixed Index\")",
        "CREATE TABLE OTHER_CHILD (ID INTEGER PRIMARY KEY, A INTEGER, B INTEGER, FOREIGN KEY (A, B) REFERENCES PARENT (A, B))",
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
    let child = schema
        .tables
        .iter()
        .find(|table| table.name == "Child Table")
        .unwrap()
        .id;
    let parent = schema
        .tables
        .iter()
        .find(|table| table.name == "PARENT")
        .unwrap()
        .id;
    let one = generate(
        &schema,
        system,
        &ObjectScript::ForeignKey(child, "Mixed FK".into()),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(one.contains("ALTER TABLE \"Child Table\" ADD CONSTRAINT \"Mixed FK\" FOREIGN KEY (X, Y) REFERENCES PARENT (A, B) ON DELETE CASCADE ON UPDATE CASCADE USING DESCENDING INDEX \"Mixed Index\";"), "{one}");
    assert!(!one.contains("CREATE TABLE"));
    let scoped = generate(
        &schema,
        system,
        &ObjectScript::ForeignKeys(Some(child)),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(!scoped.contains("OTHER_CHILD"));
    let all = generate(
        &schema,
        system,
        &ObjectScript::ForeignKeys(None),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        all.contains("ALTER TABLE OTHER_CHILD ADD FOREIGN KEY (A, B)"),
        "{all}"
    );
    for object in [
        ObjectScript::ForeignKeys(Some(parent)),
        ObjectScript::ForeignKeys(Some(u64::MAX)),
        ObjectScript::ForeignKey(child, "MISSING".into()),
    ] {
        assert!(generate(&schema, system, &object, IdentifierQuoting::WhenNeeded).is_err());
    }
    let mut replay =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
    for sql in [
        "CREATE TABLE PARENT (A INTEGER NOT NULL, B INTEGER NOT NULL, PRIMARY KEY (A, B))",
        "CREATE TABLE \"Child Table\" (ID INTEGER PRIMARY KEY, X INTEGER, Y INTEGER)",
        "CREATE TABLE OTHER_CHILD (ID INTEGER PRIMARY KEY, A INTEGER, B INTEGER)",
    ] {
        replay.execute(sql, ()).unwrap();
    }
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
    let index: Option<(String, i32)> = replay.query_first("SELECT TRIM(i.RDB$INDEX_NAME), COALESCE(i.RDB$INDEX_TYPE,0) FROM RDB$RELATION_CONSTRAINTS rc JOIN RDB$INDICES i ON i.RDB$INDEX_NAME=rc.RDB$INDEX_NAME WHERE rc.RDB$CONSTRAINT_NAME = 'Mixed FK'", ()).unwrap();
    assert_eq!(index, Some(("Mixed Index".into(), 1)));
    replay
        .execute("INSERT INTO PARENT VALUES (1, 2)", ())
        .unwrap();
    replay
        .execute("INSERT INTO \"Child Table\" VALUES (1, 1, 2)", ())
        .unwrap();
    assert!(
        replay
            .execute("INSERT INTO \"Child Table\" VALUES (2, 1, 3)", ())
            .is_err()
    );
    replay
        .execute("DELETE FROM PARENT WHERE A = 1 AND B = 2", ())
        .unwrap();
    let count: Option<(i64,)> = replay
        .query_first("SELECT COUNT(*) FROM \"Child Table\"", ())
        .unwrap();
    assert_eq!(count, Some((0,)));
    let mut incomplete = schema.clone();
    let pos = incomplete
        .relationships
        .iter()
        .position(|link| link.from_table == child)
        .unwrap();
    incomplete.relationships.remove(pos);
    assert!(
        generate(
            &incomplete,
            system,
            &ObjectScript::ForeignKey(child, "Mixed FK".into()),
            IdentifierQuoting::WhenNeeded
        )
        .is_err()
    );
    let mut invalid = schema.clone();
    invalid
        .tables
        .iter_mut()
        .find(|t| t.id == child)
        .unwrap()
        .native
        .as_mut()
        .unwrap()
        .foreign_keys
        .values_mut()
        .next()
        .unwrap()
        .disabled = true;
    assert!(
        generate(
            &invalid,
            system,
            &ObjectScript::ForeignKey(child, "Mixed FK".into()),
            IdentifierQuoting::WhenNeeded
        )
        .unwrap_err()
        .contains("unsupported")
    );
    let mut unsupported = schema.clone();
    unsupported
        .tables
        .iter_mut()
        .find(|t| t.id == child)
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
            &ObjectScript::ForeignKey(child, "Mixed FK".into()),
            IdentifierQuoting::WhenNeeded
        )
        .unwrap_err()
        .contains("missing source")
    );
}
