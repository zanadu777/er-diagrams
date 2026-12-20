use er_diagrams::test_support::diagram::models::Dbms;

#[test]
#[ignore = "requires a Firebird server and fixtures/firebird/schema.sql"]
fn firebird_server_import_and_query() {
    let path =
        std::env::var("ER_DIAGRAMS_FIREBIRD_DATABASE").expect("set ER_DIAGRAMS_FIREBIRD_DATABASE");
    let mut profile = er_diagrams::test_support::vault::Profile::default();
    profile.dbms = Dbms::Firebird;
    profile.host = "127.0.0.1".into();
    profile.port = "3050".into();
    profile.database = path;
    profile.username = "SYSDBA".into();
    profile.password =
        std::env::var("ER_DIAGRAMS_FIREBIRD_PASSWORD").expect("set ER_DIAGRAMS_FIREBIRD_PASSWORD");
    profile.windows_auth = false;
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = er_diagrams::test_support::diagram::models::DatabaseSource::from_profile(&profile);
    let preview = registry.read_source(&source, Some(&profile)).unwrap();
    assert_eq!(preview.tables.len(), 4);
    assert_eq!(preview.links.len(), 3);
    let parent = preview
        .tables
        .iter()
        .find(|table| table.name == "PARENTS")
        .unwrap();
    assert!(parent.columns[0].primary_key);
    assert!(preview.views.iter().any(|view| {
        view.name == "PARENT_VIEW"
            && view
                .definition
                .as_deref()
                .is_some_and(|definition| definition.contains("SELECT"))
    }));
    assert!(preview.warnings.is_empty(), "{:?}", preview.warnings);
    preview.require_complete().unwrap();
    let restored = source.connection_profile().unwrap();
    assert_eq!(restored.database, profile.database);
    assert!(restored.password.is_empty());
    let mut counter = registry
        .get(Dbms::Firebird)
        .query_backend(&source, Some(profile.clone()))
        .unwrap();
    assert_eq!(
        er_diagrams::test_support::dbms::query::count_table_rows(
            counter.as_mut(),
            registry.get(Dbms::Firebird),
            None,
            "PARENTS"
        )
        .unwrap(),
        1
    );
    let mut backend = registry
        .get(Dbms::Firebird)
        .query_backend(&source, Some(profile))
        .unwrap();
    backend.connect().unwrap();
    let result = backend.execute("SELECT ID, LABEL FROM PARENTS");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows[0], ["1", "sample"]);
    let empty = backend.execute("SELECT ID FROM PARENTS WHERE 1 = 0");
    assert!(!empty.failed, "{}", empty.message);
    assert_eq!(empty.sets[0].columns, ["ID"]);
    assert!(empty.sets[0].rows.is_empty());
    assert!(backend.execute("COMMIT").failed);
    assert!(
        backend
            .execute("SELECT 1 FROM RDB$DATABASE; SELECT 2 FROM RDB$DATABASE")
            .failed
    );
    let result = backend.execute("UPDATE PARENTS SET LABEL = 'sample' WHERE ID = 1");
    assert!(!result.failed, "{}", result.message);
    let returned = backend.execute("UPDATE PARENTS SET LABEL = 'sample' WHERE ID = 1 RETURNING ID");
    assert!(returned.failed);
    assert!(returned.message.contains("RETURNING"));
    assert!(backend.execute("SELECT * FROM NO_SUCH_TABLE").failed);
    backend.connect().unwrap();
    assert!(!backend.execute("SELECT ID FROM PARENTS").failed);
    backend.close();
    let mut counter = registry
        .get(Dbms::Firebird)
        .query_backend(&source, Some(restored))
        .unwrap();
    assert!(counter.connect().is_err());
}
