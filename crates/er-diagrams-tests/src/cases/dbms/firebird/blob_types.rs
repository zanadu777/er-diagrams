use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::{Execute, Queryable};

#[test]
fn blob_subtypes_and_segment_lengths_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let path = dir.path().join("blob-source.fdb");
    let replay_path = dir.path().join("blob-replay.fdb");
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
        "CREATE DOMAIN DOM_BLOB AS BLOB SUB_TYPE -7 SEGMENT SIZE 256",
        "CREATE TABLE BLOB_TABLE (ID INTEGER PRIMARY KEY, CUSTOM_BLOB BLOB SUB_TYPE -42 SEGMENT SIZE 512, TEXT_BLOB BLOB SUB_TYPE TEXT SEGMENT SIZE 128 CHARACTER SET UTF8, DOMAIN_BLOB DOM_BLOB, BINARY_BLOB BLOB, BIG_BLOB BLOB SEGMENT SIZE 65535, BIG_TEXT BLOB SUB_TYPE TEXT SEGMENT SIZE 65535 CHARACTER SET UTF8)",
        "CREATE PROCEDURE P_BLOB (X BLOB SUB_TYPE -9 SEGMENT SIZE 256) AS BEGIN EXIT; END",
        "CREATE FUNCTION F_BLOB (X BLOB SUB_TYPE -11 SEGMENT SIZE 512) RETURNS BLOB SUB_TYPE -12 SEGMENT SIZE 1024 AS BEGIN RETURN X; END",
    ] {
        source
            .execute(sql, ())
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    let sql = "SELECT TRIM(rf.RDB$FIELD_NAME), f.RDB$FIELD_SUB_TYPE, f.RDB$SEGMENT_LENGTH FROM RDB$RELATION_FIELDS rf JOIN RDB$FIELDS f ON f.RDB$FIELD_NAME=rf.RDB$FIELD_SOURCE WHERE rf.RDB$RELATION_NAME='BLOB_TABLE' AND f.RDB$FIELD_TYPE=261 ORDER BY 1";
    let original: Vec<(String, Option<i32>, Option<i32>)> = source.query(sql, ()).unwrap();
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let script = system
        .script_tables(&schema, None, IdentifierQuoting::WhenNeeded)
        .unwrap();
    let mut replay =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
    for statement in script.split(";\n") {
        let ddl = statement
            .lines()
            .filter(|line| !line.starts_with("--"))
            .collect::<Vec<_>>()
            .join("\n");
        let ddl = ddl.trim().trim_end_matches(';').trim();
        if !ddl.is_empty() {
            replay
                .execute(ddl, ())
                .unwrap_or_else(|e| panic!("{ddl}: {e}"));
        }
    }
    let actual: Vec<(String, Option<i32>, Option<i32>)> = replay.query(sql, ()).unwrap();
    assert_eq!(actual, original);
    for name in ["P_BLOB", "F_BLOB"] {
        let object = if name.starts_with("P_") {
            ObjectScript::Procedure(name.into())
        } else {
            ObjectScript::Function(name.into())
        };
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
    for sql in [
        "SELECT TRIM(p.RDB$PARAMETER_NAME), f.RDB$FIELD_SUB_TYPE, f.RDB$SEGMENT_LENGTH FROM RDB$PROCEDURE_PARAMETERS p JOIN RDB$FIELDS f ON f.RDB$FIELD_NAME=p.RDB$FIELD_SOURCE WHERE p.RDB$PROCEDURE_NAME='P_BLOB' ORDER BY 1",
        "SELECT TRIM(COALESCE(a.RDB$ARGUMENT_NAME, '<return>')), f.RDB$FIELD_SUB_TYPE, f.RDB$SEGMENT_LENGTH FROM RDB$FUNCTION_ARGUMENTS a JOIN RDB$FIELDS f ON f.RDB$FIELD_NAME=a.RDB$FIELD_SOURCE WHERE a.RDB$FUNCTION_NAME='F_BLOB' ORDER BY a.RDB$ARGUMENT_POSITION",
    ] {
        let mut original_connection = er_diagrams::test_support::dbms::firebird::embedded::connect(
            &dir.path().join("blob-source.fdb"),
        )
        .unwrap();
        let original: Vec<(String, Option<i32>, Option<i32>)> =
            original_connection.query(sql, ()).unwrap();
        let actual: Vec<(String, Option<i32>, Option<i32>)> = replay.query(sql, ()).unwrap();
        assert_eq!(actual, original);
    }
}

#[test]
fn legacy_blob_segment_sizes_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let source_path = dir.path().join("legacy-blob-source.fdb");
    let replay_path = dir.path().join("legacy-blob-replay.fdb");
    for path in [&source_path, &replay_path] {
        std::fs::write(
            path,
            include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb"),
        )
        .unwrap();
    }
    let mut source =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&source_path).unwrap();
    source.execute("CREATE TABLE LEGACY_BLOBS (X BLOB SUB_TYPE -3 SEGMENT SIZE 256, Y BLOB SUB_TYPE TEXT SEGMENT SIZE 512 CHARACTER SET UTF8)", ()).unwrap();
    let sql = "SELECT TRIM(rf.RDB$FIELD_NAME), f.RDB$FIELD_SUB_TYPE, f.RDB$SEGMENT_LENGTH FROM RDB$RELATION_FIELDS rf JOIN RDB$FIELDS f ON f.RDB$FIELD_NAME=rf.RDB$FIELD_SOURCE WHERE rf.RDB$RELATION_NAME='LEGACY_BLOBS' ORDER BY 1";
    let original: Vec<(String, Option<i32>, Option<i32>)> = source.query(sql, ()).unwrap();
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(source_path).unwrap(), None)
        .unwrap();
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let table = schema
        .tables
        .iter()
        .find(|table| table.name == "LEGACY_BLOBS")
        .unwrap();
    let script = generate(
        &schema,
        system,
        &ObjectScript::Table(table.id),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    let ddl = script
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut replay =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
    replay
        .execute(ddl.trim().trim_end_matches(';'), ())
        .unwrap_or_else(|e| panic!("{ddl}: {e}"));
    let actual: Vec<(String, Option<i32>, Option<i32>)> = replay.query(sql, ()).unwrap();
    assert_eq!(actual, original);
}

#[test]
fn blob_segment_size_type_validation_rejects_sql_clauses() {
    use er_diagrams::test_support::dbms::firebird::Firebird;
    use er_diagrams::test_support::ddl::type_declaration;
    use er_diagrams::test_support::diagram::Column;
    let mut column = Column {
        id: 1,
        name: "DATA".into(),
        data_type: String::new(),
        length: None,
        primary_key: false,
        nullable: true,
    };
    for invalid in [
        "BLOB SUB_TYPE TEXT SEGMENT SIZE 0",
        "BLOB SUB_TYPE TEXT SEGMENT SIZE 65536",
        "BLOB SUB_TYPE TEXT SEGMENT SIZE 8; DROP TABLE T",
        "INTEGER SEGMENT SIZE 8",
    ] {
        column.data_type = invalid.into();
        assert!(type_declaration(&column, &Firebird).is_err(), "{invalid}");
    }
    column.data_type = "BLOB SUB_TYPE TEXT SEGMENT SIZE 128 CHARACTER SET UTF8".into();
    assert!(type_declaration(&column, &Firebird).is_ok());
    column.length = Some(8);
    assert!(type_declaration(&column, &Firebird).is_err());
}
