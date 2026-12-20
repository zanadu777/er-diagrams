#[cfg(all(windows, target_arch = "x86_64"))]
use super::table;
use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::object_script::ObjectScript;
use er_diagrams::test_support::diagram::models::Dbms;

#[test]
#[cfg(all(windows, target_arch = "x86_64"))]
fn firebird4_embedded_file_import_and_query() {
    use rsfbclient::Execute;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("firebird4.fdb");
    std::fs::write(
        &path,
        include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird4.fdb"),
    )
    .unwrap();
    let mut setup = er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
    setup
        .execute(
            "CREATE FUNCTION F_FIREBIRD4 (X INTEGER) RETURNS INTEGER DETERMINISTIC AS BEGIN RETURN X + 1; END",
            (),
        )
        .unwrap();
    drop(setup);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = registry
        .get(Dbms::Firebird)
        .file_source(path.clone())
        .unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    assert_eq!(preview.tables.len(), 4);
    assert_eq!(preview.links.len(), 3);
    assert!(preview.views.iter().any(|view| view.name == "PARENT_VIEW"));
    let function = preview
        .functions
        .iter()
        .find(|function| function.name == "F_FIREBIRD4")
        .unwrap();
    assert!(
        function.unsupported.is_empty(),
        "{:?}",
        function.unsupported
    );
    assert!(
        function
            .sql
            .as_deref()
            .unwrap()
            .contains("CREATE FUNCTION \"F_FIREBIRD4\" (\"X\" INTEGER) RETURNS INTEGER")
    );
    let mut backend = registry
        .get(Dbms::Firebird)
        .query_backend(&source, None)
        .unwrap();
    assert_eq!(
        er_diagrams::test_support::dbms::query::count_table_rows(
            backend.as_mut(),
            registry.get(Dbms::Firebird),
            None,
            "PARENTS"
        )
        .unwrap(),
        1
    );
    let header = std::fs::read(path).unwrap();
    assert_eq!(&header[18..20], &0x800du16.to_le_bytes());
    assert_eq!(&header[64..66], &0u16.to_le_bytes());
}

#[test]
#[cfg(all(windows, target_arch = "x86_64"))]
fn firebird_multiple_embedded_versions_can_remain_open() {
    let dir = tempfile::tempdir().unwrap();
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let mut backends = Vec::new();
    for (name, fixture) in [
        (
            "v25.fdb",
            &include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb")[..],
        ),
        (
            "v3.fdb",
            &include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird3.fdb")[..],
        ),
        (
            "v4.fdb",
            &include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird4.fdb")[..],
        ),
    ] {
        let path = dir.path().join(name);
        std::fs::write(&path, fixture).unwrap();
        let source = registry.get(Dbms::Firebird).file_source(path).unwrap();
        let mut backend = registry
            .get(Dbms::Firebird)
            .query_backend(&source, None)
            .unwrap();
        backend.connect().unwrap();
        backends.push(backend);
    }
    let source = registry
        .get(Dbms::Firebird)
        .file_source(dir.path().join("v25.fdb"))
        .unwrap();
    let mut second_legacy = registry
        .get(Dbms::Firebird)
        .query_backend(&source, None)
        .unwrap();
    second_legacy.connect().unwrap();
    backends.push(second_legacy);
    for backend in &mut backends {
        let result = backend.execute("SELECT LABEL FROM PARENTS");
        assert!(!result.failed, "{}", result.message);
        assert_eq!(result.sets[0].rows[0], ["sample"]);
    }
    for backend in &mut backends {
        backend.close();
    }
}

