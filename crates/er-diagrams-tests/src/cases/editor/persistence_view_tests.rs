use super::*;

#[test]
fn new_diagram_does_not_confirm_a_clean_restored_diagram() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let diagram = dir.path().join("diagram.json");
    let mut editor = Editor::new(Ok(settings.clone()));
    editor.diagram.add_table();
    editor.save_diagram(&diagram).unwrap();
    let mut restored = Editor::new(Ok(settings));
    assert!(
        restored
            .new_diagram_with_confirmation(|_| panic!("clean diagram must not prompt"))
            .unwrap()
    );
}

#[test]
fn new_diagram_resets_document_and_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let old_path = dir.path().join("old.json");
    let mut editor = Editor::new(Ok(settings.clone()));
    editor.diagram.add_table();
    editor.save_diagram(&old_path).unwrap();
    editor.diagram.tables[0].name = "unsaved".into();
    editor.selected = Some(editor.diagram.tables[0].id);
    editor.tool = Tool::Link;
    editor.active_tab = DesignTab::Grid;
    assert!(!editor.new_diagram_with_confirmation(|_| false).unwrap());
    assert_eq!(editor.diagram.tables[0].name, "unsaved");
    assert_eq!(editor.path.as_deref(), Some(old_path.as_path()));
    assert!(editor.new_diagram_with_confirmation(|_| true).unwrap());
    assert!(editor.diagram.tables.is_empty());
    assert!(editor.diagram.models.is_empty());
    assert!(editor.path.is_none());
    assert!(editor.selected.is_none());
    assert!(editor.tool == Tool::Select);
    assert_eq!(editor.active_tab, DesignTab::Logical);
    assert_eq!(editor.open_design_tabs, [true; 3]);
    assert!(storage::last_diagram(&settings).unwrap().is_none());
    assert!(storage::load_diagram(&old_path).unwrap().tables[0].name != "unsaved");
    let restored = Editor::new(Ok(settings));
    assert!(restored.diagram.tables.is_empty());
    assert!(restored.path.is_none());
    editor.undo();
    assert!(editor.diagram.tables.is_empty());
    let new_path = dir.path().join("new.json");
    editor.diagram.add_table();
    editor.save_diagram(&new_path).unwrap();
    assert_eq!(
        storage::last_diagram(&dir.path().join("settings.json")).unwrap(),
        Some(std::fs::canonicalize(new_path).unwrap())
    );
}

#[test]
fn new_diagram_preserves_current_work_when_settings_cannot_be_updated() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.add_table();
    let before = serde_json::to_string(&editor.diagram).unwrap();
    editor.settings_path = Err("settings unavailable".into());
    assert!(editor.new_diagram_with_confirmation(|_| true).is_err());
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
}

#[test]
fn closed_designs_and_empty_workspace_survive_restart() {
    let dir = tempfile::tempdir_in(".").unwrap();
    let settings = dir.path().join("settings.json");
    let diagram = dir.path().join("diagram.json");
    let mut editor = Editor::new(Ok(settings.clone()));
    editor.diagram.add_table();
    editor.save_diagram(&diagram).unwrap();
    editor.close_design_tab(DesignTab::Logical);
    editor.close_design_tab(DesignTab::Columnar);
    editor.save_workspace().unwrap();
    let restored = Editor::new(Ok(settings.clone()));
    assert_eq!(restored.open_design_tabs, [false, false, true]);
    assert_eq!(restored.active_tab, DesignTab::Grid);
    editor.close_design_tab(DesignTab::Grid);
    editor.save_workspace().unwrap();
    let mut restored = Editor::new(Ok(settings.clone()));
    assert_eq!(restored.active_tab, DesignTab::None);
    assert_eq!(restored.diagram.tables.len(), 1);
    restored.reopen_design_tab(DesignTab::Columnar);
    restored.save_workspace().unwrap();
    let restored = Editor::new(Ok(settings));
    assert_eq!(restored.open_design_tabs, [false, true, false]);
    assert_eq!(restored.active_tab, DesignTab::Columnar);
    editor.open_diagram(&diagram).unwrap();
    assert_eq!(editor.open_design_tabs, [true; 3]);
    assert_eq!(editor.active_tab, DesignTab::Logical);
}

