use er_diagrams::test_support::diagram::models::Dbms;

#[test]
fn native_parser_executes_single_engine_specific_writes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("native.duckdb");
    let connection = duckdb::Connection::open(&path).unwrap();
    connection
        .execute_batch("CREATE TABLE sample (id INTEGER, name VARCHAR)")
        .unwrap();
    drop(connection);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = registry.get(Dbms::DuckDb).file_source(path).unwrap();
    let mut backend = registry
        .get(Dbms::DuckDb)
        .query_backend(&source, None)
        .unwrap();
    backend.connect().unwrap();

    let result = backend.execute("INSERT INTO sample BY NAME SELECT 1 AS id, 'semi;colon' AS name");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, None);
    let result = backend.execute("SELECT id, name FROM sample");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows, vec![vec!["1", "semi;colon"]]);
    assert_eq!(result.transaction_open, None);

    assert!(
        backend
            .execute("INSERT INTO sample BY NAME SELECT 2 AS id, 'bad' AS name; DELETE FROM sample")
            .failed
    );
    let result =
        backend.execute("INSERT INTO sample BY NAME SELECT 2 AS id, $tag$a;b$tag$ AS name");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, None);
    assert!(!backend.execute("DELETE FROM sample WHERE id = 2").failed);
    assert!(
        backend
            .execute(
                "INSERT INTO sample BY NAME SELECT 2 AS id, 'bad' AS name\0; DELETE FROM sample"
            )
            .failed
    );
    let result = backend.execute("SELECT COUNT(*) FROM sample");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows[0][0], "1");

    let result = backend.execute("BEGIN");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(true));
    let result = backend.execute("INSERT INTO sample BY NAME SELECT 2 AS id, 'rollback' AS name");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, None);
    let result = backend.execute("ROLLBACK");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(false));
    let result = backend.execute("SELECT COUNT(*) FROM sample");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows[0][0], "1");
    backend.close();
}
