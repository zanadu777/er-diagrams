use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::Dbms;

#[test]
fn imports_and_scripts_sequences() {
    let dir = tempfile::tempdir().unwrap();
    let source_path = dir.path().join("sequence-source.duckdb");
    let connection = duckdb::Connection::open(&source_path).unwrap();
    connection
        .execute_batch(
            "CREATE SEQUENCE test_seq START 3 INCREMENT 2 MINVALUE 1 MAXVALUE 99 CYCLE;
             CREATE VIEW test_view AS SELECT 17 AS value",
        )
        .unwrap();
    drop(connection);

    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let source = system.file_source(source_path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    preview.require_complete().unwrap();
    assert!(preview.tables.is_empty());
    assert_eq!(preview.sequences.len(), 1);
    assert_eq!(preview.views.len(), 1);
    let sequence = &preview.sequences[0];
    assert_eq!(sequence.qualified_name(), "main.test_seq");
    assert_eq!(sequence.start, "3");
    assert_eq!(sequence.increment, "2");
    assert_eq!(sequence.minimum, "1");
    assert_eq!(sequence.maximum, "99");
    assert!(sequence.cycle);
    assert_eq!(sequence.current_value, None);

    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let single = generate(
        &schema,
        system,
        &ObjectScript::Sequence("main.test_seq".into()),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    let all = generate(
        &schema,
        system,
        &ObjectScript::Sequences,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(single.contains("START WITH 3 INCREMENT BY 2 MINVALUE 1 MAXVALUE 99 CYCLE"));
    assert_eq!(all.matches("CREATE SEQUENCE").count(), 1);
    let full_script =
        er_diagrams::test_support::ddl::generate(&schema, system, IdentifierQuoting::WhenNeeded)
            .unwrap();
    assert_eq!(full_script.matches("CREATE SEQUENCE").count(), 1);
    assert_eq!(full_script.matches("CREATE VIEW").count(), 1);

    let replay_path = dir.path().join("sequence-replay.duckdb");
    let replay = duckdb::Connection::open(&replay_path).unwrap();
    replay
        .execute_batch(
            &full_script
                .lines()
                .filter(|line| !line.starts_with("--"))
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap_or_else(|error| panic!("{full_script}: {error}"));
    drop(replay);
    let replay_source = system.file_source(replay_path).unwrap();
    let replayed = registry.read_source(&replay_source, None).unwrap();
    assert!(replayed.sequences == preview.sequences);
    assert_eq!(replayed.views.len(), 1);
}

#[test]
fn advanced_sequence_state_replays_from_the_next_value() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("advanced.duckdb");
    let connection = duckdb::Connection::open(&path).unwrap();
    connection
        .execute_batch("CREATE SEQUENCE test_seq START 4; SELECT nextval('test_seq')")
        .unwrap();
    drop(connection);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let source = system.file_source(path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    assert_eq!(preview.sequences[0].current_value.as_deref(), Some("4"));
    preview.require_complete().unwrap();
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let verified_path = dir.path().join("advanced-verified.duckdb");
    er_diagrams::test_support::dbms::duckdb::round_trip::create_and_verify(
        &verified_path,
        &schema,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    let script = generate(
        &schema,
        system,
        &ObjectScript::Sequences,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(script.contains("START WITH 5"));
    let replay_path = dir.path().join("advanced-replay.duckdb");
    let replay = duckdb::Connection::open(&replay_path).unwrap();
    replay
        .execute_batch(
            &script
                .lines()
                .filter(|line| !line.starts_with("--"))
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap_or_else(|error| panic!("{script}: {error}"));
    let next_value: i64 = replay
        .query_row("SELECT nextval('test_seq')", [], |row| row.get(0))
        .unwrap();
    assert_eq!(next_value, 5);
}

#[test]
fn verification_compares_actual_sequence_next_values() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::{
        create_and_verify, verify_schema_for_test,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sequence-states.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE SEQUENCE up_seq START 3 INCREMENT 2 MINVALUE 1 MAXVALUE 5 CYCLE;
         CREATE SEQUENCE down_seq START 3 INCREMENT -2 MINVALUE 1 MAXVALUE 5 CYCLE;
         SELECT nextval('up_seq'); SELECT nextval('up_seq');
         SELECT nextval('down_seq'); SELECT nextval('down_seq');",
    )
    .unwrap();
    drop(db);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let target = dir.path().join("sequence-states-target.duckdb");
    create_and_verify(&target, &schema, IdentifierQuoting::WhenNeeded).unwrap();
    let source = system.file_source(target.clone()).unwrap();
    let replay = registry.read_source(&source, None).unwrap();
    verify_schema_for_test(&schema, &replay).unwrap();
    drop(replay);
    let db = duckdb::Connection::open(&target).unwrap();
    let up: i64 = db
        .query_row("SELECT nextval('up_seq')", [], |row| row.get(0))
        .unwrap();
    let down: i64 = db
        .query_row("SELECT nextval('down_seq')", [], |row| row.get(0))
        .unwrap();
    assert_eq!((up, down), (1, 5));
    drop(db);
    let replay = registry.read_source(&source, None).unwrap();
    assert!(
        verify_schema_for_test(&schema, &replay)
            .unwrap_err()
            .contains("next values")
    );
    verify_schema_for_test(&schema, &preview).unwrap();
}

#[test]
fn dotted_sequence_identifiers_recreate_separately() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dotted-sequences.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE SCHEMA \"odd.schema\";
         CREATE SEQUENCE \"odd.schema\".\"seq.\"\"one\" START 4;
         CREATE SEQUENCE \"odd.schema\".seq START 9;
         CREATE SCHEMA odd;
         CREATE SEQUENCE odd.\"schema.seq\" START 7;",
    )
    .unwrap();
    drop(db);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    assert!(
        generate(
            &schema,
            system,
            &ObjectScript::Sequence("odd.schema.seq".into()),
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap_err()
        .contains("ambiguous")
    );
    let target = dir.path().join("dotted-sequences-target.duckdb");
    er_diagrams::test_support::dbms::duckdb::round_trip::create_and_verify(
        &target,
        &schema,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    let db = duckdb::Connection::open(target).unwrap();
    let first: i64 = db
        .query_row(
            "SELECT nextval('\"odd.schema\".\"seq.\"\"one\"')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let second: i64 = db
        .query_row("SELECT nextval('odd.\"schema.seq\"')", [], |row| row.get(0))
        .unwrap();
    assert_eq!((first, second), (4, 7));
}

#[test]
fn invalid_sequence_state_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sequence-invalid.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch("CREATE SEQUENCE s START 2 MINVALUE 1 MAXVALUE 3")
        .unwrap();
    drop(db);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let mut invalid = schema.clone();
    for current in ["0", "4", "not a number"] {
        invalid.sequences[0].current_value = Some(current.into());
        assert!(
            generate(
                &invalid,
                system,
                &ObjectScript::Sequences,
                IdentifierQuoting::Always
            )
            .unwrap_err()
            .contains("invalid current value")
        );
    }
    invalid.sequences[0].current_value = Some("3".into());
    assert!(
        generate(
            &invalid,
            system,
            &ObjectScript::Sequences,
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("exhausted")
    );
    invalid.sequences[0].current_value = None;
    invalid.sequences[0].cache = Some("2".into());
    assert!(
        generate(
            &invalid,
            system,
            &ObjectScript::Sequences,
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("unsupported sequence metadata")
    );
}

#[test]
fn empty_database_file_imports_successfully() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("empty.duckdb");
    drop(duckdb::Connection::open(&path).unwrap());
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = registry.get(Dbms::DuckDb).file_source(path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    preview.require_complete().unwrap();
    assert!(preview.tables.is_empty());
    assert!(preview.sequences.is_empty());
    assert!(preview.warnings.is_empty());
}
