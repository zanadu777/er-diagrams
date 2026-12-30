use super::*;
use crate::diagram::models::ImportedModels;

fn fixture() -> (tempfile::TempDir, Editor, DatabaseSource, Schema, Schema) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.db");
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE parent (id INTEGER PRIMARY KEY);
            CREATE TABLE child (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES parent(id));",
        )
        .unwrap();
    let preview = crate::dbms::sqlite::import::infer_file(&path).unwrap();
    let mut logical = Schema::from_plan(&preview.plan().unwrap());
    logical.remember_database_state();
    let physical = physical_schema(&preview).unwrap();
    let source = DatabaseSource::Sqlite { path };
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical,
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            schema: physical.clone(),
            presentation: Default::default(),
            dbms: Some(Dbms::Sqlite),
            actuals: vec![ActualDatabase {
                name: "Source".into(),
                source: source.clone(),
            }],
        }],
    });
    connection
        .execute_batch(
            "CREATE VIEW parent_view AS SELECT id FROM parent;
            ALTER TABLE child ADD COLUMN description TEXT;",
        )
        .unwrap();
    let preview = crate::dbms::sqlite::import::infer_file(match &source {
        DatabaseSource::Sqlite { path } => path,
        _ => unreachable!(),
    })
    .unwrap();
    let mut logical = Schema::from_plan(&preview.plan().unwrap());
    logical.views = preview.views.clone();
    let physical = physical_schema(&preview).unwrap();
    (dir, editor, source, logical, physical)
}

#[test]
fn model_refresh_captures_database_properties_without_overwriting_creation_choices() {
    let (_dir, mut editor, _source, logical, physical) = fixture();
    let source = DatabaseSource::SqlServer {
        profile_name: "test".into(), host: "localhost".into(), port: "1433".into(),
        database: "example".into(), windows_auth: false, ca_file: String::new(),
        trust_server_certificate: false,
    };
    let model = &mut editor.diagram.models[0].physical_models[0];
    model.dbms = Some(Dbms::SqlServer);
    model.actuals[0].source = source.clone();
    model.database_creation = Some([("collation".into(), "Chosen_Collation".into())].into_iter().collect());
    editor.reset_history();
    let properties = Some([("collation".into(), "Database_Collation".into())].into_iter().collect());
    editor.receive_model_refresh_with_properties((0, source.clone()), logical.clone(), physical.clone(), properties).unwrap();
    let model = &editor.diagram.models[0].physical_models[0];
    assert_eq!(model.database_properties.as_ref().unwrap()["collation"], "Database_Collation");
    assert_eq!(model.database_creation.as_ref().unwrap()["collation"], "Chosen_Collation");
    editor.undo();
    assert!(editor.diagram.models[0].physical_models[0].database_properties.is_none());
    editor.redo();
    assert_eq!(editor.diagram.models[0].physical_models[0].database_properties.as_ref().unwrap()["collation"], "Database_Collation");

    editor.diagram.models[0].logical.tables[0].columns[0].name = "Edited".into();
    let properties = Some([("collation".into(), "Refreshed_Collation".into())].into_iter().collect());
    editor.receive_model_refresh_with_properties((0, source), logical, physical, properties).unwrap();
    assert_eq!(editor.diagram.models[0].physical_models[0].database_properties.as_ref().unwrap()["collation"], "Database_Collation");
    let (key, logical, physical, properties) = editor.explorer.model_refresh_result.take().unwrap();
    editor.apply_model_refresh_with_properties(key, logical, physical, properties).unwrap();
    assert_eq!(editor.diagram.models[0].physical_models[0].database_properties.as_ref().unwrap()["collation"], "Refreshed_Collation");
    assert_eq!(editor.diagram.models[0].physical_models[0].database_creation.as_ref().unwrap()["collation"], "Chosen_Collation");
}

