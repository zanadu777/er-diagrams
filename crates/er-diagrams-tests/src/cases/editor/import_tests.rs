use super::*;
use crate::diagram::models::Dbms;

#[test]
fn postgres_case_distinct_names_survive_preview_import_refresh_and_save() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.db");
    let connection = rusqlite::Connection::open(&source).unwrap();
    connection.execute_batch(
        "CREATE TABLE parent (id INTEGER PRIMARY KEY, extra INTEGER);
         CREATE TABLE child (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES parent(id));"
    ).unwrap();
    drop(connection);
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.preview_database_file(Dbms::Sqlite, &source).unwrap();
    editor.explorer.pending_source = Some(crate::diagram::models::DatabaseSource::PostgreSql {
        profile_name: "test".into(), host: "localhost".into(), port: "5432".into(),
        database: "db".into(), ssl_mode: Default::default(), ca_file: String::new(),
        trust_server_certificate: false,
    });
    let preview = editor.database_preview.as_mut().unwrap();
    preview.case_sensitive_names = true;
    for (index, table) in preview.tables.iter_mut().enumerate() {
        table.schema_name = Some("public".into());
        table.name = if index == 0 { "item" } else { "Item" }.into();
    }
    let columns = &mut preview.tables[0].columns;
    columns[0].name = "id".into();
    columns[1].name = "ID".into();
    preview.table_definitions.clear();
    for types in &mut preview.native_types {
        types.fill("integer".into());
    }
    assert!(preview.plan().is_ok());
    preview.case_sensitive_names = false;
    assert!(preview.plan().is_err());
    preview.case_sensitive_names = true;
    let original = preview.tables[1].name.clone();
    preview.tables[1].name = preview.tables[0].name.clone();
    assert!(preview.plan().err().unwrap().contains("duplicated"));
    preview.tables[1].name = original;
    let original_column = preview.tables[0].columns[1].name.clone();
    preview.tables[0].columns[1].name = preview.tables[0].columns[0].name.clone();
    assert!(preview.plan().err().unwrap().contains("duplicated"));
    preview.tables[0].columns[1].name = original_column;
    let plan = preview.plan().unwrap();
    let layout = preview.layout;
    let fresh = crate::editor::explorer::physical_schema(preview).unwrap();
    editor.diagram.add_table();
    editor.diagram.tables[0].schema_name = Some("public".into());
    editor.diagram.tables[0].name = "ITEM".into();
    editor.add_imported_plan(plan, layout).unwrap();
    let model = &editor.diagram.models[0];
    assert_eq!(model.logical.tables.len(), 2);
    assert_eq!(model.physical_models[0].schema.tables.len(), 2);
    assert_eq!(model.physical_models[0].schema.relationships.len(), 1);
    assert_eq!(model.physical_models[0].schema.tables[0].columns[1].name, "ID");
    let sql = crate::ddl::script_tables(&model.physical_models[0].schema,
        crate::system(Dbms::PostgreSql), Default::default()).unwrap();
    assert!(sql.contains("CREATE TABLE public.item ("), "{sql}");
    assert!(sql.contains("CREATE TABLE public.\"Item\" ("), "{sql}");
    assert!(sql.contains("\"ID\" integer"), "{sql}");
    let refreshed = crate::editor::explorer::model_refresh::retain_model_identity(
        fresh, &model.physical_models[0].schema).unwrap();
    assert_eq!(refreshed.tables[0].id, model.physical_models[0].schema.tables[0].id);
    assert_eq!(refreshed.tables[1].id, model.physical_models[0].schema.tables[1].id);
    let file = dir.path().join("case-sensitive.json");
    editor.save_diagram(&file).unwrap();
    let restored = crate::storage::load_diagram(&file).unwrap();
    assert!(restored.models == editor.diagram.models);
}