#[test]
#[cfg(all(windows, target_arch = "x86_64"))]
fn firebird25_embedded_file_import_and_query() {
    use rsfbclient::Execute;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("firebird25.fdb");
    std::fs::write(
        &path,
        include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb"),
    )
    .unwrap();
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = registry
        .get(Dbms::Firebird)
        .file_source(path.clone())
        .unwrap();
    let mut setup = er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
    setup.execute("CREATE SEQUENCE SEQ_LEGACY", ()).unwrap();
    setup
            .execute(
                "CREATE PROCEDURE P_LEGACY (X INTEGER) RETURNS (Y INTEGER) AS BEGIN Y = X; SUSPEND; END",
                (),
            )
            .unwrap();
    setup
            .execute(
                "DECLARE EXTERNAL FUNCTION TEST_LEGACY (INTEGER) RETURNS INTEGER BY VALUE ENTRY_POINT 'legacy' MODULE_NAME 'missing_udf'",
                (),
            )
            .unwrap();
    setup
            .execute(
                "DECLARE EXTERNAL FUNCTION TEST_LEGACY_TEXT (VARCHAR(20) CHARACTER SET UTF8) RETURNS INTEGER BY VALUE ENTRY_POINT 'legacy_text' MODULE_NAME 'missing_udf'",
                (),
            )
            .unwrap();
    setup.execute(
        "CREATE TRIGGER TR_LEGACY FOR PARENTS INACTIVE AFTER UPDATE OR DELETE POSITION 4 AS BEGIN EXIT; END",
        (),
    )
    .unwrap();
    drop(setup);
    let preview = registry.read_source(&source, None).unwrap();
    assert_eq!(preview.tables.len(), 4);
    assert_eq!(preview.links.len(), 3);
    assert!(preview.views.iter().any(|view| view.name == "PARENT_VIEW"));
    let legacy_function = preview
        .functions
        .iter()
        .find(|function| function.name == "TEST_LEGACY")
        .unwrap();
    assert!(legacy_function.unsupported.is_empty());
    assert!(
        legacy_function.sql.as_deref().unwrap().contains(
            "RETURNS INTEGER BY VALUE\n    ENTRY_POINT 'legacy' MODULE_NAME 'missing_udf'"
        )
    );
    let legacy_text_function = preview
        .functions
        .iter()
        .find(|function| function.name == "TEST_LEGACY_TEXT")
        .unwrap();
    assert!(legacy_text_function.unsupported.is_empty());
    assert!(
        legacy_text_function
            .sql
            .as_deref()
            .unwrap()
            .contains("(VARCHAR(20) CHARACTER SET \"UTF8\")"),
        "{:?}",
        legacy_text_function.sql
    );
    let sequence = preview
        .sequences
        .iter()
        .find(|sequence| sequence.name == "SEQ_LEGACY")
        .unwrap();
    assert!(!sequence.unsupported.is_empty());
    assert!(
        registry
            .get(Dbms::Firebird)
            .script_object(
                &er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap(),
                &ObjectScript::Sequence("SEQ_LEGACY".into()),
                IdentifierQuoting::WhenNeeded,
            )
            .is_err()
    );
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let parents = table(&schema, "PARENTS");
    let trigger = parents
        .native
        .as_ref()
        .unwrap()
        .triggers
        .iter()
        .find(|trigger| trigger.name == "TR_LEGACY")
        .unwrap();
    assert!(trigger.disabled);
    let trigger_script = registry
        .get(Dbms::Firebird)
        .script_object(
            &schema,
            &ObjectScript::Trigger(parents.id, "TR_LEGACY".into()),
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap();
    assert!(
        trigger_script.contains("INACTIVE AFTER UPDATE OR DELETE POSITION 4"),
        "{trigger_script}"
    );
    assert_eq!(preview.procedures.len(), 1);
    let procedure_script = registry
        .get(Dbms::Firebird)
        .script_object(
            &schema,
            &ObjectScript::Procedure("P_LEGACY".into()),
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap();
    assert!(
        procedure_script
            .contains("CREATE PROCEDURE \"P_LEGACY\" (\"X\" INTEGER) RETURNS (\"Y\" INTEGER)"),
        "{procedure_script}"
    );
    let mut backend = registry
        .get(Dbms::Firebird)
        .query_backend(&source, None)
        .unwrap();
    assert_eq!(
        er_diagrams::test_support::dbms::query::count_table_rows(
            backend.as_mut(),
            registry.get(Dbms::Firebird),
            None,
            "PARENTS"
        )
        .unwrap(),
        1
    );
    backend.connect().unwrap();
    let result = backend.execute("UPDATE PARENTS SET LABEL='updated' WHERE ID=1");
    assert!(!result.failed, "{}", result.message);
    backend.close();
    backend.connect().unwrap();
    let result = backend.execute("SELECT LABEL FROM PARENTS");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows[0], ["updated"]);
    backend.close();
    let header = std::fs::read(path).unwrap();
    assert_eq!(&header[18..20], &0x800bu16.to_le_bytes());
    assert_eq!(&header[64..66], &2u16.to_le_bytes());
}

#[test]
#[cfg(all(windows, target_arch = "x86_64"))]
fn firebird_embedded_file_import_and_query() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("copy.fdb");
    std::fs::write(
        &path,
        include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird3.fdb"),
    )
    .unwrap();
    let unicode_path = dir.path().join("café-測試.fdb");
    std::fs::rename(&path, &unicode_path).unwrap();
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let unicode_source = registry
        .get(Dbms::Firebird)
        .file_source(unicode_path.clone())
        .unwrap();
    assert!(
        registry
            .read_source(&unicode_source, None)
            .err()
            .unwrap()
            .contains("Unicode path")
    );
    std::fs::rename(unicode_path, &path).unwrap();
    let entries =
        er_diagrams::test_support::editor::explorer_folders::read_directory(dir.path(), &registry)
            .unwrap();
    assert!(
        entries
            .iter()
            .any(|entry| entry.dbms == Some(Dbms::Firebird)),
        "entries: {entries:?}; expected {}",
        path.display()
    );
    let source = registry
        .get(Dbms::Firebird)
        .file_source(path.clone())
        .unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    assert_eq!(preview.tables.len(), 4);
    assert_eq!(preview.links.len(), 3);
    assert!(preview.views.iter().any(|view| view.name == "PARENT_VIEW"));
    let serialized = serde_json::to_string(&source).unwrap();
    let restored = serde_json::from_str(&serialized).unwrap();
    let mut backend = registry
        .get(Dbms::Firebird)
        .query_backend(&restored, None)
        .unwrap();
    assert_eq!(
        er_diagrams::test_support::dbms::query::count_table_rows(
            backend.as_mut(),
            registry.get(Dbms::Firebird),
            None,
            "PARENTS"
        )
        .unwrap(),
        1
    );
    backend.connect().unwrap();
    let result = backend.execute("SELECT LABEL FROM PARENTS");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows[0], ["sample"]);
    let update = backend.execute("UPDATE PARENTS SET LABEL = 'updated' WHERE ID = 1");
    assert!(!update.failed, "{}", update.message);
    backend.close();
    backend.connect().unwrap();
    let result = backend.execute("SELECT LABEL FROM PARENTS");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows[0], ["updated"]);
    backend.close();
    let mut editor =
        er_diagrams::test_support::editor::Editor::new(Ok(dir.path().join("settings.json")));
    assert!(editor.source_connection(&source).unwrap().is_none());
    editor.preview_database_file(Dbms::Firebird, &path).unwrap();
    let preview = editor.database_preview.as_ref().unwrap();
    let plan = preview.plan().unwrap();
    let layout = preview.layout;
    editor.add_imported_plan(plan, layout).unwrap();
    let saved_source = editor.diagram.models[0].physical_models[0].actuals[0]
        .source
        .clone();
    assert_eq!(
        saved_source,
        er_diagrams::test_support::diagram::models::DatabaseSource::FirebirdFile {
            path: std::fs::canonicalize(&path).unwrap(),
        }
    );
    let diagram_path = dir.path().join("diagram.json");
    editor.save_diagram(&diagram_path).unwrap();
    let loaded = er_diagrams::test_support::storage::load_diagram(&diagram_path).unwrap();
    assert_eq!(
        loaded.models[0].physical_models[0].actuals[0].source,
        saved_source
    );
}
