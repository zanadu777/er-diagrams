use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::metadata::CatalogKind;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::{Execute, Queryable};

#[test]
fn empty_and_tableless_catalogs_are_readable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tableless.fdb");
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let connection = rsfbclient::builder_native()
        .with_dyn_load(library.to_str().unwrap())
        .with_embedded()
        .user("SYSDBA")
        .db_name(path.to_str().unwrap())
        .create_database()
        .unwrap();
    drop(connection);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let source = system.file_source(path.clone()).unwrap();
    let empty = registry.read_source(&source, None).unwrap();
    empty.require_complete().unwrap();
    assert!(empty.tables.is_empty());
    assert!(empty.plan().is_err());
    let empty_schema =
        er_diagrams::test_support::editor::explorer::physical_schema(&empty).unwrap();
    assert!(empty_schema.tables.is_empty());

    let mut connection =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
    for sql in [
        "CREATE DOMAIN DOM_NUMBER AS INTEGER CHECK (VALUE > 0)",
        "CREATE SEQUENCE SEQ_NUMBER START WITH 10 INCREMENT BY 2",
        "CREATE VIEW VIEW_NUMBER AS SELECT 42 AS VALUE_NUMBER FROM RDB$DATABASE",
        "CREATE PROCEDURE P_NUMBER RETURNS (N INTEGER) AS BEGIN N = 42; SUSPEND; END",
        "CREATE FUNCTION F_NUMBER RETURNS INTEGER AS BEGIN RETURN 42; END",
    ] {
        connection
            .execute(sql, ())
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }

    drop(connection);
    let preview = registry.read_source(&source, None).unwrap();
    preview.require_complete().unwrap();
    assert!(preview.tables.is_empty());
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let replay_path = dir.path().join("tableless-replay.fdb");
    let mut replay = rsfbclient::builder_native()
        .with_dyn_load(library.to_str().unwrap())
        .with_embedded()
        .user("SYSDBA")
        .db_name(replay_path.to_str().unwrap())
        .create_database()
        .unwrap();
    for object in [
        ObjectScript::Catalog(CatalogKind::Domain, Some("DOM_NUMBER".into())),
        ObjectScript::Sequence("SEQ_NUMBER".into()),
        ObjectScript::Views,
        ObjectScript::Procedure("P_NUMBER".into()),
        ObjectScript::Function("F_NUMBER".into()),
    ] {
        let script = generate(&schema, system, &object, IdentifierQuoting::WhenNeeded).unwrap();
        assert!(script.contains("CREATE"), "{script}");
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
    }
    let value: Option<(i32, i32, i32)> = replay
        .query_first(
            "SELECT VALUE_NUMBER, F_NUMBER(), (SELECT N FROM P_NUMBER) FROM VIEW_NUMBER",
            (),
        )
        .unwrap();
    assert_eq!(value, Some((42, 42, 42)));
}

#[test]
fn roles_and_collations_are_available_in_tableless_catalogs() {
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
        let path = dir.path().join(format!("unsupported-{version}.fdb"));
        if version == "25" {
            std::fs::write(
                &path,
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
        let source = system.file_source(path.clone()).unwrap();
        registry
            .read_source(&source, None)
            .unwrap()
            .require_complete()
            .unwrap();
        let mut connection =
            er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
        for sql in [
            "CREATE ROLE REPORT_READER",
            "CREATE COLLATION CUSTOM_UNICODE FOR UTF8 FROM UNICODE",
        ] {
            connection
                .execute(sql, ())
                .unwrap_or_else(|error| panic!("{version}: {sql}: {error}"));
        }
        drop(connection);
        let preview = registry.read_source(&source, None).unwrap();
        assert!(
            preview
                .catalog
                .roles
                .iter()
                .any(|role| role.name == "REPORT_READER")
        );
        assert!(
            preview
                .catalog
                .collations
                .iter()
                .any(|collation| collation.name == "CUSTOM_UNICODE")
        );
        preview.require_complete().unwrap();
    }
}
