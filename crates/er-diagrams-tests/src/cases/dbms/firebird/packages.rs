use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::metadata::CatalogKind;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::{Execute, Queryable};

#[test]
fn package_headers_bodies_and_packaged_routines_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let source_path = dir.path().join("package-source.fdb");
    let replay_path = dir.path().join("package-replay.fdb");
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
        "CREATE PACKAGE \"Mixed Package\" SQL SECURITY DEFINER AS BEGIN FUNCTION F_ADD(X INTEGER = 2) RETURNS INTEGER; PROCEDURE P_NUM RETURNS (N INTEGER); END",
        "CREATE PACKAGE BODY \"Mixed Package\" AS BEGIN FUNCTION F_ADD(X INTEGER) RETURNS INTEGER AS BEGIN RETURN X + 1; END PROCEDURE P_NUM RETURNS (N INTEGER) AS BEGIN N = F_ADD(); SUSPEND; END END",
        "CREATE PACKAGE PKG_HEADER AS BEGIN FUNCTION F_EMPTY RETURNS INTEGER; END",
    ] {
        source
            .execute(sql, ())
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    let rows: Vec<(String, Option<i32>)> = source.query("SELECT TRIM(RDB$PACKAGE_NAME), RDB$VALID_BODY_FLAG FROM RDB$PACKAGES WHERE COALESCE(RDB$SYSTEM_FLAG,0)=0 ORDER BY 1", ()).unwrap();
    assert_eq!(
        rows,
        vec![
            ("Mixed Package".into(), Some(1)),
            ("PKG_HEADER".into(), None)
        ]
    );
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(source_path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    assert_eq!(schema.catalog.names(CatalogKind::Package).len(), 2);
    let object = ObjectScript::Catalog(CatalogKind::Package, Some("Mixed Package".into()));
    let script = generate(&schema, system, &object, IdentifierQuoting::WhenNeeded).unwrap();
    assert!(
        script.contains("CREATE PACKAGE \"Mixed Package\" SQL SECURITY DEFINER"),
        "{script}"
    );
    let (header, body) = script.split_once("\n\nCREATE PACKAGE BODY ").unwrap();
    let header = header
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
    let body = format!("CREATE PACKAGE BODY {body}");
    let mut replay =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
    replay
        .execute(header.trim().trim_end_matches(';'), ())
        .unwrap_or_else(|e| panic!("{header}: {e}"));
    replay
        .execute(body.trim().trim_end_matches(';'), ())
        .unwrap_or_else(|e| panic!("{body}: {e}"));
    let value: Option<(i32, i32)> = replay.query_first("SELECT \"Mixed Package\".F_ADD(), (SELECT N FROM \"Mixed Package\".P_NUM) FROM RDB$DATABASE", ()).unwrap();
    assert_eq!(value, Some((3, 3)));
    let header_only = generate(
        &schema,
        system,
        &ObjectScript::Catalog(CatalogKind::Package, Some("PKG_HEADER".into())),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        !header_only.contains("CREATE PACKAGE BODY"),
        "{header_only}"
    );
    let all = generate(
        &schema,
        system,
        &ObjectScript::Catalog(CatalogKind::Package, None),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        all.find("CREATE PACKAGE \"PKG_HEADER\"").unwrap()
            < all.find("CREATE PACKAGE BODY").unwrap(),
        "{all}"
    );
    assert!(
        generate(
            &schema,
            system,
            &ObjectScript::Function("Mixed Package.F_ADD".into()),
            IdentifierQuoting::WhenNeeded
        )
        .is_err()
    );
}

#[test]
fn invalid_package_body_blocks_package_scripting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid-package.fdb");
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
        "CREATE PACKAGE PKG_INVALID AS BEGIN FUNCTION F_VALUE(X INTEGER) RETURNS INTEGER; END",
        "CREATE PACKAGE BODY PKG_INVALID AS BEGIN FUNCTION F_VALUE(X INTEGER) RETURNS INTEGER AS BEGIN RETURN X; END END",
        "ALTER PACKAGE PKG_INVALID AS BEGIN FUNCTION F_VALUE(X VARCHAR(20)) RETURNS INTEGER; END",
        "CREATE PACKAGE PKG_GOOD AS BEGIN FUNCTION F_VALUE RETURNS INTEGER; END",
    ] {
        source
            .execute(sql, ())
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }

    let flag: Option<(Option<i32>,)> = source
        .query_first(
            "SELECT RDB$VALID_BODY_FLAG FROM RDB$PACKAGES WHERE RDB$PACKAGE_NAME='PKG_INVALID'",
            (),
        )
        .unwrap();
    assert_eq!(flag, Some((Some(0),)));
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
            .any(|warning| warning.contains("PKG_INVALID")),
        "{:?}",
        preview.warnings
    );
    assert!(preview.require_complete().is_err());
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let error = generate(
        &schema,
        system,
        &ObjectScript::Catalog(CatalogKind::Package, Some("PKG_INVALID".into())),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap_err();
    assert!(error.contains("invalid"), "{error}");
    assert!(
        generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::Package, Some("PKG_GOOD".into())),
            IdentifierQuoting::WhenNeeded
        )
        .is_ok()
    );
}

#[test]
fn firebird3_packages_round_trip_without_sql_security_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("package-fb3.fdb");
    std::fs::write(
        &path,
        include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird3.fdb"),
    )
    .unwrap();
    let mut source = er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
    for sql in [
        "CREATE PACKAGE PKG_LEGACY AS BEGIN FUNCTION F_VALUE(X INTEGER) RETURNS INTEGER; END",
        "CREATE PACKAGE BODY PKG_LEGACY AS BEGIN FUNCTION F_VALUE(X INTEGER) RETURNS INTEGER AS BEGIN RETURN X + 1; END END",
    ] {
        source
            .execute(sql, ())
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(path.clone()).unwrap(), None)
        .unwrap();
    let package = preview
        .catalog
        .packages
        .iter()
        .find(|package| package.name == "PKG_LEGACY")
        .unwrap();
    assert!(package.unsupported.is_empty(), "{:?}", package.unsupported);
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let script = generate(
        &schema,
        system,
        &ObjectScript::Catalog(CatalogKind::Package, Some("PKG_LEGACY".into())),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(!script.contains("SQL SECURITY"), "{script}");
    let (header, body) = script.split_once("\n\nCREATE PACKAGE BODY ").unwrap();
    let header = header
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
    let body = format!("CREATE PACKAGE BODY {body}");
    let mut replay = er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
    replay.execute("DROP PACKAGE BODY PKG_LEGACY", ()).unwrap();
    replay.execute("DROP PACKAGE PKG_LEGACY", ()).unwrap();
    replay
        .execute(header.trim().trim_end_matches(';'), ())
        .unwrap_or_else(|e| panic!("{header}: {e}"));
    replay
        .execute(body.trim().trim_end_matches(';'), ())
        .unwrap_or_else(|e| panic!("{body}: {e}"));
    let value: Option<(i32,)> = replay
        .query_first("SELECT PKG_LEGACY.F_VALUE(7) FROM RDB$DATABASE", ())
        .unwrap();
    assert_eq!(value, Some((8,)));
}
