use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::{Execute, Queryable};

#[test]
fn routine_parameter_defaults_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let source_path = dir.path().join("routine-defaults.fdb");
    let replay_path = dir.path().join("routine-defaults-replay.fdb");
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
        "CREATE TABLE ITEMS (ID INTEGER PRIMARY KEY)",
        "CREATE PROCEDURE P_DEFAULT (X INTEGER = 7) RETURNS (Y INTEGER) AS BEGIN Y = X; SUSPEND; END",
        "CREATE FUNCTION F_DEFAULT (X INTEGER = 9) RETURNS INTEGER AS BEGIN RETURN X; END",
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
    let mut replay =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
    for object in [
        ObjectScript::Procedure("P_DEFAULT".into()),
        ObjectScript::Function("F_DEFAULT".into()),
    ] {
        let script = generate(&schema, system, &object, IdentifierQuoting::WhenNeeded).unwrap();
        let ddl = script
            .lines()
            .filter(|line| !line.starts_with("--"))
            .collect::<Vec<_>>()
            .join("\n");
        replay
            .execute(ddl.trim().trim_end_matches(';'), ())
            .unwrap_or_else(|e| panic!("{ddl}: {e}"));
    }
    let result: Option<(i32, i32)> = replay
        .query_first(
            "SELECT (SELECT Y FROM P_DEFAULT), F_DEFAULT() FROM RDB$DATABASE",
            (),
        )
        .unwrap();
    assert_eq!(result, Some((7, 9)));
}

#[test]
fn missing_procedure_parameter_default_source_blocks_scripting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("missing-procedure-default.fdb");
    std::fs::write(
        &path,
        include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb"),
    )
    .unwrap();
    let mut source = er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
    for sql in [
        "CREATE PROCEDURE P_MISSING (X INTEGER = 7) RETURNS (Y INTEGER) AS BEGIN Y = X; SUSPEND; END",
        "CREATE PROCEDURE P_BLANK (X INTEGER = 7) RETURNS (Y INTEGER) AS BEGIN Y = X; SUSPEND; END",
        "CREATE PROCEDURE P_GOOD (X INTEGER = 7) RETURNS (Y INTEGER) AS BEGIN Y = X; SUSPEND; END",
        "UPDATE RDB$FIELDS SET RDB$DEFAULT_SOURCE = NULL WHERE RDB$FIELD_NAME = (SELECT RDB$FIELD_SOURCE FROM RDB$PROCEDURE_PARAMETERS WHERE RDB$PROCEDURE_NAME = 'P_MISSING' AND RDB$PARAMETER_NAME = 'X')",
        "UPDATE RDB$PROCEDURE_PARAMETERS SET RDB$DEFAULT_SOURCE = 'DEFAULT ' WHERE RDB$PROCEDURE_NAME = 'P_BLANK' AND RDB$PARAMETER_NAME = 'X'",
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
    for name in ["P_MISSING", "P_BLANK"] {
        assert!(
            preview
                .warnings
                .iter()
                .any(|warning| warning.contains(name)),
            "{:?}",
            preview.warnings
        );
    }
    assert!(preview.require_complete().is_err());
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let good = generate(
        &schema,
        system,
        &ObjectScript::Procedure("P_GOOD".into()),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(good.contains("= 7"), "{good}");
    let replay_path = dir.path().join("legacy-default-replay.fdb");
    std::fs::write(
        &replay_path,
        include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb"),
    )
    .unwrap();
    let mut replay =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
    let ddl = good
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
    replay
        .execute(ddl.trim().trim_end_matches(';'), ())
        .unwrap();
    let result: Option<(i32,)> = replay.query_first("SELECT Y FROM P_GOOD", ()).unwrap();
    assert_eq!(result, Some((7,)));
    for name in ["P_MISSING", "P_BLANK"] {
        let error = generate(
            &schema,
            system,
            &ObjectScript::Procedure(name.into()),
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap_err();
        assert!(error.contains("default"), "{error}");
    }
}
