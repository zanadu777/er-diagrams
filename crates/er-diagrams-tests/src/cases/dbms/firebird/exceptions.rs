use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::metadata::CatalogKind;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::{Execute, Queryable};

#[test]
fn exceptions_round_trip_across_firebird_versions() {
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    for version in ["5", "25"] {
        let source_path = dir.path().join(format!("exceptions-{version}-source.fdb"));
        let replay_path = dir.path().join(format!("exceptions-{version}-replay.fdb"));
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
            "CREATE EXCEPTION \"Mixed Exception\" 'Don''t delete; try again. '",
            "CREATE EXCEPTION E_EMPTY ''",
        ] {
            source
                .execute(sql, ())
                .unwrap_or_else(|e| panic!("{version}: {sql}: {e}"));
        }
        let catalog_sql = "SELECT TRIM(RDB$EXCEPTION_NAME), RDB$MESSAGE FROM RDB$EXCEPTIONS WHERE RDB$EXCEPTION_NAME IN ('Mixed Exception', 'E_EMPTY') ORDER BY 1";
        let original: Vec<(String, Option<String>)> = source.query(catalog_sql, ()).unwrap();
        drop(source);
        let registry = er_diagrams::test_support::dbms::Registry::builtin();
        let system = registry.get(Dbms::Firebird);
        let preview = registry
            .read_source(&system.file_source(source_path).unwrap(), None)
            .unwrap();
        let schema =
            er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
        let names = schema.catalog.names(CatalogKind::Exception);
        assert!(names.iter().any(|name| name == "Mixed Exception"));
        let mut replay =
            er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
        for name in ["Mixed Exception", "E_EMPTY"] {
            let script = generate(
                &schema,
                system,
                &ObjectScript::Catalog(CatalogKind::Exception, Some(name.into())),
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
        let actual: Vec<(String, Option<String>)> = replay.query(catalog_sql, ()).unwrap();
        assert_eq!(actual, original);
        let all = generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::Exception, None),
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap();
        assert!(all.contains("Don''t delete; try again. "), "{all}");
    }
}

#[test]
fn missing_exception_message_blocks_only_affected_script() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("missing-exception-message.fdb");
    std::fs::write(
        &path,
        include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb"),
    )
    .unwrap();
    let mut source = er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
    for sql in [
        "CREATE EXCEPTION E_BAD 'lost'",
        "CREATE EXCEPTION E_GOOD 'kept'",
        "UPDATE RDB$EXCEPTIONS SET RDB$MESSAGE = NULL WHERE RDB$EXCEPTION_NAME = 'E_BAD'",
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
            .any(|warning| warning.contains("E_BAD")),
        "{:?}",
        preview.warnings
    );
    assert!(preview.require_complete().is_err());
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let error = generate(
        &schema,
        system,
        &ObjectScript::Catalog(CatalogKind::Exception, Some("E_BAD".into())),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap_err();
    assert!(error.contains("message"), "{error}");
    assert!(
        generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::Exception, Some("E_GOOD".into())),
            IdentifierQuoting::WhenNeeded
        )
        .is_ok()
    );
}