#[test]
fn structured_preview_names_survive_planning_import_and_save() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("schema.db");
    let connection = rusqlite::Connection::open(&source).unwrap();
    connection.execute_batch(
        "CREATE TABLE a_parent (id INTEGER PRIMARY KEY);
         CREATE TABLE b_child (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES a_parent(id));
         CREATE TABLE c_other (id INTEGER PRIMARY KEY);",
    ).unwrap();
    drop(connection);
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.preview_database_file(Dbms::Sqlite, &source).unwrap();
    let preview = editor.database_preview.as_mut().unwrap();
    for (table, (schema, name)) in preview.tables.iter_mut().zip([
        ("odd.schema", "item"), ("odd", "schema.item"), ("other", "item"),
    ]) {
        table.schema_name = Some(schema.into());
        table.name = name.into();
    }
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor| crate::editor::test_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
            ..Default::default()
        },
        |root| editor.show_database_preview(root.ctx()),
    );
    frame(&mut editor);
    let output = frame(&mut editor);
    assert!(text_position(&output, "Schema:").is_some());

    let preview = editor.database_preview.as_mut().unwrap();
    let original = preview.tables[2].schema_name.clone();
    preview.tables[2].schema_name = Some("ODD.SCHEMA".into());
    assert!(preview.plan().is_err());
    preview.tables[2].schema_name = Some(String::new());
    assert!(preview.plan().is_err());
    preview.tables[2].schema_name = None;
    preview.tables[2].name = "odd.schema.item".into();
    assert!(preview.plan().is_ok());
    preview.tables[2].schema_name = Some(" odd.schema".into());
    preview.tables[2].name = "item".into();
    assert!(preview.plan().is_ok());
    preview.tables[2].schema_name = Some("odd.schema".into());
    preview.tables[2].name = "item ".into();
    assert!(preview.plan().is_ok());
    preview.tables[2].name = "item".into();
    preview.tables[2].schema_name = original;
    preview.selected[2] = false;
    let plan = preview.plan().unwrap();
    let layout = preview.layout;
    assert_eq!(plan.links.len(), 1);
    editor.add_imported_plan(plan, layout).unwrap();
    let model = &editor.diagram.models[0];
    for tables in [
        &editor.diagram.tables,
        &model.logical.tables,
        &model.physical_models[0].schema.tables,
    ] {
        assert_eq!(tables.len(), 2);
        assert_eq!(tables[0].schema_name.as_deref(), Some("odd.schema"));
        assert_eq!(tables[0].name, "item");
        assert_eq!(tables[1].schema_name.as_deref(), Some("odd"));
        assert_eq!(tables[1].name, "schema.item");
    }
    let physical = &model.physical_models[0].schema;
    assert_eq!(physical.relationships[0].from_table, physical.tables[1].id);
    assert_eq!(physical.relationships[0].to_table, physical.tables[0].id);
    assert_eq!(physical.tables[0].native.as_ref().unwrap().original_name, "a_parent");
    assert_eq!(physical.tables[1].native.as_ref().unwrap().original_name, "b_child");
    let path = dir.path().join("diagram.json");
    editor.save_diagram(&path).unwrap();
    let restored = crate::storage::load_diagram(&path).unwrap();
    assert!(restored.models == editor.diagram.models);
}

#[test]
fn importing_distinguishes_unqualified_dotted_names_from_schema_components() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.csv");
    std::fs::write(&path, "id\n1\n").unwrap();
    for existing_structured in [false, true] {
        let mut editor = Editor::new(Err("no settings".into()));
        editor.diagram.add_table();
        let table = &mut editor.diagram.tables[0];
        table.schema_name = existing_structured.then(|| "odd.schema".into());
        table.name = if existing_structured { "item" } else { "odd.schema.item" }.into();
        let mut imported = csv::infer_file(&path).unwrap();
        imported.schema_name = (!existing_structured).then(|| "odd.schema".into());
        imported.name = if existing_structured { "odd.schema.item" } else { "item" }.into();
        editor.add_imported_table(imported.clone()).unwrap();
        assert_eq!(editor.diagram.tables.len(), 2);
        assert_ne!(editor.diagram.tables[0].qualified_name(), editor.diagram.tables[1].qualified_name());
        assert!(editor.add_imported_table(imported).unwrap_err().contains("already exists"));
    }
}

#[test]
fn confirming_database_review_builds_both_explorer_models() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("schema.db");
    let connection = rusqlite::Connection::open(&source).unwrap();
    connection
        .execute_batch("CREATE TABLE example (id INTEGER PRIMARY KEY, title VARCHAR(40));")
        .unwrap();
    drop(connection);
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.preview_database_file(Dbms::Sqlite, &source).unwrap();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
                events,
                ..Default::default()
            },
            |root| editor.show_database_preview(root.ctx()),
        )
    };
    frame(&mut editor, vec![]);
    let output = frame(&mut editor, vec![]);
    let pos = text_position(&output, "Add tables").unwrap();
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(
        &mut editor,
        vec![egui::Event::PointerMoved(pos), button(true)],
    );
    frame(&mut editor, vec![button(false)]);
    assert!(editor.error.is_none(), "{:?}", editor.error);
    assert!(editor.database_preview.is_none());
    assert_eq!(editor.diagram.models.len(), 1);
    assert_eq!(editor.diagram.models[0].name, "schema");
    assert_eq!(
        editor.diagram.models[0].physical_models[0].dbms,
        Some(crate::diagram::models::Dbms::Sqlite)
    );
    assert_eq!(
        editor.diagram.models[0].physical_models[0].schema.tables[0].columns[1].data_type,
        "VARCHAR(40)"
    );
    assert_eq!(editor.diagram.models[0].physical_models[0].actuals.len(), 1);
    assert!(editor.explorer.pending_source.is_none());
}

