use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::metadata::CatalogKind;
use er_diagrams::test_support::ddl::object_script::ObjectScript;
use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::Execute;

#[test]
fn missing_domain_and_column_sources_block_affected_scripts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("missing-defaults.fdb");
    std::fs::write(
        &path,
        include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb"),
    )
    .unwrap();
    let mut connection =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
    for sql in [
        "CREATE DOMAIN DOM_MISSING_DEFAULT AS INTEGER DEFAULT 7",
        "CREATE DOMAIN DOM_MISSING_CHECK AS INTEGER CHECK (VALUE > 0)",
        "CREATE DOMAIN DOM_BLANK_CHECK AS INTEGER CHECK (VALUE > 0)",
        "CREATE DOMAIN DOM_BLANK_DEFAULT AS INTEGER DEFAULT 4",
        "CREATE DOMAIN DOM_VALID AS INTEGER DEFAULT 1",
        "CREATE TABLE USE_DEFAULT (ID INTEGER PRIMARY KEY, VAL DOM_MISSING_DEFAULT)",
        "CREATE TABLE USE_CHECK (ID INTEGER PRIMARY KEY, VAL DOM_MISSING_CHECK)",
        "CREATE TABLE OVERRIDE_DEFAULT (ID INTEGER PRIMARY KEY, VAL DOM_VALID DEFAULT 2)",
        "CREATE TABLE INLINE_DEFAULT (ID INTEGER PRIMARY KEY, VAL INTEGER DEFAULT 3)",
        "CREATE TABLE USE_BLANK_CHECK (ID INTEGER PRIMARY KEY, VAL DOM_BLANK_CHECK)",
        "CREATE TABLE USE_BLANK_DEFAULT (ID INTEGER PRIMARY KEY, VAL DOM_BLANK_DEFAULT)",
        "CREATE TABLE IMPLICIT_DEFAULT (ID INTEGER PRIMARY KEY, VAL INTEGER)",
        "CREATE TABLE UNAFFECTED (ID INTEGER PRIMARY KEY, VAL DOM_VALID)",
        "UPDATE RDB$FIELDS SET RDB$DEFAULT_SOURCE = NULL WHERE RDB$FIELD_NAME = 'DOM_MISSING_DEFAULT'",
        "UPDATE RDB$FIELDS SET RDB$VALIDATION_SOURCE = NULL WHERE RDB$FIELD_NAME = 'DOM_MISSING_CHECK'",
        "UPDATE RDB$FIELDS SET RDB$VALIDATION_SOURCE = 'CHECK ()' WHERE RDB$FIELD_NAME = 'DOM_BLANK_CHECK'",
        "UPDATE RDB$FIELDS SET RDB$DEFAULT_SOURCE = 'DEFAULT ' WHERE RDB$FIELD_NAME = 'DOM_BLANK_DEFAULT'",
        "UPDATE RDB$FIELDS SET RDB$DEFAULT_VALUE = (SELECT RDB$DEFAULT_VALUE FROM RDB$FIELDS WHERE RDB$FIELD_NAME = 'DOM_VALID'), RDB$DEFAULT_SOURCE = NULL WHERE RDB$FIELD_NAME = (SELECT RDB$FIELD_SOURCE FROM RDB$RELATION_FIELDS WHERE RDB$RELATION_NAME = 'IMPLICIT_DEFAULT' AND RDB$FIELD_NAME = 'VAL')",
        "UPDATE RDB$RELATION_FIELDS SET RDB$DEFAULT_SOURCE = NULL WHERE RDB$RELATION_NAME = 'OVERRIDE_DEFAULT' AND RDB$FIELD_NAME = 'VAL'",
        "UPDATE RDB$RELATION_FIELDS SET RDB$DEFAULT_SOURCE = NULL WHERE RDB$RELATION_NAME = 'INLINE_DEFAULT' AND RDB$FIELD_NAME = 'VAL'",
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
    for expected in [
        "domain 'DOM_MISSING_DEFAULT'",
        "domain 'DOM_MISSING_CHECK'",
        "domain 'DOM_BLANK_CHECK'",
        "domain 'DOM_BLANK_DEFAULT'",
        "default on 'OVERRIDE_DEFAULT.VAL'",
        "default on 'INLINE_DEFAULT.VAL'",
        "default on 'IMPLICIT_DEFAULT.VAL'",
    ] {
        assert!(
            preview.warnings.iter().any(|w| w.contains(expected)),
            "{:?}",
            preview.warnings
        );
    }
    assert!(preview.require_complete().is_err());
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    for (name, reason) in [
        ("DOM_MISSING_DEFAULT", "default source"),
        ("DOM_MISSING_CHECK", "validation source"),
        ("DOM_BLANK_CHECK", "validation source"),
        ("DOM_BLANK_DEFAULT", "default source"),
    ] {
        let error = system
            .script_object(
                &schema,
                &ObjectScript::Catalog(CatalogKind::Domain, Some(name.into())),
                IdentifierQuoting::WhenNeeded,
            )
            .unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
    for name in [
        "USE_DEFAULT",
        "USE_CHECK",
        "OVERRIDE_DEFAULT",
        "INLINE_DEFAULT",
        "IMPLICIT_DEFAULT",
        "USE_BLANK_CHECK",
        "USE_BLANK_DEFAULT",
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
        assert!(error.contains("source"), "{name}: {error}");
    }
    let id = schema
        .tables
        .iter()
        .find(|table| table.name == "UNAFFECTED")
        .unwrap()
        .id;
    assert!(
        system
            .script_tables(&schema, Some(id), IdentifierQuoting::WhenNeeded)
            .is_ok()
    );
}
