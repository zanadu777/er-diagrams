use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::{Execute, Queryable};

#[test]
fn array_columns_and_domains_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    for version in ["25", "5"] {
        let paths =
            ["source", "replay"].map(|part| dir.path().join(format!("{version}-{part}.fdb")));
        for path in &paths {
            if version == "25" {
                std::fs::write(
                    path,
                    include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb"),
                )
                .unwrap();
            } else {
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
        }
        let mut source =
            er_diagrams::test_support::dbms::firebird::embedded::connect(&paths[0]).unwrap();
        for ddl in [
            "CREATE DOMAIN ARRAY_DOMAIN AS NUMERIC(10,2)[-2:3,1:4]",
            "CREATE TABLE ARRAY_SAMPLE (A INTEGER[-3:4,2:6], B VARCHAR(8)[0:3] CHARACTER SET UTF8, C ARRAY_DOMAIN)",
        ] {
            source
                .execute(ddl, ())
                .unwrap_or_else(|error| panic!("{version}: {ddl}: {error}"));
        }
        let sql = "SELECT TRIM(rf.RDB$FIELD_NAME), d.RDB$DIMENSION, d.RDB$LOWER_BOUND, d.RDB$UPPER_BOUND FROM RDB$RELATION_FIELDS rf JOIN RDB$FIELD_DIMENSIONS d ON d.RDB$FIELD_NAME=rf.RDB$FIELD_SOURCE WHERE rf.RDB$RELATION_NAME='ARRAY_SAMPLE' ORDER BY 1, 2";
        let original: Vec<(String, i32, i32, i32)> = source.query(sql, ()).unwrap();
        assert_eq!(original.len(), 5);
        let type_sql = "SELECT TRIM(rf.RDB$FIELD_NAME), f.RDB$FIELD_TYPE, f.RDB$FIELD_SUB_TYPE, f.RDB$FIELD_SCALE, f.RDB$FIELD_PRECISION, f.RDB$CHARACTER_LENGTH, f.RDB$CHARACTER_SET_ID FROM RDB$RELATION_FIELDS rf JOIN RDB$FIELDS f ON f.RDB$FIELD_NAME=rf.RDB$FIELD_SOURCE WHERE rf.RDB$RELATION_NAME='ARRAY_SAMPLE' ORDER BY 1";
        type TypeRow = (
            String,
            i32,
            Option<i32>,
            Option<i32>,
            Option<i32>,
            Option<i32>,
            Option<i32>,
        );
        let original_types: Vec<TypeRow> = source.query(type_sql, ()).unwrap();
        drop(source);
        let preview = registry
            .read_source(&system.file_source(paths[0].clone()).unwrap(), None)
            .unwrap();
        preview.require_complete().unwrap();
        let schema =
            er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
        let table = schema
            .tables
            .iter()
            .find(|table| table.name == "ARRAY_SAMPLE")
            .unwrap();
        let script = system
            .script_tables(&schema, Some(table.id), Default::default())
            .unwrap();
        let mut replay =
            er_diagrams::test_support::dbms::firebird::embedded::connect(&paths[1]).unwrap();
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
                    .unwrap_or_else(|error| panic!("{version}: {ddl}: {error}"));
            }
        }
        let actual: Vec<(String, i32, i32, i32)> = replay.query(sql, ()).unwrap();
        assert_eq!(actual, original);
        let actual_types: Vec<TypeRow> = replay.query(type_sql, ()).unwrap();
        assert_eq!(actual_types, original_types);
    }
}

#[test]
fn missing_array_bounds_block_scripting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid-array.fdb");
    std::fs::write(
        &path,
        include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb"),
    )
    .unwrap();
    let mut source = er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
    source
        .execute("CREATE TABLE BAD_ARRAY (A INTEGER[1:4])", ())
        .unwrap();
    source
        .execute("CREATE DOMAIN BAD_DOMAIN AS INTEGER[1:4]", ())
        .unwrap();
    source
        .execute("CREATE TABLE BAD_DOMAIN_TABLE (A BAD_DOMAIN)", ())
        .unwrap();
    source.execute("DELETE FROM RDB$FIELD_DIMENSIONS WHERE RDB$FIELD_NAME = (SELECT RDB$FIELD_SOURCE FROM RDB$RELATION_FIELDS WHERE RDB$RELATION_NAME='BAD_ARRAY' AND RDB$FIELD_NAME='A')", ()).unwrap();
    source
        .execute(
            "DELETE FROM RDB$FIELD_DIMENSIONS WHERE RDB$FIELD_NAME = 'BAD_DOMAIN'",
            (),
        )
        .unwrap();
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    assert!(
        preview
            .warnings
            .iter()
            .any(|warning| warning.contains("BAD_ARRAY.A")),
        "{:?}",
        preview.warnings
    );
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let table = schema
        .tables
        .iter()
        .find(|table| table.name == "BAD_ARRAY")
        .unwrap();
    assert!(
        system
            .script_tables(&schema, Some(table.id), Default::default())
            .is_err()
    );
    let table = schema
        .tables
        .iter()
        .find(|table| table.name == "BAD_DOMAIN_TABLE")
        .unwrap();
    assert!(
        system
            .script_tables(&schema, Some(table.id), Default::default())
            .is_err()
    );
    assert!(
        preview
            .warnings
            .iter()
            .any(|warning| warning.contains("BAD_DOMAIN"))
    );
}

#[test]
fn malformed_array_types_are_rejected() {
    use er_diagrams::test_support::dbms::firebird::Firebird;
    use er_diagrams::test_support::ddl::type_declaration;
    use er_diagrams::test_support::diagram::Column;
    let mut column = Column {
        id: 1,
        name: "A".into(),
        data_type: String::new(),
        length: None,
        primary_key: false,
        nullable: true,
    };
    for invalid in [
        "INTEGER[]",
        "INTEGER[1]",
        "INTEGER[3:1]",
        "INTEGER[1:2147483648]",
        "INTEGER[1:2,]",
        "INTEGER[1:2]; DROP TABLE T",
        "INTEGER[1:2] NOT NULL",
        "INTEGER[1:2][3:4]",
        "INTEGER[1:2,0:1,0:1,0:1,0:1,0:1,0:1,0:1,0:1,0:1,0:1,0:1,0:1,0:1,0:1,0:1,0:1]",
    ] {
        column.data_type = invalid.into();
        assert!(type_declaration(&column, &Firebird).is_err(), "{invalid}");
    }
}