#[test]
fn database_import_creates_independent_saved_snapshots_and_source_reference() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("schema.db");
    let connection = rusqlite::Connection::open(&source).unwrap();
    connection.execute_batch(
            "CREATE TABLE a_skip (id INTEGER PRIMARY KEY, title TEXT);
             CREATE TABLE b_keep (id INTEGER PRIMARY KEY, value VARCHAR(73));
             CREATE TABLE c_child (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES b_keep(id));"
        ).unwrap();
    drop(connection);
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.preview_database_file(Dbms::Sqlite, &source).unwrap();
    let preview = editor.database_preview.as_mut().unwrap();
    preview.selected[0] = false;
    preview.tables[1].columns[1].data_type = "TEXT".into();
    preview.tables[1].columns[1].length = Some(42);
    let plan = preview.plan().unwrap();
    let layout = preview.layout;
    editor.add_imported_plan(plan, layout).unwrap();
    let models = &editor.diagram.models[0];
    assert_eq!(models.logical.tables.len(), 2);
    assert_eq!(models.logical.tables[0].columns[1].data_type, "TEXT");
    assert_eq!(models.logical.tables[0].columns[1].length, Some(42));
    assert_eq!(
        models.physical_models[0].schema.tables[0].columns[1].data_type,
        "VARCHAR(73)"
    );
    assert_eq!(
        models.physical_models[0].schema.tables[0].columns[1].length,
        None
    );
    assert_eq!(models.logical.relationships.len(), 1);
    assert_eq!(models.physical_models[0].schema.relationships.len(), 1);
    assert_eq!(
        models.physical_models[0].actuals[0].source,
        crate::diagram::models::DatabaseSource::Sqlite {
            path: std::fs::canonicalize(&source).unwrap(),
        }
    );
    editor.diagram.tables[0].name = "canvas_only".into();
    assert_eq!(editor.diagram.models[0].logical.tables[0].name, "b_keep");
    editor.diagram.models[0].logical.tables[0].name = "logical_only".into();
    assert_eq!(
        editor.diagram.models[0].physical_models[0].schema.tables[0].name,
        "b_keep"
    );
    let path = dir.path().join("diagram.json");
    editor.save_diagram(&path).unwrap();
    let restored = crate::storage::load_diagram(&path).unwrap();
    assert!(restored.models == editor.diagram.models);
}

#[test]
fn sql_server_preview_preserves_native_declarations_in_physical_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("schema.db");
    let connection = rusqlite::Connection::open(&source).unwrap();
    connection
        .execute_batch("CREATE TABLE example (name VARCHAR(25) NOT NULL);")
        .unwrap();
    drop(connection);
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.preview_database_file(Dbms::Sqlite, &source).unwrap();
    editor.explorer.pending_source = Some(crate::diagram::models::DatabaseSource::SqlServer {
        profile_name: "test".into(),
        host: "localhost".into(),
        port: "1433".into(),
        database: "example".into(),
        windows_auth: false,
        ca_file: String::new(),
        trust_server_certificate: false,
    });
    let preview = editor.database_preview.as_mut().unwrap();
    preview.database_properties = Some([("collation".into(), "Latin1_General_100_CI_AS".into())].into_iter().collect());
    preview.tables[0].columns[0].data_type = "TEXT".into();
    preview.tables[0].columns[0].length = Some(25);
    preview.native_types[0][0] = "nvarchar(25)".into();
    let plan = preview.plan().unwrap();
    let layout = preview.layout;
    editor.add_imported_plan(plan, layout).unwrap();
    let model = &editor.diagram.models[0];
    assert_eq!(model.physical_models[0].database_properties.as_ref().unwrap()["collation"], "Latin1_General_100_CI_AS");
    assert!(model.physical_models[0].database_creation.is_none());
    assert_eq!(model.logical.tables[0].columns[0].data_type, "TEXT");
    let native = &model.physical_models[0].schema.tables[0].columns[0];
    assert_eq!(native.data_type, "nvarchar(25)");
    assert_eq!(native.length, None);
    assert!(
        crate::ddl::generate(
            &model.physical_models[0].schema,
            crate::system(crate::diagram::models::Dbms::SqlServer),
            Default::default(),
        )
        .is_ok()
    );
    let path = dir.path().join("imported.json");
    editor.save_diagram(&path).unwrap();
    let restored = crate::storage::load_diagram(&path).unwrap();
    assert_eq!(restored.models[0].physical_models[0].database_properties.as_ref().unwrap()["collation"], "Latin1_General_100_CI_AS");
    assert!(restored.models[0].physical_models[0].database_creation.is_none());
    editor.open_creation_query(0, 0, "CREATE TABLE example (name nvarchar(25));".into()).unwrap();
    let DesignTab::Query(id) = editor.active_tab else { panic!("creation query not selected") };
    assert_eq!(editor.queries.sql(id), "CREATE TABLE example (name nvarchar(25));");
}

