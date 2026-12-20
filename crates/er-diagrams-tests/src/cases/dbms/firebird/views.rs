use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::Dbms;

#[test]
#[cfg(all(windows, target_arch = "x86_64"))]
fn firebird_view_column_names_and_check_option_round_trip() {
    use rsfbclient::{Execute, Queryable};
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let path = dir.path().join("view-source.fdb");
    let mut connection = rsfbclient::builder_native()
        .with_dyn_load(library.to_str().unwrap())
        .with_embedded()
        .user("SYSDBA")
        .db_name(path.to_str().unwrap())
        .create_database()
        .unwrap();
    connection
        .execute("CREATE TABLE BASE_TABLE (ID INTEGER PRIMARY KEY)", ())
        .unwrap();
    connection
        .execute(
            "CREATE VIEW VIEW_ALIAS (\"Mixed Name\", DOUBLED, \"Quote\"\"Name\") AS SELECT ID, ID * 2, ID + 1 FROM BASE_TABLE",
            (),
        )
        .unwrap();
    connection
        .execute(
            "CREATE VIEW VIEW_CHECK (VIEW_ID) AS SELECT ID FROM BASE_TABLE WHERE ID > 0 WITH CHECK OPTION",
            (),
        )
        .unwrap();
    assert!(
        connection
            .execute("INSERT INTO VIEW_CHECK (VIEW_ID) VALUES (-1)", ())
            .is_err()
    );
    drop(connection);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let source = system.file_source(path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    preview.require_complete().unwrap();
    let imported = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let script = generate(
        &imported,
        system,
        &ObjectScript::Views,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        script.contains(
            "CREATE VIEW \"VIEW_ALIAS\" (\"Mixed Name\", \"DOUBLED\", \"Quote\"\"Name\") AS"
        ),
        "{script}"
    );
    let replay_path = dir.path().join("view-replay.fdb");
    let mut replay = rsfbclient::builder_native()
        .with_dyn_load(library.to_str().unwrap())
        .with_embedded()
        .user("SYSDBA")
        .db_name(replay_path.to_str().unwrap())
        .create_database()
        .unwrap();
    replay
        .execute("CREATE TABLE BASE_TABLE (ID INTEGER PRIMARY KEY)", ())
        .unwrap();
    for view in &preview.views {
        let definition = view.definition.as_deref().unwrap();
        replay
            .execute(system.script_view(definition).as_str(), ())
            .unwrap_or_else(|error| panic!("View DDL failed:\n{definition}\n{error}"));
    }
    let columns: Vec<(String, String)> = replay
        .query(
            "SELECT TRIM(RDB$RELATION_NAME), TRIM(RDB$FIELD_NAME) FROM RDB$RELATION_FIELDS WHERE RDB$RELATION_NAME IN ('VIEW_ALIAS', 'VIEW_CHECK') ORDER BY RDB$RELATION_NAME, RDB$FIELD_POSITION",
            (),
        )
        .unwrap();
    assert_eq!(
        columns,
        vec![
            ("VIEW_ALIAS".into(), "Mixed Name".into()),
            ("VIEW_ALIAS".into(), "DOUBLED".into()),
            ("VIEW_ALIAS".into(), "Quote\"Name".into()),
            ("VIEW_CHECK".into(), "VIEW_ID".into())
        ]
    );
    assert!(
        replay
            .execute("INSERT INTO VIEW_CHECK (VIEW_ID) VALUES (-1)", ())
            .is_err(),
        "WITH CHECK OPTION was lost"
    );
    replay
        .execute("INSERT INTO VIEW_CHECK (VIEW_ID) VALUES (1)", ())
        .unwrap();
}

#[test]
#[cfg(all(windows, target_arch = "x86_64"))]
fn firebird_view_triggers_are_imported_and_scripted() {
    use rsfbclient::Execute;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("firebird-view-trigger.fdb");
    let exe = std::env::current_exe().unwrap();
    let library = exe
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let mut connection = rsfbclient::builder_native()
        .with_dyn_load(library.to_str().unwrap())
        .with_embedded()
        .user("SYSDBA")
        .db_name(path.to_str().unwrap())
        .create_database()
        .unwrap();
    connection
        .execute("CREATE TABLE BASE_TABLE (ID INTEGER PRIMARY KEY)", ())
        .unwrap();
    connection
        .execute("CREATE VIEW VIEW_TABLE AS SELECT ID FROM BASE_TABLE", ())
        .unwrap();
    connection
        .execute(
            "CREATE TRIGGER VIEW_TRIGGER FOR VIEW_TABLE BEFORE INSERT SQL SECURITY INVOKER AS BEGIN EXIT; END",
            (),
        )
        .unwrap();
    drop(connection);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = registry.get(Dbms::Firebird).file_source(path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    assert!(preview.warnings.is_empty(), "{:?}", preview.warnings);
    preview.require_complete().unwrap();
    let view = preview
        .views
        .iter()
        .find(|view| view.name == "VIEW_TABLE")
        .unwrap();
    assert!(
        view.definition
            .as_deref()
            .is_some_and(|sql| sql.starts_with("CREATE VIEW \"VIEW_TABLE\" (\"ID\") AS")),
        "{:?}",
        view.definition
    );
    assert_eq!(view.triggers.len(), 1);
    let trigger = &view.triggers[0];
    assert_eq!(trigger.name, "VIEW_TRIGGER");
    let trigger_sql = trigger.sql.as_deref().unwrap();
    assert!(
        trigger_sql
            .contains("FOR \"VIEW_TABLE\" ACTIVE BEFORE INSERT POSITION 0 SQL SECURITY INVOKER"),
        "{trigger_sql}"
    );
    let imported = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let script = generate(
        &imported,
        registry.get(Dbms::Firebird),
        &ObjectScript::Views,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        script.contains("CREATE VIEW \"VIEW_TABLE\" (\"ID\") AS"),
        "{script}"
    );
    assert!(
        script.contains("CREATE TRIGGER \"VIEW_TRIGGER\" FOR \"VIEW_TABLE\" ACTIVE BEFORE INSERT POSITION 0 SQL SECURITY INVOKER"),
        "{script}"
    );
    let mut unsupported_view_trigger = imported.clone();
    unsupported_view_trigger.views[0].triggers[0]
        .unsupported
        .push("unsupported trigger event".into());
    let script_error = generate(
        &unsupported_view_trigger,
        registry.get(Dbms::Firebird),
        &ObjectScript::Views,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap_err();
    assert!(
        script_error.contains("unsupported trigger event"),
        "{script_error}"
    );

    let replay_path = dir.path().join("firebird-view-trigger-scripted.fdb");
    let mut replay = rsfbclient::builder_native()
        .with_dyn_load(library.to_str().unwrap())
        .with_embedded()
        .user("SYSDBA")
        .db_name(replay_path.to_str().unwrap())
        .create_database()
        .unwrap();
    replay
        .execute("CREATE TABLE BASE_TABLE (ID INTEGER PRIMARY KEY)", ())
        .unwrap();
    replay
        .execute(
            registry
                .get(Dbms::Firebird)
                .script_view(view.definition.as_deref().unwrap())
                .as_str(),
            (),
        )
        .unwrap();
    replay.execute(trigger_sql, ()).unwrap();
    drop(replay);
    let replay_source = registry
        .get(Dbms::Firebird)
        .file_source(replay_path)
        .unwrap();
    let replay_preview = registry.read_source(&replay_source, None).unwrap();
    assert!(
        replay_preview
            .views
            .iter()
            .find(|view| view.name == "VIEW_TABLE")
            .is_some_and(|view| view
                .triggers
                .iter()
                .any(|trigger| trigger.name == "VIEW_TRIGGER")),
        "{:?}",
        replay_preview
            .views
            .iter()
            .map(|view| (&view.name, view.triggers.len()))
            .collect::<Vec<_>>()
    );
    assert!(
        replay_preview
            .views
            .iter()
            .find(|view| view.name == "VIEW_TABLE")
            .and_then(|view| view.triggers.first())
            .and_then(|trigger| trigger.sql.as_deref())
            .is_some_and(|sql| sql.contains("SQL SECURITY INVOKER"))
    );
}
