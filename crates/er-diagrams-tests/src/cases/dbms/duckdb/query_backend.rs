use er_diagrams::test_support::diagram::models::Dbms;

#[test]
fn query_limits_single_statement_and_transaction_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("query.duckdb");
    let connection = duckdb::Connection::open(&path).unwrap();
    connection
        .execute_batch("CREATE TABLE example (name VARCHAR)")
        .unwrap();
    drop(connection);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = registry.get(Dbms::DuckDb).file_source(path).unwrap();
    let mut backend = registry
        .get(Dbms::DuckDb)
        .query_backend(&source, None)
        .unwrap();
    backend.connect().unwrap();

    let result = backend.execute("SELECT i FROM range(10001) AS t(i)");
    assert!(!result.failed, "{}", result.message);
    assert!(result.truncated);
    assert_eq!(
        result.sets[0].rows.len(),
        er_diagrams::test_support::dbms::query::MAX_ROWS
    );
    assert!(backend.execute("SELECT 1; SELECT 2").failed);
    assert!(
        backend
            .execute("BEGIN; CREATE TABLE should_not_exist (id INTEGER); COMMIT;")
            .failed
    );
    let result = backend.execute(
        "SELECT COUNT(*) FROM information_schema.tables WHERE table_name = 'should_not_exist'",
    );
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows[0][0], "0");

    let result = backend.execute("CREATE TABLE second (name VARCHAR)");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(false));
    let result = backend.execute("BEGIN TRANSACTION");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(true));
    let result = backend.execute("INSERT INTO second VALUES ('temporary')");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(true));
    let result = backend.execute("ROLLBACK");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(false));
    let result = backend.execute("SELECT COUNT(*) FROM second");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows[0][0], "0");

    let result = backend
        .execute("INSERT INTO example SELECT i::VARCHAR FROM range(10001) t(i) RETURNING name");
    assert!(!result.failed, "{}", result.message);
    assert!(result.truncated);
    assert_eq!(
        result.sets[0].rows.len(),
        er_diagrams::test_support::dbms::query::MAX_ROWS
    );
    let result = backend.execute("SELECT COUNT(*) FROM example");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows[0][0], "10001");

    assert_eq!(backend.execute("BEGIN").transaction_open, Some(true));
    assert!(!backend.execute("DELETE FROM example").failed);
    backend.close();
    backend.connect().unwrap();
    let result = backend.execute("SELECT COUNT(*) FROM example");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows[0][0], "10001");
    assert_eq!(result.transaction_open, Some(false));

    assert_eq!(backend.execute("BEGIN").transaction_open, Some(true));
    assert!(
        !backend
            .execute("INSERT INTO example VALUES ('committed')")
            .failed
    );
    let result = backend.execute("COMMIT");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(false));
    assert_eq!(backend.execute("BEGIN").transaction_open, Some(true));
    assert!(!backend.execute("DELETE FROM example").failed);
    assert!(backend.execute("SELECT * FROM no_such_table").failed);
    backend.connect().unwrap();
    let result = backend.execute("SELECT COUNT(*) FROM example");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows[0][0], "10002");
    assert_eq!(result.transaction_open, Some(false));
    backend.close();
}
