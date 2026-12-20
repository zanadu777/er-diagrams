use er_diagrams::test_support::diagram::models::Dbms;

#[test]
#[ignore = "requires ER_DIAGRAMS_DUCKDB_FIXTURE pointing to a TPC-H database"]
fn tpch_fixture_import() {
    let path = std::path::PathBuf::from(
        std::env::var_os("ER_DIAGRAMS_DUCKDB_FIXTURE").expect("set ER_DIAGRAMS_DUCKDB_FIXTURE"),
    );
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let entries = er_diagrams::test_support::editor::explorer_folders::read_directory(
        path.parent().unwrap(),
        &registry,
    )
    .unwrap();
    assert_eq!(
        entries
            .iter()
            .find(|entry| entry.path == path)
            .unwrap()
            .dbms,
        Some(Dbms::DuckDb)
    );
    let source = registry.get(Dbms::DuckDb).file_source(path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    assert_eq!(preview.tables.len(), 8);
    for name in [
        "customer", "lineitem", "nation", "orders", "part", "partsupp", "region", "supplier",
    ] {
        assert!(
            preview
                .tables
                .iter()
                .any(|table| table.schema_name.as_deref() == Some("main") && table.name == name),
            "missing {name}"
        );
    }
    assert!(preview.warnings.is_empty(), "{:?}", preview.warnings);
}
