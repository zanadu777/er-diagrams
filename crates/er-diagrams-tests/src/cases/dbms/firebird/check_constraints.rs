use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::Execute;

#[test]
fn check_constraints_can_be_scripted_separately() {
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let path = dir.path().join("checks.fdb");
    let replay_path = dir.path().join("checks-replay.fdb");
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
        "CREATE TABLE \"Mixed Table\" (ID INTEGER PRIMARY KEY, VAL INTEGER, CONSTRAINT \"Mixed Check\" CHECK (VAL > 0), CHECK (VAL < 100))",
        "CREATE TABLE OTHER_TABLE (ID INTEGER PRIMARY KEY, VAL INTEGER, CONSTRAINT CK_OTHER CHECK (VAL <> 7))",
        "CREATE TABLE EMPTY_TABLE (ID INTEGER PRIMARY KEY)",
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
    let mut schema =
        er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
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
        &ObjectScript::Check(table, "Mixed Check".into()),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        one.contains("ALTER TABLE \"Mixed Table\" ADD CONSTRAINT \"Mixed Check\" CHECK (VAL > 0);"),
        "{one}"
    );
    assert!(!one.contains("CREATE TABLE"));
    let group = generate(
        &schema,
        system,
        &ObjectScript::Checks(Some(table)),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(group.contains("CHECK (VAL < 100)"), "{group}");
    assert!(!group.contains("CK_OTHER"));
    let all = generate(
        &schema,
        system,
        &ObjectScript::Checks(None),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(all.contains("CK_OTHER"));
    assert!(
        generate(
            &schema,
            system,
            &ObjectScript::Checks(Some(empty)),
            IdentifierQuoting::WhenNeeded
        )
        .is_err()
    );
    assert!(
        generate(
            &schema,
            system,
            &ObjectScript::Check(table, "MISSING".into()),
            IdentifierQuoting::WhenNeeded
        )
        .is_err()
    );
    assert!(
        generate(
            &schema,
            system,
            &ObjectScript::Checks(Some(u64::MAX)),
            IdentifierQuoting::WhenNeeded
        )
        .is_err()
    );
    let mut replay =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
    replay
        .execute(
            "CREATE TABLE \"Mixed Table\" (ID INTEGER PRIMARY KEY, VAL INTEGER)",
            (),
        )
        .unwrap();
    replay
        .execute(
            "CREATE TABLE OTHER_TABLE (ID INTEGER PRIMARY KEY, VAL INTEGER)",
            (),
        )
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
    replay
        .execute("INSERT INTO \"Mixed Table\" VALUES (1, 50)", ())
        .unwrap();
    assert!(
        replay
            .execute("INSERT INTO \"Mixed Table\" VALUES (2, -1)", ())
            .is_err()
    );
    assert!(
        replay
            .execute("INSERT INTO \"Mixed Table\" VALUES (3, 100)", ())
            .is_err()
    );
    assert!(
        replay
            .execute("INSERT INTO OTHER_TABLE VALUES (1, 7)", ())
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
    let error = generate(
        &unsupported,
        system,
        &ObjectScript::Checks(Some(table)),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap_err();
    assert!(error.contains("missing source"), "{error}");
    let mut invalid = schema.clone();
    invalid
        .tables
        .iter_mut()
        .find(|t| t.id == table)
        .unwrap()
        .native
        .as_mut()
        .unwrap()
        .checks[0]
        .disabled = true;
    assert!(
        generate(
            &invalid,
            system,
            &ObjectScript::Checks(Some(table)),
            IdentifierQuoting::WhenNeeded
        )
        .is_err()
    );
    schema
        .tables
        .iter_mut()
        .find(|t| t.id == table)
        .unwrap()
        .columns
        .iter_mut()
        .find(|c| c.name == "VAL")
        .unwrap()
        .name = "RENAMED".into();
    let error = generate(
        &schema,
        system,
        &ObjectScript::Check(table, "Mixed Check".into()),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap_err();
    assert!(error.contains("renamed/deleted columns"), "{error}");
}