#[test]
fn imported_composite_foreign_key_survives_physical_view_and_save() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("schema.db");
    let connection = rusqlite::Connection::open(&source).unwrap();
    connection.execute_batch(
            "CREATE TABLE parent (a INTEGER NOT NULL, b INTEGER NOT NULL, PRIMARY KEY (a, b));
             CREATE TABLE child (a INTEGER, b INTEGER, FOREIGN KEY (a, b) REFERENCES parent(a, b));"
        ).unwrap();
    drop(connection);
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.preview_database_file(Dbms::Sqlite, &source).unwrap();
    editor.explorer.pending_source = Some(crate::diagram::models::DatabaseSource::SqlServer {
        profile_name: "test".into(),
        host: "localhost".into(),
        port: "1433".into(),
        database: "example".into(),
        windows_auth: false,
        ca_file: String::new(),
        trust_server_certificate: false,
    });
    let preview = editor.database_preview.as_mut().unwrap();
    for types in &mut preview.native_types {
        for native in types {
            *native = "int".into();
        }
    }
    let plan = preview.plan().unwrap();
    let layout = preview.layout;
    editor.add_imported_plan(plan, layout).unwrap();
    editor.open_physical(0, 0);
    let path = dir.path().join("diagram.json");
    editor.save_diagram(&path).unwrap();
    let restored = crate::storage::load_diagram(&path).unwrap();
    let ddl = crate::ddl::generate(
        &restored.models[0].physical_models[0].schema,
        crate::system(crate::diagram::models::Dbms::SqlServer),
        Default::default(),
    )
    .unwrap();
    assert!(
        ddl.contains("FOREIGN KEY (a, b) REFERENCES parent (a, b)"),
        "{ddl}"
    );
}

#[test]
fn sqlite_import_generates_other_dbms_from_logical_types() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("schema.db");
    let connection = rusqlite::Connection::open(&source).unwrap();
    connection.execute_batch("CREATE TABLE example (id INTEGER PRIMARY KEY, title VARCHAR(40), amount DECIMAL(18,4), version ROWVERSION);").unwrap();
    drop(connection);
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.preview_database_file(Dbms::Sqlite, &source).unwrap();
    let preview = editor.database_preview.as_ref().unwrap();
    let plan = preview.plan().unwrap();
    let layout = preview.layout;
    editor.add_imported_plan(plan, layout).unwrap();
    let model = &mut editor.diagram.models[0];
    assert_eq!(model.logical.tables[0].columns[1].data_type, "TEXT");
    assert_eq!(model.logical.tables[0].columns[3].data_type, "DECIMAL");
    assert_eq!(model.physical_models[0].schema.tables[0].columns[3].data_type, "ROWVERSION");
    assert_eq!(
        model.physical_models[0].schema.tables[0].columns[1].data_type,
        "VARCHAR(40)"
    );
    model
        .add_physical(crate::system(crate::diagram::models::Dbms::SqlServer))
        .unwrap();
    assert_eq!(
        model.physical_models[1].schema.tables[0].columns[1].data_type,
        "nvarchar(40)"
    );
    assert_eq!(
        model.physical_models[1].schema.tables[0].columns[2].data_type,
        "decimal(18,4)"
    );
    editor.diagram.validate().unwrap();
}

#[test]
fn csv_import_creates_model_pair_without_database_source() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("example.csv");
    std::fs::write(&source, "id,name\n1,example\n").unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.preview_csv(&source).unwrap();
    let preview = editor.import_preview.take().unwrap();
    editor.add_imported_table(preview).unwrap();
    assert_eq!(editor.diagram.models.len(), 1);
    let models = &editor.diagram.models[0];
    assert!(models.physical_models.is_empty());
}

#[test]
fn large_database_review_starts_with_column_editors_collapsed() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("many.db");
    let connection = rusqlite::Connection::open(&source).unwrap();
    for i in 0..21 {
        connection
            .execute_batch(&format!("CREATE TABLE t{i} (distinct_column INTEGER);"))
            .unwrap();
    }
    drop(connection);
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.preview_database_file(Dbms::Sqlite, &source).unwrap();
    let ctx = egui::Context::default();
    let mut output = None;
    for _ in 0..3 {
        output = Some(crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
                ..Default::default()
            },
            |root| editor.show_database_preview(root.ctx()),
        ));
    }
    let output = output.unwrap();
    assert!(text_position(&output, "Edit columns").is_some());
    assert!(text_position(&output, "distinct_column").is_none());
}