#[test]
fn refresh_preserves_specified_values_by_column_and_rejects_data_loss() {
    let (_dir, mut editor, source, mut logical, physical) = fixture();
    let old = editor.diagram.models[0].logical.tables.iter_mut()
        .find(|table| table.name == "child").unwrap();
    old.is_lookup = true;
    old.specified_values = true;
    old.lookup_rows = vec![vec![Some("1".into()), Some("2".into())]];
    old.columns[0].nullable = false;
    old.identity_overrides.insert(old.columns[0].id, true);
    let refreshed = logical.tables.iter_mut().find(|table| table.name == "child").unwrap();
    refreshed.columns.swap(0, 1);
    editor.apply_model_refresh((0, source.clone()), logical.clone(), physical.clone()).unwrap();
    let saved = editor.diagram.models[0].logical.tables.iter().find(|table| table.name == "child").unwrap();
    assert!(saved.specified_values);
    assert!(saved.column_is_identity(&saved.columns[1]));
    assert_eq!(saved.lookup_rows, vec![vec![Some("2".into()), Some("1".into()), None]]);
    let before = serde_json::to_string(&editor.diagram).unwrap();
    let mut missing_column = logical.clone();
    missing_column.tables.iter_mut().find(|table| table.name == "child").unwrap().columns.remove(0);
    assert!(editor.apply_model_refresh((0, source.clone()), missing_column, physical.clone())
        .unwrap_err().contains("missing from the database"));
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    let mut changed_type = logical.clone();
    changed_type.tables.iter_mut().find(|table| table.name == "child").unwrap().columns[0].data_type = "TEXT".into();
    assert!(editor.apply_model_refresh((0, source.clone()), changed_type, physical.clone())
        .unwrap_err().contains("type has changed"));
    let mut missing_table = logical;
    missing_table.tables.retain(|table| table.name != "child");
    assert!(editor.apply_model_refresh((0, source), missing_table, physical)
        .unwrap_err().contains("missing from the database"));
}

#[test]
fn explicit_refresh_updates_both_models_and_persists_views_without_prompt_for_unedited_models() {
    let (dir, mut editor, source, logical, physical) = fixture();
    editor.diagram.models[0].logical.tables[0].is_lookup = true;
    editor.diagram.models[0].logical.tables[1].is_subtype = true;
    editor.open_physical(0, 0);
    let child = editor.physical_editors.get_mut(&(0, 0)).unwrap();
    child.diagram.tables[0].x = 321.0;
    child.diagram.tables[0].is_lookup = true;
    child.diagram.tables[1].is_join = true;
    editor.sync_physical(0, 0, false);
    let id = editor.diagram.models[0].physical_models[0].schema.tables[0].id;
    editor
        .receive_model_refresh((0, source), logical, physical)
        .unwrap();
    assert!(editor.explorer.model_refresh_result.is_none());
    let model = &editor.diagram.models[0];
    assert_eq!(model.logical.views.len(), 1);
    assert_eq!(model.physical_models[0].schema.views.len(), 1);
    assert_eq!(model.physical_models[0].schema.tables[0].id, id);
    assert_eq!(model.physical_models[0].schema.tables[0].x, 321.0);
    assert!(model.logical.tables[0].is_lookup);
    assert!(model.logical.tables[1].is_subtype);
    assert!(model.physical_models[0].schema.tables[0].is_lookup);
    assert!(model.physical_models[0].schema.tables[1].is_join);
    assert!(crate::ddl::script_tables(&model.physical_models[0].schema, crate::system(Dbms::Sqlite), Default::default()).is_ok());
    assert_eq!(editor.physical_editors[&(0, 0)].diagram.tables[0].x, 321.0);
    let path = dir.path().join("saved.json");
    editor.save_diagram(&path).unwrap();
    editor.open_diagram(&path).unwrap();
    assert_eq!(editor.diagram.models[0].logical.views.len(), 1);
    assert!(editor.diagram.models[0].logical.tables[0].is_lookup);
    assert!(editor.diagram.models[0].logical.tables[1].is_subtype);
    assert!(editor.diagram.models[0].physical_models[0].schema.tables[0].is_lookup);
    assert!(editor.diagram.models[0].physical_models[0].schema.tables[1].is_join);
    assert_eq!(
        editor.diagram.models[0].physical_models[0]
            .schema
            .views
            .len(),
        1
    );
}

