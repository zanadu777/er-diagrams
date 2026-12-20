use er_diagrams::test_support::diagram::models::Dbms;

#[test]
fn firebird_source_and_transaction_guards() {
    let mut profile = er_diagrams::test_support::vault::Profile::default();
    profile.dbms = Dbms::Firebird;
    profile.name = "test".into();
    profile.host = "localhost".into();
    profile.port = "3050".into();
    profile.database = "example".into();
    profile.password = "not-persisted".into();
    let source = er_diagrams::test_support::diagram::models::DatabaseSource::from_profile(&profile);
    let serialized = serde_json::to_string(&source).unwrap();
    assert!(!serialized.contains("not-persisted"));
    let decoded: er_diagrams::test_support::diagram::models::DatabaseSource =
        serde_json::from_str(&serialized).unwrap();
    assert_eq!(decoded, source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    assert!(registry.read_source(&source, None).is_err());
    let mut backend = registry
        .get(Dbms::Firebird)
        .query_backend(&source, Some(profile))
        .unwrap();
    for sql in [
        "COMMIT",
        "ROLLBACK",
        "SAVEPOINT a",
        "SET TRANSACTION READ ONLY",
    ] {
        assert!(backend.execute(sql).failed, "{sql}");
    }
}

#[test]
#[cfg(all(windows, target_arch = "x86_64"))]
fn firebird_embedded_query_transactions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("transactions.fdb");
    std::fs::write(
        &path,
        include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird3.fdb"),
    )
    .unwrap();
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let source = system.file_source(path).unwrap();
    let mut backend = system.query_backend(&source, None).unwrap();
    backend.connect().unwrap();
    let result = backend.execute("CREATE TABLE QUERY_TRANSACTIONS (ID INTEGER)");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(false));
    let result = backend.execute("BEGIN");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(true));
    let result = backend.execute("INSERT INTO QUERY_TRANSACTIONS VALUES (1)");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(true));
    let result = backend.execute("SELECT COUNT(*) FROM QUERY_TRANSACTIONS");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows[0][0], "1");
    assert_eq!(result.transaction_open, Some(true));
    let result = backend.execute("ROLLBACK");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(false));
    let result = backend.execute("SELECT COUNT(*) FROM QUERY_TRANSACTIONS");
    assert_eq!(result.sets[0].rows[0][0], "0");
    assert!(!backend.execute("BEGIN").failed);
    assert!(
        !backend
            .execute("INSERT INTO QUERY_TRANSACTIONS VALUES (2)")
            .failed
    );
    let result = backend.execute("COMMIT");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(false));
    assert!(!backend.execute("BEGIN").failed);
    assert!(!backend.execute("DELETE FROM QUERY_TRANSACTIONS").failed);
    backend.close();
    backend.connect().unwrap();
    let result = backend.execute("SELECT COUNT(*) FROM QUERY_TRANSACTIONS");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows[0][0], "1");
    assert!(!backend.execute("BEGIN").failed);
    assert!(!backend.execute("DELETE FROM QUERY_TRANSACTIONS").failed);
    assert!(backend.execute("SELECT * FROM NO_SUCH_TABLE").failed);
    backend.connect().unwrap();
    let result = backend.execute("SELECT COUNT(*) FROM QUERY_TRANSACTIONS");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows[0][0], "1");
    backend.close();
}

#[test]
#[cfg(all(windows, target_arch = "x86_64"))]
fn firebird_embedded_returning_writes() {
    let dir = tempfile::tempdir().unwrap();
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    for (name, bytes) in [
        (
            "fb25.fdb",
            &include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb")[..],
        ),
        (
            "fb3.fdb",
            &include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird3.fdb")[..],
        ),
        (
            "fb4.fdb",
            &include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird4.fdb")[..],
        ),
    ] {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        let source = system.file_source(path).unwrap();
        let mut backend = system.query_backend(&source, None).unwrap();
        backend.connect().unwrap();
        let result = backend.execute(
            "INSERT INTO PARENTS (ID, LABEL) VALUES (10, 'returning') RETURNING ID, LABEL",
        );
        assert!(!result.failed, "{name}: {}", result.message);
        assert_eq!(result.sets[0].columns, vec!["ID", "LABEL"], "{name}");
        assert_eq!(result.sets[0].rows, vec![vec!["10", "returning"]], "{name}");
        assert_eq!(result.transaction_open, Some(false));
        assert!(!backend.execute("BEGIN").failed);
        let result = backend
            .execute("UPDATE PARENTS SET LABEL = 'changed' WHERE ID = 10 RETURNING ID, LABEL");
        assert!(!result.failed, "{name}: {}", result.message);
        assert_eq!(result.sets[0].rows, vec![vec!["10", "changed"]], "{name}");
        assert_eq!(result.transaction_open, Some(true));
        assert!(!backend.execute("ROLLBACK").failed);
        let result = backend.execute("SELECT LABEL FROM PARENTS WHERE ID = 10");
        assert_eq!(result.sets[0].rows, vec![vec!["returning"]], "{name}");
        let result = backend.execute("DELETE FROM PARENTS WHERE ID = 10 RETURNING ID");
        assert!(!result.failed, "{name}: {}", result.message);
        assert_eq!(result.sets[0].rows, vec![vec!["10"]], "{name}");
        let result = backend.execute("SELECT COUNT(*) FROM PARENTS WHERE ID = 10");
        assert_eq!(result.sets[0].rows, vec![vec!["0"]], "{name}");
        backend.close();
    }
}

#[test]
fn firebird_file_rejects_missing_invalid_and_incompatible_files() {
    let dir = tempfile::tempdir().unwrap();
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let path = dir.path().join("example.fdb");
    let source = registry
        .get(Dbms::Firebird)
        .file_source(path.clone())
        .unwrap();
    assert!(registry.read_source(&source, None).is_err());
    assert!(!path.exists());
    std::fs::write(&path, [0u8; 68]).unwrap();
    assert!(
        registry
            .read_source(&source, None)
            .err()
            .unwrap()
            .contains("not have a valid supported Firebird")
    );
    let mut header = [0u8; 68];
    header[0] = 1;
    header[16..18].copy_from_slice(&8192u16.to_le_bytes());
    header[18..20].copy_from_slice(&0x800eu16.to_le_bytes());
    std::fs::write(&path, header).unwrap();
    assert!(
        registry
            .read_source(&source, None)
            .err()
            .unwrap()
            .contains("ODS 14")
    );
    assert_eq!(std::fs::read(&path).unwrap(), header);
    header[18..20].copy_from_slice(&0x800du16.to_le_bytes());
    header[64..66].copy_from_slice(&2u16.to_le_bytes());
    std::fs::write(&path, header).unwrap();
    assert!(
        registry
            .read_source(&source, None)
            .err()
            .unwrap()
            .contains("ODS 13.2")
    );
    assert_eq!(std::fs::read(path).unwrap(), header);
}