#[test]
fn sqlite_review_imports_selected_tables_without_overlaps_and_saves_links() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("schema.db");
    let connection = rusqlite::Connection::open(&source).unwrap();
    connection
            .execute_batch(
                "CREATE TABLE parent (id INTEGER PRIMARY KEY, title TEXT); \
                 INSERT INTO parent (title) VALUES ('longer title'); \
                 CREATE TABLE child (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES parent(id));",
            )
            .unwrap();
    drop(connection);
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let existing = editor.diagram.add_table();
    editor.diagram.tables[0].name = "existing".into();
    let original = serde_json::to_string(&editor.diagram).unwrap();
    editor.preview_database_file(Dbms::Sqlite, &source).unwrap();
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), original);
    let preview = editor.database_preview.as_mut().unwrap();
    let title = preview
        .tables
        .iter_mut()
        .find(|table| table.name == "parent")
        .unwrap()
        .columns
        .iter_mut()
        .find(|column| column.name == "title")
        .unwrap();
    assert_eq!(title.length, Some(12));
    title.length = Some(25);
    let plan = preview.plan().unwrap();
    let layout = preview.layout;
    editor.add_imported_plan(plan, layout).unwrap();
    assert_eq!(editor.selected_tables.len(), 2);
    assert!(!editor.selected_tables.contains(&existing));
    assert_eq!(editor.diagram.relationships.len(), 1);
    let rects: Vec<_> = editor
        .diagram
        .tables
        .iter()
        .map(canvas::table_rect)
        .collect();
    for (index, rect) in rects.iter().enumerate() {
        for other in rects.iter().skip(index + 1) {
            assert!(!rect.intersects(*other));
        }
    }
    let saved = dir.path().join("diagram.json");
    editor.save_diagram(&saved).unwrap();
    let restored = crate::storage::load_diagram(&saved).unwrap();
    assert_eq!(restored.relationships.len(), 1);
    assert_eq!(
        restored
            .tables
            .iter()
            .find(|table| table.name == "parent")
            .unwrap()
            .columns
            .iter()
            .find(|column| column.name == "title")
            .unwrap()
            .length,
        Some(25)
    );
    restored.validate().unwrap();
    let before = serde_json::to_string(&editor.diagram).unwrap();
    let preview = editor.database_preview.as_ref().unwrap();
    let plan = preview.plan().unwrap();
    let layout = preview.layout;
    assert!(editor.add_imported_plan(plan, layout).is_err());
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
}

#[test]
fn sqlite_review_can_be_cancelled_without_changing_the_diagram() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("schema.db");
    let connection = rusqlite::Connection::open(&source).unwrap();
    connection
        .execute_batch("CREATE TABLE example (id INTEGER PRIMARY KEY);")
        .unwrap();
    drop(connection);
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.preview_database_file(Dbms::Sqlite, &source).unwrap();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
                events,
                ..Default::default()
            },
            |root| editor.show_database_preview(root.ctx()),
        )
    };
    for _ in 0..3 {
        let _ = frame(&mut editor, vec![]);
    }
    let output = frame(&mut editor, vec![]);
    assert!(text_position(&output, "Result: 1 tables, 0 foreign-key column links").is_some());
    let position = text_position(&output, "Cancel").unwrap() + Vec2::new(5.0, 5.0);
    let button = |pressed| egui::Event::PointerButton {
        pos: position,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = frame(
        &mut editor,
        vec![egui::Event::PointerMoved(position), button(true)],
    );
    let _ = frame(&mut editor, vec![button(false)]);
    assert!(editor.database_preview.is_none());
    assert!(editor.diagram.tables.is_empty());
}

#[test]
fn json_preview_edits_import_related_tables_and_preserve_existing_diagram() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("report.json");
    std::fs::write(
        &source,
        r#"{
            "edition":"Q3 2026",
            "rows":[{"rank":1,"vehicle":"Ford"},{"rank":2,"vehicle":"Hyundai"}]
        }"#,
    )
    .unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let existing = editor.diagram.add_table();
    editor.diagram.tables[0].name = "existing".into();
    editor.click_table(existing);
    let before = serde_json::to_string(&editor.diagram).unwrap();
    editor.preview_json(&source).unwrap();
    assert!(editor.import_is_json);
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    let preview = editor.import_preview.as_mut().unwrap();
    preview.name = "reports".into();
    preview.json_table_prefix = Some(String::new());
    let rows = preview
        .columns
        .iter_mut()
        .find(|c| c.name == "rows")
        .unwrap();
    let child = rows.json.table.as_deref_mut().unwrap();
    child.name = "vehicles".into();
    child
        .columns
        .iter_mut()
        .find(|c| c.name == "vehicle")
        .unwrap()
        .name = "description".into();
    let preview = editor.import_preview.take().unwrap();
    let root = editor.add_imported_table(preview).unwrap();
    assert_eq!(editor.diagram.tables.len(), 3);
    assert_eq!(editor.diagram.tables[1].name, "reports");
    assert_eq!(editor.diagram.tables[2].name, "vehicles");
    assert!(
        editor.diagram.tables[2]
            .columns
            .iter()
            .any(|c| c.name == "description" && c.length == Some(7))
    );
    assert_eq!(editor.diagram.relationships.len(), 1);
    assert_eq!(editor.diagram.relationships[0].to_table, root);
    assert_eq!(editor.selected_tables.len(), 2);
    assert!(!editor.selected_tables.contains(&existing));
    let path = dir.path().join("diagram.json");
    editor.save_diagram(&path).unwrap();
    let restored = crate::storage::load_diagram(&path).unwrap();
    assert_eq!(restored.tables[2].name, "vehicles");
    assert_eq!(restored.relationships.len(), 1);
    restored.validate().unwrap();
}