#[test]
fn refresh_preserves_and_reapplies_the_synchronized_lookup_key() {
    let (_dir, mut editor, source, logical, physical) = fixture();
    let parent = editor.diagram.models[0].logical.tables.iter().find(|table| table.name == "parent").unwrap().id;
    editor.apply_logical_table_edits(0, parent, vec![
        er_diagrams::test_support::editor::table_details::TableEdit::SetLookup(true),
        er_diagrams::test_support::editor::table_details::TableEdit::SetSyncKey(true),
    ]);
    assert!(editor.error.is_none());
    let old = &editor.diagram.models[0].logical;
    let old_key = old.tables.iter().find(|table| table.id == parent).unwrap().columns.iter().find(|column| column.primary_key).unwrap().id;
    let old_link = old.relationships.iter().find(|link| link.to_table == parent).unwrap().id;
    editor.apply_model_refresh((0, source.clone()), logical.clone(), physical.clone()).unwrap();
    let refreshed = &editor.diagram.models[0].logical;
    let table = refreshed.tables.iter().find(|table| table.name == "parent").unwrap();
    assert!(table.is_lookup && table.sync_key);
    assert_eq!(table.columns.iter().find(|column| column.primary_key).unwrap().name, "parent_Id");
    assert_eq!(table.columns.iter().find(|column| column.primary_key).unwrap().id, old_key);
    let link = refreshed.relationships.iter().find(|link| link.to_table == table.id).unwrap();
    assert_eq!(link.id, old_link);
    assert_eq!(link.to_column, table.columns.iter().find(|column| column.primary_key).unwrap().id);
    refreshed.validate().unwrap();
    editor.receive_model_refresh((0, source), logical, physical).unwrap();
    assert!(editor.explorer.model_refresh_result.is_some());
}

#[test]
fn edited_models_require_confirmation_even_after_save_and_cancel_preserves_them() {
    let (dir, mut editor, source, logical, physical) = fixture();
    editor.diagram.models[0].physical_models[0].schema.tables[0].name = "Edited".into();
    let path = dir.path().join("edited.json");
    editor.save_diagram(&path).unwrap();
    editor.open_diagram(&path).unwrap();
    let before = serde_json::to_string(&editor.diagram).unwrap();
    editor
        .receive_model_refresh((0, source), logical, physical)
        .unwrap();
    assert!(editor.explorer.model_refresh_result.is_some());
    assert_eq!(before, serde_json::to_string(&editor.diagram).unwrap());
    editor.explorer.model_refresh_result = None;
    assert_eq!(before, serde_json::to_string(&editor.diagram).unwrap());
}

#[test]
fn confirming_refresh_replaces_edits_and_resets_the_baseline() {
    let (_dir, mut editor, source, logical, physical) = fixture();
    editor.diagram.models[0].logical.tables[0].columns[0].name = "Edited".into();
    editor
        .receive_model_refresh((0, source), logical, physical)
        .unwrap();
    let (key, logical, physical, properties) = editor
        .explorer
        .model_refresh_result
        .take()
        .expect("confirmation needed");
    editor
        .apply_model_refresh_with_properties(key.clone(), logical.clone(), physical.clone(), properties)
        .unwrap();
    editor
        .receive_model_refresh(key, logical, physical)
        .unwrap();
    assert!(editor.explorer.model_refresh_result.is_none());
    assert_ne!(
        editor.diagram.models[0].logical.tables[0].columns[0].name,
        "Edited"
    );
}

#[test]
fn legacy_snapshots_accept_added_views_but_warn_about_structural_differences() {
    let (_dir, mut editor, source, mut logical, mut physical) = fixture();
    let old_logical = &mut editor.diagram.models[0].logical;
    old_logical.refresh_baseline = None;
    let old_physical = &mut editor.diagram.models[0].physical_models[0].schema;
    old_physical.refresh_baseline = None;
    logical
        .tables
        .iter_mut()
        .for_each(|table| table.columns.retain(|column| column.name != "description"));
    physical.tables.iter_mut().for_each(|table| {
        table.columns.retain(|column| column.name != "description");
        if let Some(metadata) = &mut table.native {
            metadata.original_columns.retain(|column| column.name != "description");
            metadata.columns.remove("description");
        }
    });
    editor
        .receive_model_refresh((0, source), logical, physical)
        .unwrap();
    assert!(editor.explorer.model_refresh_result.is_none());
    assert_eq!(editor.diagram.models[0].logical.views.len(), 1);
}