#[test]
fn queries_restore_and_close_with_no_design_tabs() {
    let dir = tempfile::tempdir_in(".").unwrap();
    let settings = dir.path().join("settings.json");
    let diagram = dir.path().join("diagram.json");
    let mut editor = Editor::new(Ok(settings.clone()));
    editor.save_diagram(&diagram).unwrap();
    storage::set_restore_connections(&settings, true).unwrap();
    editor.restore_connections = true;
    editor.open_design_tabs = [false; 3];
    let id = editor.queries.open_for_model(
        crate::diagram::models::DatabaseSource::Sqlite {
            path: "test.db".into(),
        },
        0,
    );
    editor.active_tab = DesignTab::Query(id);
    editor.save_workspace().unwrap();
    let mut restored = Editor::new(Ok(settings.clone()));
    assert_eq!(restored.open_design_tabs, [false; 3]);
    let id = restored.queries.tabs().next().unwrap().0;
    assert_eq!(restored.active_tab, DesignTab::Query(id));
    restored.close_query(id);
    assert_eq!(restored.active_tab, DesignTab::None);
    restored.save_workspace().unwrap();
    let restored = Editor::new(Ok(settings));
    assert_eq!(restored.active_tab, DesignTab::None);
    assert!(restored.queries.tabs().next().is_none());
}

#[test]
fn legacy_diagrams_get_explorer_snapshots_without_an_invented_source() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legacy.json");
    let mut diagram = Diagram::new();
    diagram.add_table();
    let mut json = serde_json::to_value(&diagram).unwrap();
    json.as_object_mut().unwrap().remove("models");
    std::fs::write(&path, json.to_string()).unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.open_diagram(&path).unwrap();
    let model = &editor.diagram.models[0];
    assert_eq!(model.name, "legacy");
    assert!(model.physical_models.is_empty());
    assert!(model.logical.tables == diagram.tables);
    assert!(editor.diagram.tables == diagram.tables);
    editor.diagram.validate().unwrap();
}

#[test]
fn key_style_survives_restart_and_loading_other_diagrams() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    storage::remember_key_style(&settings, storage::KeyStyle::Icon).unwrap();
    let mut editor = Editor::new(Ok(settings.clone()));
    assert_eq!(editor.key_style, storage::KeyStyle::Icon);
    let path = dir.path().join("diagram.json");
    editor.save_diagram(&path).unwrap();
    editor.load_diagram(&path).unwrap();
    assert_eq!(editor.key_style, storage::KeyStyle::Icon);
    let restored = Editor::new(Ok(settings));
    assert_eq!(restored.key_style, storage::KeyStyle::Icon);
}

#[test]
fn saving_restores_zoom_and_pending_pan_with_last_diagram() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let path = dir.path().join("diagram.json");
    let mut editor = Editor::new(Ok(settings.clone()));
    editor.diagram.add_table();
    editor.zoom.scale = 2.0;
    editor.zoom.offset = Vec2::new(20.0, 30.0);
    editor.zoom.requested_offset = Some(Vec2::new(400.0, 300.0));
    editor.save_diagram(&path).unwrap();
    let mut restored = Editor::new(Ok(settings));
    assert_eq!(restored.zoom.scale, 2.0);
    assert_eq!(
        restored.zoom.requested_offset,
        Some(Vec2::new(400.0, 300.0))
    );
    let ctx = egui::Context::default();
    let _ = crate::editor::test_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
            ..Default::default()
        },
        |root| {
            egui::CentralPanel::default().show(root, |ui| restored.canvas(ui));
        },
    );
    assert_eq!(restored.zoom.offset, Vec2::new(400.0, 300.0));
    assert_eq!(restored.zoom.scale, 2.0);
}

#[test]
fn legacy_files_reset_view_and_invalid_views_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("diagram.json");
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let mut json = serde_json::to_value(Diagram::new()).unwrap();
    json.as_object_mut().unwrap().remove("view");
    std::fs::write(&path, json.to_string()).unwrap();
    editor.zoom.scale = 4.0;
    editor.load_diagram(&path).unwrap();
    assert_eq!(editor.zoom.scale, 1.0);
    assert_eq!(editor.zoom.requested_offset, Some(Vec2::ZERO));
    for view in [
        serde_json::json!({"scale": 0.0, "position": [0.0, 0.0]}),
        serde_json::json!({"scale": 1.0, "position": [-1.0, 0.0]}),
    ] {
        json["view"] = view;
        std::fs::write(&path, json.to_string()).unwrap();
        assert!(editor.load_diagram(&path).is_err());
    }
}
