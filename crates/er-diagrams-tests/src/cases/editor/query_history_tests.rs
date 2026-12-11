use super::*;

fn source(database: &str) -> DatabaseSource {
    DatabaseSource::SqlServer {
        host: "Server".into(),
        port: "1433".into(),
        database: database.into(),
        profile_name: "profile".into(),
        windows_auth: true,
        ca_file: String::new(),
        trust_server_certificate: false,
    }
}

#[test]
fn records_distinct_queries_per_database_and_keeps_first_and_latest_dates() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let source = source("Main");
    record(&settings, &source, "SELECT 1").unwrap();
    let db = open(&settings).unwrap();
    db.execute("UPDATE query_history SET first_run='2000-01-01 00:00:00.000', last_run='2000-01-01 00:00:00.000'", []).unwrap();
    drop(db);
    for _ in 0..4 {
        record(&settings, &source, "SELECT 1").unwrap();
    }
    record(&settings, &source, "select 1").unwrap();
    record(&settings, &self::source("Other"), "SELECT 1").unwrap();
    let (entries, more) = search(&settings, &source, "SELECT", 0).unwrap();
    assert!(!more);
    assert_eq!(entries.len(), 2);
    let first = entries
        .iter()
        .find(|entry| entry.sql == "SELECT 1")
        .unwrap();
    assert_eq!(first.run_count, 5);
    assert_eq!(first.first_run, "2000-01-01 00:00:00.000");
    assert!(first.last_run > first.first_run);
    assert_eq!(
        search(&settings, &self::source("Other"), "", 0)
            .unwrap()
            .0
            .len(),
        1
    );
    assert!(
        search(&settings, &source, "nonexistent", 0)
            .unwrap()
            .0
            .is_empty()
    );
}

#[test]
fn search_pages_without_losing_older_queries() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let source = source("Main");
    for i in 0..(PAGE_SIZE + 1) {
        record(&settings, &source, &format!("SELECT {i}")).unwrap();
    }
    let (first, more) = search(&settings, &source, "", 0).unwrap();
    let (second, last_more) = search(&settings, &source, "", 1).unwrap();
    assert_eq!(first.len(), PAGE_SIZE);
    assert!(more);
    assert_eq!(second.len(), 1);
    assert!(!last_more);
    assert!(!first.iter().any(|entry| entry.id == second[0].id));
}

#[test]
fn postgres_sources_have_query_history() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let source = DatabaseSource::PostgreSql {
        profile_name: "pagila".into(),
        host: "localhost".into(),
        port: "5432".into(),
        database: "pagila".into(),
        ssl_mode: Default::default(),
        ca_file: String::new(),
        trust_server_certificate: false,
    };
    assert_eq!(identity(&source).unwrap(), ("localhost", 5432, "pagila"));
    record(&settings, &source, "SELECT * FROM actor").unwrap();
    assert_eq!(search(&settings, &source, "actor", 0).unwrap().0.len(), 1);
    assert_eq!(identity(&DatabaseSource::Sqlite { path: "a.db".into() }).unwrap(), ("sqlite", 0, "a.db"));
}