#[test]
fn json_preview_can_be_cancelled_and_bad_input_does_not_change_diagram() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("report.json");
    std::fs::write(&source, r#"{"rows":[{"rank":1}]}"#).unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.preview_json(&source).unwrap();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
                events,
                ..Default::default()
            },
            |root| editor.show_import_preview(root.ctx()),
        )
    };
    for _ in 0..3 {
        let _ = frame(&mut editor, vec![]);
    }
    let output = frame(&mut editor, vec![]);
    assert!(
        text_position(
            &output,
            "1 root records examined. Review the inferred structure before adding it."
        )
        .is_some()
    );
    let position = text_position(&output, "Cancel").unwrap() + Vec2::new(5.0, 5.0);
    let button = |pressed| egui::Event::PointerButton {
        pos: position,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = frame(
        &mut editor,
        vec![egui::Event::PointerMoved(position), button(true)],
    );
    let _ = frame(&mut editor, vec![button(false)]);
    assert!(editor.import_preview.is_none());
    assert!(editor.diagram.tables.is_empty());
    let csv = dir.path().join("input.csv");
    std::fs::write(&csv, "name\nFord\n").unwrap();
    editor.preview_csv(&csv).unwrap();
    assert!(!editor.import_is_json);
    assert_eq!(editor.import_preview.as_ref().unwrap().name, "input");
    editor.import_preview = None;
    std::fs::write(&source, "{oops").unwrap();
    assert!(editor.preview_json(&source).is_err());
    assert!(editor.import_preview.is_none());
    assert!(editor.diagram.tables.is_empty());
}

#[test]
fn imports_avoid_existing_and_each_other_without_moving_existing_tables() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("movies.csv");
    std::fs::write(&source, "id,genres\n1,\"[{\"\"name\"\":\"\"Drama\"\"}]\"\n").unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.add_table();
    editor.diagram.tables[0].x = 40.0;
    editor.diagram.tables[0].y = 40.0;
    let original = serde_json::to_string(&editor.diagram.tables[0]).unwrap();
    for name in ["movies", "films", "shows"] {
        let mut preview = csv::infer_file(&source).unwrap();
        preview.name = name.into();
        preview.select_all_json(true);
        editor.add_imported_table(preview).unwrap();
    }
    assert_eq!(
        serde_json::to_string(&editor.diagram.tables[0]).unwrap(),
        original
    );
    let rects: Vec<_> = editor
        .diagram
        .tables
        .iter()
        .map(canvas::table_rect)
        .collect();
    for (i, rect) in rects.iter().enumerate() {
        assert!(Rect::from_min_size(Pos2::ZERO, CANVAS_SIZE).contains_rect(*rect));
        for other in rects.iter().skip(i + 1) {
            assert!(!rect.expand(19.0).intersects(other.expand(19.0)));
        }
    }
    assert_eq!(editor.selected_tables.len(), 2);
    editor.diagram.validate().unwrap();
}

#[test]
fn imports_larger_than_initial_canvas_expand_instead_of_failing() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("movies.csv");
    std::fs::write(&source, "id,title\n1,Film\n").unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let id = editor.diagram.add_table();
    editor.click_table(id);
    let mut preview = csv::infer_file(&source).unwrap();
    let template = preview.columns[1].clone();
    for i in 0..100 {
        let mut column = template.clone();
        column.name = format!("column_{i}");
        preview.columns.push(column);
    }
    let before = serde_json::to_string(&editor.diagram.tables[0]).unwrap();
    let imported = editor.add_imported_table(preview).unwrap();
    assert_eq!(
        serde_json::to_string(&editor.diagram.tables[0]).unwrap(),
        before
    );
    assert_eq!(editor.diagram.tables[0].id, id);
    assert_eq!(editor.selected_tables, HashSet::from([imported]));
    editor
        .zoom
        .expand_canvas(&editor.diagram, &editor.route_cache);
    let bounds = canvas::table_rect(&editor.diagram.tables[1]);
    assert!(bounds.height() > CANVAS_SIZE.y);
    assert!(bounds.bottom() < editor.zoom.canvas_size.y);
    assert!(!bounds.intersects(canvas::table_rect(&editor.diagram.tables[0])));
}