#[test]
fn explicit_refresh_worker_updates_models_while_automatic_refresh_only_updates_actual() {
    let (_dir, mut editor, source, _, _) = fixture();
    let ctx = egui::Context::default();
    let poll = |editor: &mut Editor| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while editor.explorer.worker.is_some() {
            assert!(std::time::Instant::now() < deadline);
            crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
                editor.show_explorer(root)
            });
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    };
    editor.refresh_explorer(0, source.clone(), &ctx).unwrap();
    poll(&mut editor);
    assert_eq!(editor.explorer.live[&(0, source.clone())].views.len(), 1);
    assert!(editor.diagram.models[0].logical.views.is_empty());
    editor.request_model_refresh(0, source, &ctx).unwrap();
    poll(&mut editor);
    assert!(editor.error.is_none(), "{:?}", editor.error);
    assert_eq!(editor.diagram.models[0].logical.views.len(), 1);
    assert_eq!(
        editor.diagram.models[0].physical_models[0]
            .schema
            .views
            .len(),
        1
    );
    assert!(editor.explorer.model_refresh_result.is_none());
}

#[test]
fn refresh_worker_accepts_view_only_database_snapshots() {
    let (dir, mut editor, _, _, _) = fixture();
    let path = dir.path().join("view-only.duckdb");
    let connection = duckdb::Connection::open(&path).unwrap();
    connection.execute_batch("CREATE VIEW v AS SELECT 1 AS n;").unwrap();
    drop(connection);
    let source = DatabaseSource::DuckDb { path };
    editor.diagram.models[0].physical_models[0].actuals[0].source = source.clone();
    editor.diagram.models[0].physical_models[0].dbms = Some(Dbms::DuckDb);
    let ctx = egui::Context::default();
    editor.request_model_refresh(0, source.clone(), &ctx).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while editor.explorer.worker.is_some() {
        assert!(std::time::Instant::now() < deadline);
        crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
            editor.show_explorer(root)
        });
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(editor.error.is_none(), "{:?}", editor.error);
    let actual = &editor.explorer.live[&(0, source)];
    assert!(actual.tables.is_empty());
    assert_eq!(actual.views.len(), 1);
    let model = &editor.diagram.models[0];
    assert!(model.logical.tables.is_empty());
    assert_eq!(model.logical.views.len(), 1);
    assert!(model.physical_models[0].schema.tables.is_empty());
    assert_eq!(model.physical_models[0].schema.views.len(), 1);
}

#[test]
fn refresh_is_undoable_and_leaves_other_models_and_design_canvas_unchanged() {
    let (_dir, mut editor, source, logical, physical) = fixture();
    editor.diagram.add_table();
    let design = editor.diagram.tables.clone();
    editor.diagram.models[0]
        .add_physical(crate::system(Dbms::SqlServer))
        .unwrap();
    let other = serde_json::to_value(&editor.diagram.models[0].physical_models[1]).unwrap();
    editor.open_physical(0, 0);
    editor.reset_history();
    let before = serde_json::to_value(&editor.diagram.models).unwrap();
    editor
        .receive_model_refresh((0, source), logical, physical)
        .unwrap();
    let after = serde_json::to_value(&editor.diagram.models).unwrap();
    assert_ne!(before, after);
    assert_eq!(
        other,
        serde_json::to_value(&editor.diagram.models[0].physical_models[1]).unwrap()
    );
    assert!(editor.diagram.tables == design);
    editor.undo();
    assert_eq!(
        before,
        serde_json::to_value(&editor.diagram.models).unwrap()
    );
    editor.redo();
    assert_eq!(after, serde_json::to_value(&editor.diagram.models).unwrap());
}

