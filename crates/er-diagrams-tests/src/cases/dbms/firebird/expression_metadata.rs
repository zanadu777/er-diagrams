use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::Execute;

#[test]
fn missing_computed_and_index_source_blocks_scripting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("missing-expressions.fdb");
    std::fs::write(
        &path,
        include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb"),
    )
    .unwrap();
    let mut connection =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
    for sql in [
        "CREATE TABLE COMPUTED_TEST (ID INTEGER PRIMARY KEY, VAL INTEGER, DOUBLED COMPUTED BY (VAL * 2))",
        "CREATE TABLE INDEX_TEST (ID INTEGER PRIMARY KEY, VAL INTEGER)",
        "CREATE INDEX IX_EXPRESSION ON INDEX_TEST COMPUTED BY (VAL * 2)",
        "CREATE TABLE BLANK_COMPUTED (ID INTEGER PRIMARY KEY, VAL INTEGER, DOUBLED COMPUTED BY (VAL * 2))",
        "CREATE TABLE BLANK_INDEX (ID INTEGER PRIMARY KEY, VAL INTEGER)",
        "CREATE INDEX IX_BLANK ON BLANK_INDEX COMPUTED BY (VAL * 2)",
        "UPDATE RDB$FIELDS SET RDB$COMPUTED_SOURCE = NULL WHERE RDB$FIELD_NAME = (SELECT RDB$FIELD_SOURCE FROM RDB$RELATION_FIELDS WHERE RDB$RELATION_NAME = 'COMPUTED_TEST' AND RDB$FIELD_NAME = 'DOUBLED')",
        "UPDATE RDB$INDICES SET RDB$EXPRESSION_SOURCE = NULL WHERE RDB$INDEX_NAME = 'IX_EXPRESSION'",
        "UPDATE RDB$FIELDS SET RDB$COMPUTED_SOURCE = 'COMPUTED BY ()' WHERE RDB$FIELD_NAME = (SELECT RDB$FIELD_SOURCE FROM RDB$RELATION_FIELDS WHERE RDB$RELATION_NAME = 'BLANK_COMPUTED' AND RDB$FIELD_NAME = 'DOUBLED')",
        "UPDATE RDB$INDICES SET RDB$EXPRESSION_SOURCE = '()' WHERE RDB$INDEX_NAME = 'IX_BLANK'",
    ] {
        connection
            .execute(sql, ())
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    drop(connection);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    assert!(
        preview
            .warnings
            .iter()
            .any(|w| w.contains("computed column 'COMPUTED_TEST.DOUBLED'")),
        "{:?}",
        preview.warnings
    );
    assert!(
        preview
            .warnings
            .iter()
            .any(|w| w.contains("expression index 'IX_EXPRESSION'")),
        "{:?}",
        preview.warnings
    );
    for expected in [
        "computed column 'BLANK_COMPUTED.DOUBLED'",
        "expression index 'IX_BLANK'",
    ] {
        assert!(
            preview.warnings.iter().any(|w| w.contains(expected)),
            "{:?}",
            preview.warnings
        );
    }
    assert!(preview.require_complete().is_err());
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    for name in [
        "COMPUTED_TEST",
        "INDEX_TEST",
        "BLANK_COMPUTED",
        "BLANK_INDEX",
    ] {
        let id = schema
            .tables
            .iter()
            .find(|table| table.name == name)
            .unwrap()
            .id;
        let error = system
            .script_tables(&schema, Some(id), IdentifierQuoting::WhenNeeded)
            .unwrap_err();
        assert!(error.contains("expression metadata"), "{error}");
    }
}