#[test]
fn child_grid_edits_are_used_by_import_and_saved() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("movies.csv");
    std::fs::write(&source, "id,genres\n1,\"[{\"\"name\"\":\"\"Drama\"\"}]\"\n").unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.preview_csv(&source).unwrap();
    editor
        .import_preview
        .as_mut()
        .unwrap()
        .select_all_json(true);
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
                events,
                ..Default::default()
            },
            |root| editor.show_import_preview(root.ctx()),
        )
    };
    for _ in 0..3 {
        let _ = frame(&mut editor, vec![]);
    }
    let output = frame(&mut editor, vec![]);
    assert!(text_position(&output, "Edit child table: genres").is_some());
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    let position = text_position(&output, "_row_id").unwrap() + Vec2::splat(5.0);
    let _ = frame(
        &mut editor,
        vec![egui::Event::PointerMoved(position), button(position, true)],
    );
    let _ = frame(&mut editor, vec![button(position, false)]);
    let modifiers = egui::Modifiers {
        ctrl: true,
        command: true,
        ..Default::default()
    };
    let _ = frame(
        &mut editor,
        vec![
            egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            },
            egui::Event::Text("genre_key".into()),
        ],
    );
    let preview = editor.import_preview.take().unwrap();
    let child = preview.columns[1].json.table.as_deref().unwrap();
    assert_eq!(child.columns[0].name, "genre_key");
    editor.add_imported_table(preview).unwrap();
    assert_eq!(editor.diagram.tables[1].columns[0].name, "genre_key");
    assert!(editor.diagram.tables[1].columns[0].primary_key);
    let path = dir.path().join("diagram.json");
    editor.save_diagram(&path).unwrap();
    let restored = crate::storage::load_diagram(&path).unwrap();
    assert_eq!(restored.tables[1].columns[0].name, "genre_key");
    restored.validate().unwrap();
}

fn text_position(output: &egui::FullOutput, value: &str) -> Option<Pos2> {
    fn find(shape: &egui::Shape, value: &str) -> Option<Pos2> {
        match shape {
            egui::Shape::Text(text) if text.galley.job.text == value => Some(text.pos),
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, value)),
            _ => None,
        }
    }
    output
        .shapes
        .iter()
        .find_map(|shape| find(&shape.shape, value))
}

#[test]
fn grid_headers_align_with_rows_and_window_resizes() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("movies.csv");
    let mut contents = "id,title\n".to_owned();
    for i in 0..50 {
        contents.push_str(&format!("{i},Movie{i}\n"));
    }
    std::fs::write(&source, contents).unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.preview_csv(&source).unwrap();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
                events,
                ..Default::default()
            },
            |root| editor.show_import_preview(root.ctx()),
        )
    };
    let _ = frame(&mut editor, vec![]);
    let _ = frame(&mut editor, vec![]);
    let output = frame(&mut editor, vec![]);
    let name_header = text_position(&output, "Column name").unwrap();
    let title = text_position(&output, "title").unwrap();
    let type_header = text_position(&output, "Logical type").unwrap();
    let integer = text_position(&output, "INTEGER").unwrap();
    let null_header = text_position(&output, "Allow nulls").unwrap();
    assert!(
        (name_header.x - title.x).abs() < 12.0,
        "name header {name_header:?}, row {title:?}"
    );
    assert!(
        (type_header.x - integer.x).abs() < 12.0,
        "type header {type_header:?}, row {integer:?}"
    );
    assert!(null_header.x > integer.x);
    let window_id = egui::Id::unique(Some("Import CSV"));
    let before = egui::containers::AreaState::load(&ctx, window_id)
        .unwrap()
        .rect();
    let corner = before.right_bottom() - Vec2::splat(2.0);
    let destination = corner + Vec2::new(90.0, 100.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = frame(
        &mut editor,
        vec![egui::Event::PointerMoved(corner), button(corner, true)],
    );
    let _ = frame(&mut editor, vec![egui::Event::PointerMoved(destination)]);
    let _ = frame(&mut editor, vec![button(destination, false)]);
    let _ = frame(&mut editor, vec![]);
    let after = egui::containers::AreaState::load(&ctx, window_id)
        .unwrap()
        .rect();
    assert!(
        after.width() > before.width() + 50.0,
        "before {before:?}, after {after:?}"
    );
    assert!(
        after.height() > before.height() + 50.0,
        "before {before:?}, after {after:?}"
    );
}

#[test]
fn preview_can_be_cancelled_without_changing_the_diagram() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("movies.csv");
    std::fs::write(&source, "id,title\n1,Film\n").unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.preview_csv(&source).unwrap();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                events,
                ..Default::default()
            },
            |root| editor.show_import_preview(root.ctx()),
        )
    };
    let _ = frame(&mut editor, vec![]);
    let output = frame(&mut editor, vec![]);
    let position = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "Cancel" => {
                Some(text.pos + text.galley.size() / 2.0)
            }
            _ => None,
        })
        .expect("cancel button is visible");
    let button = |pressed| egui::Event::PointerButton {
        pos: position,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = frame(
        &mut editor,
        vec![egui::Event::PointerMoved(position), button(true)],
    );
    let _ = frame(&mut editor, vec![button(false)]);
    assert!(editor.import_preview.is_none());
    assert!(editor.diagram.tables.is_empty());
}