#[test]
fn rebasing_preserves_foreign_key_metadata_and_valid_identities() {
    let (_dir, editor, _, _, physical) = fixture();
    let mut existing = editor.diagram.models[0].physical_models[0].schema.clone();
    for table in &mut existing.tables {
        table.id += 1000;
        table
            .columns
            .iter_mut()
            .for_each(|column| column.id += 1000);
    }
    for link in &mut existing.relationships {
        link.id += 1000;
        link.from_table += 1000;
        link.to_table += 1000;
        link.from_column += 1000;
        link.to_column += 1000;
        let part = link.foreign_key.as_mut().unwrap();
        part.from_table = link.from_table;
        part.to_table = link.to_table;
        part.from_column = link.from_column;
        part.to_column = link.to_column;
    }
    let incoming = retain_model_identity(physical, &existing).unwrap();
    incoming.validate_native().unwrap();
    assert_eq!(incoming.relationships[0].id, existing.relationships[0].id);
    assert_eq!(incoming.tables[0].id, existing.tables[0].id);
    assert!(crate::ddl::script_tables(&incoming, crate::system(Dbms::Sqlite), Default::default()).is_ok());
}

#[test]
fn rebasing_matches_structured_table_names_without_confusing_schemas() {
    let (_dir, editor, _, _, _) = fixture();
    let mut existing = editor.diagram.models[0].physical_models[0].schema.clone();
    existing.tables[0].name = "item".into();
    existing.tables[0].schema_name = Some("odd.schema".into());
    existing.tables[0].x = 123.0;
    existing.tables[1].name = "item".into();
    existing.tables[1].schema_name = Some("other".into());
    existing.tables[1].x = 456.0;

    let mut incoming = existing.clone();
    incoming.tables.reverse();
    for table in &mut incoming.tables {
        table.x = 0.0;
    }
    let refreshed = retain_model_identity(incoming, &existing).unwrap();
    assert_eq!(refreshed.tables[0].id, existing.tables[1].id);
    assert_eq!(refreshed.tables[0].x, 456.0);
    assert_eq!(refreshed.tables[1].id, existing.tables[0].id);
    assert_eq!(refreshed.tables[1].x, 123.0);

    let mut incoming = existing.clone();
    incoming.tables[0].schema_name = Some("renamed".into());
    incoming.tables[0].x = 9.0;
    let refreshed = retain_model_identity(incoming, &existing).unwrap();
    assert_ne!(refreshed.tables[0].id, existing.tables[0].id);
    assert_eq!(refreshed.tables[0].x, 9.0);
    assert_eq!(refreshed.tables[1].id, existing.tables[1].id);

    let mut incoming = existing.clone();
    incoming.tables[0].schema_name = None;
    incoming.tables[0].name = "odd.schema.item".into();
    let refreshed = retain_model_identity(incoming, &existing).unwrap();
    assert_ne!(refreshed.tables[0].id, existing.tables[0].id);
}

#[test]
fn refresh_definition_key_distinguishes_relationship_schemas() {
    let (_dir, editor, _, _, _) = fixture();
    let mut schema = editor.diagram.models[0].physical_models[0].schema.clone();
    for (table, name) in schema.tables.iter_mut().zip(["one", "two"]) {
        table.name = "item".into();
        table.schema_name = Some(name.into());
    }
    let original = schema.definition_key(false);
    let source = schema.relationships[0].from_table;
    let id = schema.tables.iter().find(|table| table.id == source).unwrap()
        .columns.iter().find(|column| column.name == "id").unwrap().id;
    schema.relationships[0].to_table = source;
    schema.relationships[0].to_column = id;
    assert_ne!(original, schema.definition_key(false));
}

#[test]
fn refresh_failure_preserves_both_models_and_clears_the_explicit_request() {
    let (_dir, mut editor, source, _, _) = fixture();
    let before = serde_json::to_value(&editor.diagram.models).unwrap();
    let key = (0, source);
    let (sender, receiver) = mpsc::channel();
    sender
        .send((key.clone(), Err("Database unavailable".into())))
        .unwrap();
    editor.explorer.worker = Some(receiver);
    editor.explorer.worker_key = Some(key.clone());
    editor.explorer.model_refresh_requested = Some(key.clone());
    let ctx = egui::Context::default();
    crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
        editor.show_explorer(root)
    });
    assert_eq!(
        before,
        serde_json::to_value(&editor.diagram.models).unwrap()
    );
    assert!(editor.explorer.refresh_errors[&key].contains("Database unavailable"));
    assert!(editor.explorer.model_refresh_requested.is_none());
    assert!(editor.explorer.model_refresh_result.is_none());
    assert!(editor.error.is_none());
}
