use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::{Execute, Queryable};

#[test]
fn procedure_parameter_constraints_and_type_references_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let source_path = dir.path().join("parameters-source.fdb");
    let replay_path = dir.path().join("parameters-replay.fdb");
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
        "CREATE DOMAIN DOM_TEXT AS VARCHAR(20) CHARACTER SET UTF8 CHECK (VALUE <> 'bad')",
        "CREATE DOMAIN DOM_REQUIRED AS INTEGER NOT NULL",
        "CREATE TABLE ITEMS (ID INTEGER PRIMARY KEY, LABEL VARCHAR(20) CHARACTER SET UTF8)",
        "CREATE PROCEDURE P_PARAMS (X TYPE OF DOM_TEXT NOT NULL COLLATE UNICODE_CI, Y TYPE OF COLUMN ITEMS.LABEL) RETURNS (Z TYPE OF DOM_TEXT NOT NULL) AS BEGIN Z = X; SUSPEND; END",
        "CREATE PROCEDURE P_DOMAIN (X DOM_TEXT) AS BEGIN EXIT; END",
        "CREATE PROCEDURE P_NUM (X INTEGER NOT NULL) AS BEGIN EXIT; END",
        "CREATE PROCEDURE P_DIRECT (X VARCHAR(20) CHARACTER SET UTF8 NOT NULL COLLATE UNICODE_CI) AS BEGIN EXIT; END",
        "CREATE PROCEDURE P_REQUIRED (X DOM_REQUIRED) AS BEGIN EXIT; END",
    ] {
        source
            .execute(sql, ())
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    let sql = "SELECT TRIM(p.RDB$PROCEDURE_NAME), TRIM(p.RDB$PARAMETER_NAME), p.RDB$NULL_FLAG, p.RDB$PARAMETER_MECHANISM, p.RDB$COLLATION_ID, TRIM(p.RDB$RELATION_NAME), TRIM(p.RDB$FIELD_NAME) FROM RDB$PROCEDURE_PARAMETERS p WHERE p.RDB$PROCEDURE_NAME IN ('P_PARAMS','P_DOMAIN','P_NUM') ORDER BY 1,2";
    let rows: Vec<(
        String,
        String,
        Option<i32>,
        Option<i32>,
        Option<i32>,
        Option<String>,
        Option<String>,
    )> = source.query(sql, ()).unwrap();
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(source_path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let script = generate(
        &schema,
        system,
        &ObjectScript::Procedure("P_PARAMS".into()),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        script.contains("\"X\" TYPE OF \"DOM_TEXT\" NOT NULL COLLATE \"UNICODE_CI\""),
        "{script}"
    );
    assert!(
        script.contains("\"Y\" TYPE OF COLUMN \"ITEMS\".\"LABEL\""),
        "{script}"
    );
    assert!(
        script.contains("\"Z\" TYPE OF \"DOM_TEXT\" NOT NULL"),
        "{script}"
    );
    let mut replay =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
    replay
        .execute(
            "CREATE DOMAIN DOM_TEXT AS VARCHAR(20) CHARACTER SET UTF8 CHECK (VALUE <> 'bad')",
            (),
        )
        .unwrap();
    replay
        .execute("CREATE DOMAIN DOM_REQUIRED AS INTEGER NOT NULL", ())
        .unwrap();
    replay
        .execute(
            "CREATE TABLE ITEMS (ID INTEGER PRIMARY KEY, LABEL VARCHAR(20) CHARACTER SET UTF8)",
            (),
        )
        .unwrap();
    let direct = generate(
        &schema,
        system,
        &ObjectScript::Procedure("P_DIRECT".into()),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        direct.contains("NOT NULL COLLATE \"UNICODE_CI\""),
        "{direct}"
    );
    for name in ["P_PARAMS", "P_DOMAIN", "P_NUM", "P_DIRECT", "P_REQUIRED"] {
        let ddl = generate(
            &schema,
            system,
            &ObjectScript::Procedure(name.into()),
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap()
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
        replay
            .execute(ddl.trim().trim_end_matches(';'), ())
            .unwrap_or_else(|e| panic!("{ddl}: {e}"));
    }
    let replay_rows: Vec<(
        String,
        String,
        Option<i32>,
        Option<i32>,
        Option<i32>,
        Option<String>,
        Option<String>,
    )> = replay.query(sql, ()).unwrap();
    assert_eq!(replay_rows, rows);
    let value: Option<(String,)> = replay
        .query_first("SELECT Z FROM P_PARAMS('bad', 'ok')", ())
        .unwrap();
    assert_eq!(value, Some(("bad".into(),)));
    assert!(
        replay
            .query::<_, (String,)>("SELECT Z FROM P_PARAMS(NULL, 'ok')", ())
            .is_err()
    );
    assert!(
        replay
            .execute("EXECUTE PROCEDURE P_DOMAIN('bad')", ())
            .is_err()
    );
    assert!(replay.execute("EXECUTE PROCEDURE P_NUM(NULL)", ()).is_err());
}

#[test]
fn custom_parameter_collation_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("custom-parameter.fdb");
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let mut source = rsfbclient::builder_native()
        .with_dyn_load(library.to_str().unwrap())
        .with_embedded()
        .user("SYSDBA")
        .db_name(path.to_str().unwrap())
        .create_database()
        .unwrap();
    for sql in [
        "CREATE TABLE ITEMS (ID INTEGER PRIMARY KEY)",
        "CREATE COLLATION MY_COLL FOR UTF8 FROM UNICODE",
        "CREATE PROCEDURE P_CUSTOM (X VARCHAR(20) CHARACTER SET UTF8 COLLATE MY_COLL) AS BEGIN EXIT; END",
        "CREATE PROCEDURE P_NORMAL (X INTEGER NOT NULL) AS BEGIN EXIT; END",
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
    let replay_path = dir.path().join("custom-parameter-replay.fdb");
    let mut replay = rsfbclient::builder_native()
        .with_dyn_load(library.to_str().unwrap())
        .with_embedded()
        .user("SYSDBA")
        .db_name(replay_path.to_str().unwrap())
        .create_database()
        .unwrap();
    let collation = generate(
        &schema,
        system,
        &ObjectScript::Catalog(
            er_diagrams::test_support::ddl::metadata::CatalogKind::Collation,
            Some("MY_COLL".into()),
        ),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    let ddl = collation
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
    replay
        .execute(ddl.trim().trim_end_matches(';'), ())
        .unwrap();
    let script = generate(
        &schema,
        system,
        &ObjectScript::Procedure("P_CUSTOM".into()),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    let ddl = script
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
    replay
        .execute(ddl.trim().trim_end_matches(';'), ())
        .unwrap_or_else(|error| panic!("{ddl}: {error}"));
    assert!(
        generate(
            &schema,
            system,
            &ObjectScript::Procedure("P_NORMAL".into()),
            IdentifierQuoting::WhenNeeded
        )
        .is_ok()
    );
}
