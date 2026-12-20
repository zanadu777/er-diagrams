use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::{Execute, Queryable};

#[test]
fn function_parameter_and_return_metadata_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let source_path = dir.path().join("function-source.fdb");
    let replay_path = dir.path().join("function-replay.fdb");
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
    let dependencies = [
        "CREATE DOMAIN DOM_TEXT AS VARCHAR(20) CHARACTER SET UTF8 CHECK (VALUE <> 'bad')",
        "CREATE DOMAIN DOM_REQUIRED AS INTEGER NOT NULL",
        "CREATE TABLE \"Mixed Table\" (ID INTEGER PRIMARY KEY, \"Mixed Column\" VARCHAR(20) CHARACTER SET UTF8)",
    ];
    let functions = [
        "CREATE FUNCTION F_PARAMS (Y TYPE OF COLUMN \"Mixed Table\".\"Mixed Column\", X TYPE OF DOM_TEXT NOT NULL COLLATE UNICODE_CI = 'ok') RETURNS TYPE OF DOM_TEXT COLLATE UNICODE_CI AS BEGIN RETURN X; END",
        "CREATE FUNCTION F_DOMAIN (X DOM_TEXT) RETURNS INTEGER AS BEGIN RETURN 1; END",
        "CREATE FUNCTION F_DIRECT (X VARCHAR(20) CHARACTER SET UTF8 COLLATE UNICODE_CI) RETURNS VARCHAR(20) CHARACTER SET UTF8 COLLATE UNICODE_CI AS BEGIN RETURN X; END",
        "CREATE FUNCTION F_REQUIRED (X INTEGER) RETURNS DOM_REQUIRED AS BEGIN RETURN X; END",
    ];
    for sql in dependencies.iter().chain(functions.iter()) {
        source
            .execute(*sql, ())
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    let catalog_sql = "SELECT TRIM(a.RDB$FUNCTION_NAME), a.RDB$ARGUMENT_POSITION, a.RDB$ARGUMENT_MECHANISM, a.RDB$NULL_FLAG, a.RDB$COLLATION_ID, TRIM(a.RDB$RELATION_NAME), TRIM(a.RDB$FIELD_NAME), f.RDB$COLLATION_ID FROM RDB$FUNCTION_ARGUMENTS a LEFT JOIN RDB$FIELDS f ON f.RDB$FIELD_NAME=a.RDB$FIELD_SOURCE WHERE a.RDB$FUNCTION_NAME IN ('F_PARAMS','F_DOMAIN','F_DIRECT','F_REQUIRED') ORDER BY 1,2";
    type Row = (
        String,
        i32,
        Option<i32>,
        Option<i32>,
        Option<i32>,
        Option<String>,
        Option<String>,
        Option<i32>,
    );
    let original: Vec<Row> = source.query(catalog_sql, ()).unwrap();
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
    for sql in dependencies {
        replay.execute(sql, ()).unwrap();
    }
    for name in ["F_PARAMS", "F_DOMAIN", "F_DIRECT", "F_REQUIRED"] {
        let script = generate(
            &schema,
            system,
            &ObjectScript::Function(name.into()),
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap();
        if name == "F_PARAMS" {
            assert!(
                script.contains("TYPE OF COLUMN \"Mixed Table\".\"Mixed Column\""),
                "{script}"
            );
            assert!(
                script.contains("TYPE OF \"DOM_TEXT\" NOT NULL COLLATE \"UNICODE_CI\" = 'ok'"),
                "{script}"
            );
            assert!(
                script.contains("RETURNS TYPE OF \"DOM_TEXT\" COLLATE \"UNICODE_CI\""),
                "{script}"
            );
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
    let actual: Vec<Row> = replay.query(catalog_sql, ()).unwrap();
    assert_eq!(actual, original);
    let value: Option<(String,)> = replay
        .query_first("SELECT F_PARAMS('x', 'bad') FROM RDB$DATABASE", ())
        .unwrap();
    assert_eq!(value, Some(("bad".into(),)));
    assert!(
        replay
            .query::<_, (i32,)>("SELECT F_DOMAIN('bad') FROM RDB$DATABASE", ())
            .is_err()
    );
    assert!(
        replay
            .query::<_, (String,)>("SELECT F_PARAMS('x', NULL) FROM RDB$DATABASE", ())
            .is_err()
    );
    let default: Option<(String,)> = replay
        .query_first("SELECT F_PARAMS('x') FROM RDB$DATABASE", ())
        .unwrap();
    assert_eq!(default, Some(("ok".into(),)));
}

#[test]
fn custom_function_collations_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("custom-function.fdb");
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
        "CREATE FUNCTION F_CUSTOM (X VARCHAR(20) CHARACTER SET UTF8 COLLATE MY_COLL) RETURNS INTEGER AS BEGIN RETURN 1; END",
        "CREATE FUNCTION F_CUSTOM_RETURN (X INTEGER) RETURNS VARCHAR(20) CHARACTER SET UTF8 COLLATE MY_COLL AS BEGIN RETURN 'x'; END",
        "CREATE FUNCTION F_NORMAL (X INTEGER NOT NULL) RETURNS INTEGER AS BEGIN RETURN X; END",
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
    let replay_path = dir.path().join("custom-function-replay.fdb");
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
    for name in ["F_CUSTOM", "F_CUSTOM_RETURN"] {
        let script = generate(
            &schema,
            system,
            &ObjectScript::Function(name.into()),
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
    }
    assert!(
        generate(
            &schema,
            system,
            &ObjectScript::Function("F_NORMAL".into()),
            IdentifierQuoting::WhenNeeded
        )
        .is_ok()
    );
}

#[test]
fn text_blob_function_character_sets_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let source_path = dir.path().join("blob-functions-source.fdb");
    let replay_path = dir.path().join("blob-functions-replay.fdb");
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
        "CREATE FUNCTION F_TEXT_BLOB (X BLOB SUB_TYPE TEXT CHARACTER SET ISO8859_1) RETURNS BLOB SUB_TYPE TEXT CHARACTER SET UTF8 AS BEGIN RETURN X; END",
        "CREATE FUNCTION F_BINARY_BLOB (X BLOB SUB_TYPE BINARY) RETURNS BLOB SUB_TYPE BINARY AS BEGIN RETURN X; END",
        "DECLARE EXTERNAL FUNCTION F_EXTERNAL_BLOB (BLOB) RETURNS INTEGER BY VALUE ENTRY_POINT 'blob' MODULE_NAME 'missing_udf'",
    ] {
        source
            .execute(sql, ())
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    let catalog_sql = "SELECT TRIM(a.RDB$FUNCTION_NAME), a.RDB$ARGUMENT_POSITION, COALESCE(a.RDB$FIELD_SUB_TYPE,f.RDB$FIELD_SUB_TYPE), TRIM(cs.RDB$CHARACTER_SET_NAME) FROM RDB$FUNCTION_ARGUMENTS a LEFT JOIN RDB$FIELDS f ON f.RDB$FIELD_NAME=a.RDB$FIELD_SOURCE LEFT JOIN RDB$CHARACTER_SETS cs ON cs.RDB$CHARACTER_SET_ID=COALESCE(a.RDB$CHARACTER_SET_ID,f.RDB$CHARACTER_SET_ID) WHERE a.RDB$FUNCTION_NAME IN ('F_TEXT_BLOB','F_BINARY_BLOB','F_EXTERNAL_BLOB') ORDER BY 1,2";
    type BlobRow = (String, i32, Option<i32>, Option<String>);
    let original: Vec<BlobRow> = source.query(catalog_sql, ()).unwrap();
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
    for name in ["F_TEXT_BLOB", "F_BINARY_BLOB", "F_EXTERNAL_BLOB"] {
        let script = generate(
            &schema,
            system,
            &ObjectScript::Function(name.into()),
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap();
        if name == "F_TEXT_BLOB" {
            assert!(
                script.contains("BLOB SUB_TYPE TEXT CHARACTER SET \"ISO8859_1\""),
                "{script}"
            );
            assert!(
                script.contains("RETURNS BLOB SUB_TYPE TEXT CHARACTER SET \"UTF8\""),
                "{script}"
            );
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
    let actual: Vec<BlobRow> = replay.query(catalog_sql, ()).unwrap();
    assert_eq!(actual, original);
}

#[test]
fn legacy_external_blob_function_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legacy-blob.fdb");
    std::fs::write(
        &path,
        include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb"),
    )
    .unwrap();
    let mut source = er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
    source.execute("DECLARE EXTERNAL FUNCTION F_LEGACY_BLOB (BLOB) RETURNS INTEGER BY VALUE ENTRY_POINT 'blob' MODULE_NAME 'missing_udf'", ()).unwrap();
    let sql = "SELECT RDB$ARGUMENT_POSITION, RDB$FIELD_TYPE, RDB$FIELD_SUB_TYPE, RDB$MECHANISM FROM RDB$FUNCTION_ARGUMENTS WHERE RDB$FUNCTION_NAME='F_LEGACY_BLOB' ORDER BY RDB$ARGUMENT_POSITION";
    let original: Vec<(i32, i32, Option<i32>, Option<i32>)> = source.query(sql, ()).unwrap();
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(path.clone()).unwrap(), None)
        .unwrap();
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let script = generate(
        &schema,
        system,
        &ObjectScript::Function("F_LEGACY_BLOB".into()),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(script.contains("(BLOB)"), "{script}");
    let ddl = script
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut replay = er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
    replay
        .execute("DROP EXTERNAL FUNCTION F_LEGACY_BLOB", ())
        .unwrap();
    replay
        .execute(ddl.trim().trim_end_matches(';'), ())
        .unwrap_or_else(|e| panic!("{ddl}: {e}"));
    let actual: Vec<(i32, i32, Option<i32>, Option<i32>)> = replay.query(sql, ()).unwrap();
    assert_eq!(actual, original);
}