#[test]
fn import_is_reviewed_before_mutation_and_saved_with_diagram() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("movies.csv");
    std::fs::write(&source, "id,title,score\n1,Film,4.2\n2,Other,\n").unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.preview_csv(&source).unwrap();
    assert!(editor.diagram.tables.is_empty());
    let mut preview = editor.import_preview.take().unwrap();
    preview.name = "films".into();
    preview.columns[1].name = "name".into();
    let id = editor.add_imported_table(preview.clone()).unwrap();
    assert_eq!(editor.selected, Some(id));
    let table = &editor.diagram.tables[0];
    assert_eq!(table.name, "films");
    assert_eq!(table.columns.len(), 3);
    assert_eq!(table.columns[1].name, "name");
    assert!(table.columns[0].primary_key);
    assert!(table.columns[2].nullable);
    let before = serde_json::to_string(&editor.diagram).unwrap();
    assert!(editor.add_imported_table(preview).is_err());
    assert_eq!(before, serde_json::to_string(&editor.diagram).unwrap());
    let path = dir.path().join("diagram.json");
    editor.save_diagram(&path).unwrap();
    let restored = crate::storage::load_diagram(&path).unwrap();
    assert_eq!(restored.tables[0].columns[2].data_type, "DECIMAL");
}

#[test]
fn json_choices_and_select_all_work_through_review_buttons() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("movies.csv");
    let mut writer = ::csv::Writer::from_path(&source).unwrap();
    writer.write_record(["id", "genres", "company"]).unwrap();
    writer
        .write_record(["1", r#"[{"name":"Drama"}]"#, r#"{"name":"Studio"}"#])
        .unwrap();
    writer.flush().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.preview_csv(&source).unwrap();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
                events,
                ..Default::default()
            },
            |root| {
                let ctx_owned = root.ctx().clone();
                let ctx = &ctx_owned;
                egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
                editor.show_import_preview(ctx);
            },
        )
    };
    for _ in 0..3 {
        let _ = frame(&mut editor, vec![]);
    }
    for (label, expected_tables) in [
        ("Expand", 2),
        ("Select all JSON", 3),
        ("Keep all as text", 1),
        ("Select all JSON", 3),
        ("Add tables", 3),
    ] {
        let output = frame(&mut editor, vec![]);
        let position =
            text_position(&output, label).expect("review control is visible") + Vec2::new(5.0, 5.0);
        let button = |pressed| egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(
            &mut editor,
            vec![egui::Event::PointerMoved(position), button(true)],
        );
        let _ = frame(&mut editor, vec![button(false)]);
        if label != "Add tables" {
            assert!(editor.diagram.tables.is_empty());
            assert_eq!(
                editor
                    .import_preview
                    .as_ref()
                    .unwrap()
                    .plan()
                    .unwrap()
                    .tables
                    .len(),
                expected_tables
            );
        }
    }
    assert!(editor.import_preview.is_none());
    for _ in 0..3 {
        let _ = frame(&mut editor, vec![]);
    }
    assert_eq!(editor.diagram.tables.len(), 3);
    assert_eq!(editor.diagram.relationships.len(), 2);
    assert_eq!(editor.selected, None);
    assert_eq!(
        editor.selected_tables,
        editor.diagram.tables.iter().map(|t| t.id).collect()
    );
    let positions: Vec<_> = editor.diagram.tables.iter().map(|t| (t.x, t.y)).collect();
    canvas::move_selection(
        &mut editor.diagram,
        &editor.selected_tables,
        Vec2::new(20.0, 30.0),
    );
    for (table, (x, y)) in editor.diagram.tables.iter().zip(positions) {
        assert_eq!((table.x, table.y), (x + 20.0, y + 30.0));
    }
    editor.diagram.validate().unwrap();
    let path = dir.path().join("diagram.json");
    editor.save_diagram(&path).unwrap();
    let restored = crate::storage::load_diagram(&path).unwrap();
    assert_eq!(restored.tables.len(), 3);
    assert_eq!(restored.relationships.len(), 2);
    for link in &restored.relationships {
        let parent = restored
            .tables
            .iter()
            .find(|t| t.id == link.to_table)
            .unwrap();
        assert!(
            parent
                .columns
                .iter()
                .find(|c| c.id == link.to_column)
                .unwrap()
                .primary_key
        );
    }
}

#[test]
fn child_table_name_conflicts_fail_without_partial_import() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("movies.csv");
    std::fs::write(&source, "id,genres\n1,\"[{\"\"name\"\":\"\"Drama\"\"}]\"\n").unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.add_table();
    editor.diagram.tables[0].name = "movies_genres".into();
    editor.preview_csv(&source).unwrap();
    let mut preview = editor.import_preview.take().unwrap();
    preview.select_all_json(true);
    let before = serde_json::to_string(&editor.diagram).unwrap();
    assert!(
        editor
            .add_imported_table(preview.clone())
            .unwrap_err()
            .contains("movies_genres")
    );
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    preview.name = "films".into();
    editor.add_imported_table(preview).unwrap();
    assert_eq!(editor.diagram.tables.len(), 3);
    editor.diagram.validate().unwrap();
}
