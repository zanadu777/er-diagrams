use rsfbclient::Execute;

#[test]
fn firebird_rejects_array_psql_signatures() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("array-routines.fdb");
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let mut db = rsfbclient::builder_native()
        .with_dyn_load(library.to_str().unwrap())
        .with_embedded()
        .user("SYSDBA")
        .db_name(path.to_str().unwrap())
        .create_database()
        .unwrap();
    db.execute("CREATE DOMAIN ARR AS INTEGER[-2:3]", ())
        .unwrap();
    db.execute("CREATE TABLE ARR_T (A INTEGER[-2:3])", ())
        .unwrap();
    for sql in [
        "CREATE PROCEDURE P_DIRECT (A INTEGER[-2:3]) AS BEGIN EXIT; END",
        "CREATE PROCEDURE P_DOMAIN (A ARR) AS BEGIN EXIT; END",
        "CREATE PROCEDURE P_TYPE (A TYPE OF ARR) AS BEGIN EXIT; END",
        "CREATE PROCEDURE P_COLUMN (A TYPE OF COLUMN ARR_T.A) AS BEGIN EXIT; END",
        "CREATE FUNCTION F_DIRECT (A INTEGER[-2:3]) RETURNS INTEGER AS BEGIN RETURN 1; END",
        "CREATE FUNCTION F_DOMAIN (A ARR) RETURNS INTEGER AS BEGIN RETURN 1; END",
        "CREATE FUNCTION F_TYPE (A TYPE OF ARR) RETURNS INTEGER AS BEGIN RETURN 1; END",
        "CREATE FUNCTION F_COLUMN (A TYPE OF COLUMN ARR_T.A) RETURNS INTEGER AS BEGIN RETURN 1; END",
        "CREATE FUNCTION F_RETURN RETURNS ARR AS BEGIN RETURN NULL; END",
    ] {
        let error = db.execute(sql, ()).expect_err(sql).to_string();
        assert!(
            error.contains("Token unknown") || error.contains("array type in PSQL"),
            "{sql}: {error}"
        );
    }
}
