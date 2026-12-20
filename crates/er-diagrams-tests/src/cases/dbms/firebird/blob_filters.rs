use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::metadata::CatalogKind;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::{Execute, Queryable};

#[test]
fn blob_filter_declarations_round_trip_on_firebird_25_and_5() {
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    for version in ["5", "25"] {
        let source_path = dir.path().join(format!("filters-{version}-source.fdb"));
        let replay_path = dir.path().join(format!("filters-{version}-replay.fdb"));
        for path in [&source_path, &replay_path] {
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
            er_diagrams::test_support::dbms::firebird::embedded::connect(&source_path).unwrap();
        for sql in [
            "DECLARE FILTER \"Mixed Filter\" INPUT_TYPE 1 OUTPUT_TYPE -4 ENTRY_POINT ' entry''name' MODULE_NAME ' module''name '",
            "DECLARE FILTER FILTER_TWO INPUT_TYPE -4 OUTPUT_TYPE 0 ENTRY_POINT 'other' MODULE_NAME 'filterlib'",
            "DECLARE EXTERNAL FUNCTION SPACE_UDF (INTEGER) RETURNS INTEGER BY VALUE ENTRY_POINT ' entry''point' MODULE_NAME ' module''name '",
        ] {
            source
                .execute(sql, ())
                .unwrap_or_else(|e| panic!("{version}: {sql}: {e}"));
        }
        let sql = "SELECT TRIM(RDB$FUNCTION_NAME), RDB$INPUT_SUB_TYPE, RDB$OUTPUT_SUB_TYPE, RDB$MODULE_NAME, TRIM(TRAILING FROM RDB$ENTRYPOINT) FROM RDB$FILTERS WHERE COALESCE(RDB$SYSTEM_FLAG,0)=0 ORDER BY 1";
        type Row = (
            String,
            Option<i32>,
            Option<i32>,
            Option<String>,
            Option<String>,
        );
        let original: Vec<Row> = source.query(sql, ()).unwrap();
        let function_sql = "SELECT RDB$MODULE_NAME, TRIM(TRAILING FROM RDB$ENTRYPOINT) FROM RDB$FUNCTIONS WHERE RDB$FUNCTION_NAME = 'SPACE_UDF'";
        let original_function: Vec<(String, String)> = source.query(function_sql, ()).unwrap();
        assert_eq!(
            original_function,
            vec![(" module'name ".into(), " entry'point".into())]
        );
        drop(source);
        let registry = er_diagrams::test_support::dbms::Registry::builtin();
        let system = registry.get(Dbms::Firebird);
        let preview = registry
            .read_source(&system.file_source(source_path).unwrap(), None)
            .unwrap();
        assert!(
            preview
                .warnings
                .iter()
                .all(|warning| !warning.contains("BLOB filter")),
            "{:?}",
            preview.warnings
        );
        let schema =
            er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
        assert_eq!(schema.catalog.names(CatalogKind::BlobFilter).len(), 2);
        let mut replay =
            er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
        for name in ["Mixed Filter", "FILTER_TWO"] {
            let script = generate(
                &schema,
                system,
                &ObjectScript::Catalog(CatalogKind::BlobFilter, Some(name.into())),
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
                .unwrap_or_else(|e| panic!("{version}: {ddl}: {e}"));
        }
        let function = generate(
            &schema,
            system,
            &ObjectScript::Function("SPACE_UDF".into()),
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap();
        let ddl = function
            .lines()
            .filter(|line| !line.starts_with("--"))
            .collect::<Vec<_>>()
            .join("\n");
        replay
            .execute(ddl.trim().trim_end_matches(';'), ())
            .unwrap_or_else(|e| panic!("{version}: {ddl}: {e}"));
        let actual: Vec<Row> = replay.query(sql, ()).unwrap();
        assert_eq!(actual, original);
        let actual_function: Vec<(String, String)> = replay.query(function_sql, ()).unwrap();
        assert_eq!(actual_function, original_function);
    }
}

#[test]
fn unavailable_blob_filter_module_blocks_scripting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid-filter.fdb");
    std::fs::write(
        &path,
        include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb"),
    )
    .unwrap();
    let mut source = er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
    for sql in [
        "DECLARE FILTER FILTER_BAD INPUT_TYPE 1 OUTPUT_TYPE -4 ENTRY_POINT 'entry' MODULE_NAME 'module'",
        "UPDATE RDB$FILTERS SET RDB$MODULE_NAME = NULL WHERE RDB$FUNCTION_NAME = 'FILTER_BAD'",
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
    assert!(
        preview
            .warnings
            .iter()
            .any(|warning| warning.contains("FILTER_BAD")),
        "{:?}",
        preview.warnings
    );
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    assert!(
        generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::BlobFilter, Some("FILTER_BAD".into())),
            IdentifierQuoting::WhenNeeded
        )
        .is_err()
    );
}
