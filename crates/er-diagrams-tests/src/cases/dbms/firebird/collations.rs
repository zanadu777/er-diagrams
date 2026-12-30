use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::metadata::CatalogKind;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::{Execute, Queryable};

#[test]
fn custom_collation_declarations_round_trip() {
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
        let paths = ["source", "replay", "table-replay"]
            .map(|part| dir.path().join(format!("{version}-{part}.fdb")));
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
        for sql in [
            "CREATE COLLATION Z_BASE FOR UTF8 FROM UNICODE CASE INSENSITIVE 'NUMERIC-SORT=1'",
            "CREATE COLLATION A_DERIVED FOR UTF8 FROM Z_BASE NO PAD ACCENT INSENSITIVE",
            "CREATE COLLATION \"Mixed Collation\" FOR UTF8 FROM EXTERNAL ('UNICODE')",
            "CREATE DOMAIN DOM_CUSTOM AS VARCHAR(20) CHARACTER SET UTF8 COLLATE Z_BASE",
            "CREATE TABLE T_CUSTOM (A DOM_CUSTOM, B VARCHAR(20) CHARACTER SET UTF8 COLLATE A_DERIVED, C VARCHAR(20) CHARACTER SET UTF8 COLLATE \"Mixed Collation\")",
        ] {
            source
                .execute(sql, ())
                .unwrap_or_else(|error| panic!("{version}: {sql}: {error}"));
        }
        let sql = "SELECT TRIM(c.RDB$COLLATION_NAME), TRIM(cs.RDB$CHARACTER_SET_NAME), TRIM(TRAILING FROM c.RDB$BASE_COLLATION_NAME), c.RDB$COLLATION_ATTRIBUTES, c.RDB$SPECIFIC_ATTRIBUTES FROM RDB$COLLATIONS c JOIN RDB$CHARACTER_SETS cs ON cs.RDB$CHARACTER_SET_ID=c.RDB$CHARACTER_SET_ID WHERE COALESCE(c.RDB$SYSTEM_FLAG,0)=0 ORDER BY 1";
        type Row = (String, String, String, i32, Option<String>);
        let original: Vec<Row> = source.query(sql, ()).unwrap();
        let (charset,): (Option<String>,) = source.query_first(
            "SELECT TRIM(RDB$CHARACTER_SET_NAME) FROM RDB$DATABASE", (),
        ).unwrap().unwrap();
        let charset = charset.unwrap_or_else(|| "NONE".into());
        let (collation,): (String,) = source.query_first(
            "SELECT TRIM(RDB$DEFAULT_COLLATE_NAME) FROM RDB$CHARACTER_SETS WHERE RDB$CHARACTER_SET_NAME=?", (&charset,),
        ).unwrap().unwrap();
        drop(source);
        let preview = registry
            .read_source(&system.file_source(paths[0].clone()).unwrap(), None)
            .unwrap();
        preview.require_complete().unwrap();
        assert_eq!(preview.database_properties.as_ref().unwrap()["character_set"], charset);
        assert_eq!(preview.database_properties.as_ref().unwrap()["collation"], collation);
        let schema =
            er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
        assert_eq!(schema.catalog.names(CatalogKind::Collation).len(), 3);
        let script = generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::Collation, None),
            IdentifierQuoting::WhenNeeded,
        )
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
        let actual: Vec<Row> = replay.query(sql, ()).unwrap();
        assert_eq!(actual, original);
        let table = schema
            .tables
            .iter()
            .find(|table| table.name == "T_CUSTOM")
            .unwrap();
        let script = system
            .script_tables(&schema, Some(table.id), IdentifierQuoting::WhenNeeded)
            .unwrap();
        assert!(
            script.find("CREATE COLLATION").unwrap() < script.find("CREATE DOMAIN").unwrap(),
            "{script}"
        );
        let mut table_replay =
            er_diagrams::test_support::dbms::firebird::embedded::connect(&paths[2]).unwrap();
        for statement in script.split(";\n") {
            let ddl = statement
                .lines()
                .filter(|line| !line.starts_with("--"))
                .collect::<Vec<_>>()
                .join("\n");
            let ddl = ddl.trim().trim_end_matches(';').trim();
            if !ddl.is_empty() {
                table_replay
                    .execute(ddl, ())
                    .unwrap_or_else(|error| panic!("{version}: {ddl}: {error}"));
            }
        }
        let actual: Vec<Row> = table_replay.query(sql, ()).unwrap();
        assert_eq!(actual, original);
        let column_sql = "SELECT TRIM(rf.RDB$FIELD_NAME), TRIM(c.RDB$COLLATION_NAME) FROM RDB$RELATION_FIELDS rf JOIN RDB$FIELDS f ON f.RDB$FIELD_NAME=rf.RDB$FIELD_SOURCE JOIN RDB$COLLATIONS c ON c.RDB$CHARACTER_SET_ID=f.RDB$CHARACTER_SET_ID AND c.RDB$COLLATION_ID=COALESCE(rf.RDB$COLLATION_ID,f.RDB$COLLATION_ID) WHERE rf.RDB$RELATION_NAME='T_CUSTOM' ORDER BY 1";
        let source =
            er_diagrams::test_support::dbms::firebird::embedded::connect(&paths[0]).unwrap();
        let mut source = source;
        let original_columns: Vec<(String, String)> = source.query(column_sql, ()).unwrap();
        let actual_columns: Vec<(String, String)> = table_replay.query(column_sql, ()).unwrap();
        assert_eq!(actual_columns, original_columns);
    }
}

#[test]
fn missing_collation_metadata_blocks_scripting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid-collation.fdb");
    std::fs::write(
        &path,
        include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb"),
    )
    .unwrap();
    let mut source = er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
    source
        .execute("CREATE COLLATION BAD_COLL FOR UTF8 FROM UNICODE", ())
        .unwrap();
    source
        .execute(
            "CREATE DOMAIN BAD_DOMAIN AS VARCHAR(12) CHARACTER SET UTF8 COLLATE BAD_COLL",
            (),
        )
        .unwrap();
    source.execute("CREATE TABLE BAD_TABLE (A BAD_DOMAIN, B VARCHAR(12) CHARACTER SET UTF8 COLLATE BAD_COLL)", ()).unwrap();
    source.execute("UPDATE RDB$COLLATIONS SET RDB$BASE_COLLATION_NAME = NULL WHERE RDB$COLLATION_NAME = 'BAD_COLL'", ()).unwrap();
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
            .any(|warning| warning.contains("BAD_COLL"))
    );
    let mut schema =
        er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    assert!(
        generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::Collation, Some("BAD_COLL".into())),
            IdentifierQuoting::WhenNeeded
        )
        .is_err()
    );
    let table = schema
        .tables
        .iter()
        .find(|table| table.name == "BAD_TABLE")
        .unwrap();
    assert!(
        system
            .script_tables(&schema, Some(table.id), IdentifierQuoting::WhenNeeded)
            .is_err()
    );
    let collation = schema
        .catalog
        .collations
        .iter_mut()
        .find(|item| item.name == "BAD_COLL")
        .unwrap();
    collation.external_name = Some("UNICODE".into());
    collation.attributes = Some(8);
    assert!(
        generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::Collation, Some("BAD_COLL".into())),
            IdentifierQuoting::WhenNeeded,
        )
        .is_err()
    );
}
