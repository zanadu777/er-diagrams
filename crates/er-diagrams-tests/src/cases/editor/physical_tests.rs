use super::*;
use crate::diagram::models::{Dbms, ImportedModels, PhysicalModel};

fn fixture() -> (tempfile::TempDir, Editor) {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let parent = editor.diagram.add_table();
    let child = editor.diagram.add_table();
    editor.diagram.link_tables(child, parent).unwrap();
    let logical = Schema {
        tables: editor.diagram.tables.clone(),
        relationships: editor.diagram.relationships.clone(),
        procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    };
    let mut native = logical.clone();
    native.tables[0].columns[0].data_type = "nvarchar(max)".into();
    native.tables[0].columns[0].length = Some(42);
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: logical.clone(),
        physical_models: vec![
            PhysicalModel {
                dbms: Some(Dbms::SqlServer),
                schema: native.clone(),
                presentation: Default::default(),
                actuals: vec![],
            },
            PhysicalModel {
                dbms: Some(Dbms::Sqlite),
                schema: native,
                presentation: Default::default(),
                actuals: vec![],
            },
        ],
    });
    editor.reset_history();
    (dir, editor)
}

#[test]
fn clipboard_converts_logical_types_and_physical_paste_is_undoable() {
    let (_dir, mut editor) = fixture();
    let id = editor.diagram.tables[0].id;
    editor.apply_selection(HashSet::from([id]));
    let text = editor.copy_selected_tables().unwrap().unwrap();
    editor.open_physical(0, 0);
    let count = editor.diagram.models[0].physical_models[0].schema.tables.len();
    let ctx = egui::Context::default();
    let _ = crate::editor::test_frame(&ctx, egui::RawInput {
        events: vec![egui::Event::Paste(text)], ..Default::default()
    }, |root| editor.diagram_clipboard_shortcuts(root.ctx()));
    assert!(editor.error.is_none(), "{:?}", editor.error);
    let target = &editor.diagram.models[0].physical_models[0].schema.tables;
    assert_eq!(target.len(), count + 1);
    assert_eq!(target.last().unwrap().name, "table_1_1");
    assert_eq!(target.last().unwrap().columns[0].data_type, "int");
    editor.undo();
    assert_eq!(editor.diagram.models[0].physical_models[0].schema.tables.len(), count);
    editor.redo();
    assert_eq!(editor.diagram.models[0].physical_models[0].schema.tables.len(), count + 1);
}

#[test]
fn clipboard_blocks_incompatible_native_models_without_partial_changes() {
    let (_dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    let child = editor.physical_editors.get_mut(&(0, 0)).unwrap();
    child.diagram.tables[0].columns[0].length = None;
    child.apply_selection(HashSet::from([child.diagram.tables[0].id]));
    let text = child.copy_selected_tables().unwrap().unwrap();
    editor.open_physical(0, 1);
    let before = serde_json::to_string(&editor.diagram.models[0].physical_models[1].schema).unwrap();
    let ctx = egui::Context::default();
    let _ = crate::editor::test_frame(&ctx, egui::RawInput {
        events: vec![egui::Event::Paste(text)], ..Default::default()
    }, |root| editor.diagram_clipboard_shortcuts(root.ctx()));
    assert!(editor.error.as_deref().unwrap().contains("same DBMS"));
    assert_eq!(serde_json::to_string(&editor.diagram.models[0].physical_models[1].schema).unwrap(), before);
}

#[test]
fn clipboard_preserves_native_column_metadata_and_rejects_unsafe_rename() {
    let (_dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    let child = editor.physical_editors.get_mut(&(0, 0)).unwrap();
    child.diagram.tables[0].columns[0].length = None;
    let table = &mut child.diagram.tables[0];
    table.native = Some(crate::ddl::metadata::TableDefinition {
        original_name: table.name.clone(),
        original_columns: table.columns.clone(),
        ..Default::default()
    });
    child.apply_selection(HashSet::from([child.diagram.tables[0].id]));
    let text = child.copy_selected_tables().unwrap().unwrap();
    child.paste_tables(&text).unwrap();
    let renamed = child.diagram.tables.last().unwrap();
    assert_eq!(renamed.name, "table_1_1");
    assert_eq!(renamed.native.as_ref().unwrap().original_columns[0].id, renamed.columns[0].id);

    child.diagram.tables[0].native.as_mut().unwrap().definition = Some("opaque native DDL".into());
    child.apply_selection(HashSet::from([child.diagram.tables[0].id]));
    let unsafe_text = child.copy_selected_tables().unwrap().unwrap();
    let before = serde_json::to_string(&child.diagram).unwrap();
    assert!(child.paste_tables(&unsafe_text).unwrap_err().contains("native table metadata"));
    assert_eq!(serde_json::to_string(&child.diagram).unwrap(), before);

    let mut target = Editor::new(Ok(_dir.path().join("other.json")));
    target.native_types = true;
    target.physical_dbms = Some(Dbms::SqlServer);
    target.paste_tables(&text).unwrap();
    let table = &target.diagram.tables[0];
    assert_eq!(table.native.as_ref().unwrap().original_columns[0].id, table.columns[0].id);
    target.diagram.validate_with_types(true).unwrap();
}

#[test]
fn clipboard_excludes_native_foreign_keys_to_unselected_tables() {
    let (dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    let child = editor.physical_editors.get_mut(&(0, 0)).unwrap();
    let link = &mut child.diagram.relationships[0];
    link.foreign_key = Some(crate::diagram::ForeignKeyPart {
        group: "external_fk".into(), ordinal: 0, count: 1,
        from_table: link.from_table, from_column: link.from_column,
        to_table: link.to_table, to_column: link.to_column,
    });
    let table = child.diagram.tables.iter_mut().find(|table| table.id == link.from_table).unwrap();
    let mut metadata = crate::ddl::metadata::TableDefinition {
        original_name: table.name.clone(), original_columns: table.columns.clone(), ..Default::default()
    };
    metadata.foreign_keys.insert("external_fk".into(), Default::default());
    table.native = Some(metadata);
    let id = table.id;
    child.apply_selection(HashSet::from([id]));
    let text = child.copy_selected_tables().unwrap().unwrap();
    child.paste_tables(&text).unwrap();
    assert!(child.diagram.tables.last().unwrap().native.as_ref().unwrap().foreign_keys.is_empty());
    let mut target = Editor::new(Ok(dir.path().join("target.json")));
    target.native_types = true;
    target.physical_dbms = Some(Dbms::SqlServer);
    target.paste_tables(&text).unwrap();
    assert!(target.diagram.relationships.is_empty());
    assert!(target.diagram.tables[0].native.as_ref().unwrap().foreign_keys.is_empty());
}

#[test]
fn isolated_editing_history_save_and_reload_with_overlapping_ids() {
    let (dir, mut editor) = fixture();
    let logical = serde_json::to_value((
        &editor.diagram.tables,
        &editor.diagram.relationships,
        &editor.diagram.models[0].logical,
    ))
    .unwrap();
    let other = editor.diagram.models[0].physical_models[1].schema.clone();
    editor.open_physical(0, 0);
    let child = editor.physical_editors.get_mut(&(0, 0)).unwrap();
    child.diagram.tables[0].name = "Edited physical".into();
    child.diagram.tables[0].x += 250.0;
    child.diagram.tables[0].columns[0].data_type = "decimal(19,4)".into();
    let id = child.diagram.add_table();
    assert!(
        id > child
            .diagram
            .relationships
            .iter()
            .map(|r| r.id)
            .max()
            .unwrap()
    );
    child
        .diagram
        .link_tables(id, child.diagram.tables[0].id)
        .unwrap();
    child.zoom.scale = 1.75;
    child.zoom.requested_offset = Some(Vec2::new(175.0, 350.0));
    editor.sync_physical(0, 0, false);
    editor.capture_toolbar_edit();
    let edited = editor.diagram.models[0].physical_models[0].schema.clone();
    assert!(editor.diagram.models[0].physical_models[1].schema == other);
    assert_eq!(
        logical,
        serde_json::to_value((
            &editor.diagram.tables,
            &editor.diagram.relationships,
            &editor.diagram.models[0].logical
        ))
        .unwrap()
    );
    editor.undo();
    assert!(editor.diagram.models[0].physical_models[0].schema != edited);
    editor.redo();
    assert!(editor.diagram.models[0].physical_models[0].schema == edited);
    editor.ensure_physical(0, 0);
    let path = dir.path().join("physical.json");
    editor.save_diagram(&path).unwrap();
    let saved = crate::storage::load_diagram(&path).unwrap();
    let physical = &saved.models[0].physical_models[0];
    assert!(physical.schema == edited);
    assert_eq!(physical.presentation.view.scale, 1.75);
    assert_eq!(physical.presentation.view.position, [100.0, 200.0]);
    assert_eq!(
        physical.presentation.routes.as_ref().unwrap().paths.len(),
        edited.relationships.len()
    );
    assert!(saved.models[0].physical_models[1].schema == other);
    let mut reopened = Editor::new(Ok(dir.path().join("other-settings.json")));
    reopened.open_diagram(&path).unwrap();
    reopened.open_physical(0, 0);
    let child = &reopened.physical_editors[&(0, 0)];
    assert!(child.diagram.tables == edited.tables);
    assert_eq!(
        child.diagram.tables[0].columns[0].data_type,
        "decimal(19,4)"
    );
    assert_eq!(child.diagram.tables[0].columns[0].length, Some(42));
    assert_eq!(child.zoom.scale, 1.75);
    assert!(child.route_cache.has_geometry());
    assert_eq!(
        logical,
        serde_json::to_value((
            &reopened.diagram.tables,
            &reopened.diagram.relationships,
            &reopened.diagram.models[0].logical
        ))
        .unwrap()
    );
}

#[test]
fn native_editor_does_not_clear_native_type_or_length() {
    let (_dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    let child = editor.physical_editors.get_mut(&(0, 0)).unwrap();
    child.click_table(child.diagram.tables[0].id);
    let original = child.diagram.tables[0].columns[0].clone();
    let ctx = egui::Context::default();
    let _ = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
        egui::CentralPanel::default().show(root, |ui| child.inspector(ui));
    });
    assert!(child.diagram.tables[0].columns[0] == original);
    child.diagram.validate_with_types(true).unwrap();
    assert!(child.diagram.validate().is_err());
}

#[test]
fn invalid_physical_types_are_marked_and_clear_after_correction() {
    let (_dir, mut editor) = fixture();
    editor.diagram.models[0].physical_models[0].schema.tables[0].columns[0].data_type =
        "TEXT".into();
    editor.diagram.models[0].physical_models[0].schema.tables[0].columns[0].length = Some(25);
    editor.open_physical(0, 0);
    let child = editor.physical_editors.get_mut(&(0, 0)).unwrap();
    let id = child.diagram.tables[0].id;
    child.click_table(id);
    let ctx = egui::Context::default();
    let frame = |child: &mut Editor| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
                ..Default::default()
            },
            |root| child.show_logical_design(root),
        )
    };
    let invalid = frame(child);
    let header_color = Color32::from_rgb(255, 190, 190);
    assert!(invalid.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Rect(rect) if rect.fill == header_color
    )));
    assert!(invalid.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text)
            if text.galley.text().contains("Invalid or unsupported SQL Server parameters")
    )));
    child.diagram.tables[0].columns[0].data_type = "nvarchar(25)".into();
    child.diagram.tables[0].columns[0].length = None;
    let corrected = frame(child);
    assert!(!corrected.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Rect(rect) if rect.fill == header_color
    )));
}

#[test]
fn physical_canvas_renders_native_inspector_without_changing_logical() {
    let (_dir, mut editor) = fixture();
    let logical = editor.diagram.tables.clone();
    editor.open_physical(0, 0);
    let child = editor.physical_editors.get_mut(&(0, 0)).unwrap();
    child.click_table(child.diagram.tables[0].id);
    let ctx = egui::Context::default();
    let output = crate::editor::test_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
            ..Default::default()
        },
        |root| editor.show_physical(root, 0, 0, false),
    );
    fn contains_text(shape: &egui::Shape, value: &str) -> bool {
        match shape {
            egui::Shape::Text(text) => text.galley.text() == value,
            egui::Shape::Vec(shapes) => shapes.iter().any(|shape| contains_text(shape, value)),
            _ => false,
        }
    }
    assert!(
        output
            .shapes
            .iter()
            .any(|shape| contains_text(&shape.shape, "Native type"))
    );
    assert!(editor.diagram.tables == logical);
}

#[test]
fn tab_strip_position_is_stable_across_open_and_closed_tabs() {
    let (_dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    let query = editor
        .queries
        .open(crate::diagram::models::DatabaseSource::Sqlite {
            path: "test.db".into(),
        });
    for width in [600.0, 1000.0, 1800.0] {
        let ctx = egui::Context::default();
        let mut positions = Vec::new();
        for tab in [
            DesignTab::Logical,
            DesignTab::Physical(0, 0),
            DesignTab::Query(query),
            DesignTab::Grid,
            DesignTab::None,
        ] {
            editor.active_tab = tab;
            let mut top = 0.0;
            let output = crate::editor::test_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 800.0))),
                    ..Default::default()
                },
                |root| {
                    egui::Panel::top("toolbar").show(root, |ui| editor.show_toolbar(ui));
                    let panel = egui::Panel::top("test_tabs").show(root, |ui| {
                        let _ = tabs::tab_strip(
                            ui,
                            &mut editor.active_tab,
                            &editor.open_design_tabs,
                            &editor.queries,
                            &[(DesignTab::Physical(0, 0), "physical".to_owned())],
                            &[],
                            &[],
                        );
                    });
                    top = panel.response.rect.top();
                    egui::CentralPanel::default().show(root, |_| {});
                },
            );
            if matches!(tab, DesignTab::Physical(_, _)) {
                assert!(!output.shapes.iter().any(|shape| matches!(
                        &shape.shape, egui::Shape::Text(text)
                            if text.galley.text() == "Physical design only; edits are not applied to any database."
                    )));
            }
            positions.push(top);
        }
        assert!(
            positions
                .iter()
                .all(|top| (*top - positions[0]).abs() < 0.1),
            "tab strip moved at width {width}: {positions:?}"
        );
    }
}

#[test]
fn physical_toolbar_undo_restores_the_physical_snapshot() {
    let (_dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    let original = editor.diagram.models[0].physical_models[0].schema.tables[0]
        .name
        .clone();
    editor
        .physical_editors
        .get_mut(&(0, 0))
        .unwrap()
        .diagram
        .tables[0]
        .name = "Edited".into();
    editor.sync_physical(0, 0, false);
    editor.capture_toolbar_edit();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| editor.show_toolbar(ui));
            },
        )
    };
    let output = frame(&mut editor, vec![]);
    let pos = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Undo" => {
                Some(text.pos + text.galley.size() / 2.0)
            }
            _ => None,
        })
        .unwrap();
    let pointer = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = frame(
        &mut editor,
        vec![egui::Event::PointerMoved(pos), pointer(true)],
    );
    let _ = frame(&mut editor, vec![pointer(false)]);
    assert_eq!(
        editor.diagram.models[0].physical_models[0].schema.tables[0].name,
        original
    );
    editor.ensure_physical(0, 0);
    assert_eq!(
        editor.physical_editors[&(0, 0)].diagram.tables[0].name,
        original
    );
}

#[test]
fn regeneration_refreshes_open_child_and_is_undoable() {
    let (_dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    editor
        .physical_editors
        .get_mut(&(0, 0))
        .unwrap()
        .diagram
        .tables[0]
        .name = "physical edit".into();
    editor.sync_physical(0, 0, false);
    editor.capture_toolbar_edit();
    let before = editor.diagram.models[0].physical_models[0].schema.clone();
    editor.regenerate_physical_model(0, 0).unwrap();
    let generated = editor.diagram.models[0].physical_models[0].schema.clone();
    assert!(before != generated);
    editor.ensure_physical(0, 0);
    assert!(editor.physical_editors[&(0, 0)].diagram.tables == generated.tables);
    editor.undo();
    editor.ensure_physical(0, 0);
    assert!(editor.physical_editors[&(0, 0)].diagram.tables == before.tables);
    editor.redo();
    editor.ensure_physical(0, 0);
    assert!(editor.physical_editors[&(0, 0)].diagram.tables == generated.tables);
}

#[test]
fn regenerating_identical_schema_discards_old_route_cache() {
    let (_dir, mut editor) = fixture();
    editor.regenerate_physical_model(0, 0).unwrap();
    editor.open_physical(0, 0);
    editor.sync_physical(0, 0, true);
    assert!(editor.physical_editors[&(0, 0)].route_cache.has_geometry());
    editor.regenerate_physical_model(0, 0).unwrap();
    assert_eq!(editor.active_tab, DesignTab::Physical(0, 0));
    assert!(!editor.physical_editors[&(0, 0)].route_cache.has_geometry());
}

#[test]
fn physical_tabs_close_reopen_restore_and_legacy_load() {
    let (dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    editor.open_physical(0, 1);
    editor.close_design_tab(DesignTab::Physical(0, 0));
    assert!(!editor.physical_editors.contains_key(&(0, 0)));
    assert_eq!(editor.active_tab, DesignTab::Physical(0, 1));
    editor.open_physical(0, 0);
    let path = dir.path().join("workspace.json");
    editor.save_diagram(&path).unwrap();
    editor.save_workspace().unwrap();
    let restored = Editor::new(Ok(dir.path().join("settings.json")));
    assert_eq!(restored.active_tab, DesignTab::Physical(0, 0));
    assert_eq!(restored.physical_editors.len(), 2);
    let mut json = serde_json::to_value(&restored.diagram).unwrap();
    json["models"][0]["physical_models"][0]
        .as_object_mut()
        .unwrap()
        .remove("presentation");
    let legacy: Diagram = serde_json::from_value(json).unwrap();
    legacy.validate().unwrap();
    assert!(
        legacy.models[0].physical_models[0]
            .presentation
            .next_id
            .is_none()
    );
}

#[test]
fn stacked_physical_layout_is_arranged_even_when_first_touched_outside_show_full() {
    let (_dir, mut editor) = fixture();
    for table in &mut editor.diagram.models[0].physical_models[0].schema.tables {
        (table.x, table.y) = (0.0, 0.0);
    }
    let table = editor.diagram.models[0].physical_models[0].schema.tables[0].id;
    // Selecting a physical table in the explorer shows its inspector before the diagram is ever opened.
    editor.explorer.selection = Some(explorer::Node::Schema(0, explorer::ModelKind::Physical(0), explorer::SchemaNode::Table(explorer::TableLocation::Tables, table)));
    let ctx = egui::Context::default();
    crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
        egui::CentralPanel::default().show(root, |ui| editor.inspector(ui));
    });
    let stored = &editor.diagram.models[0].physical_models[0];
    assert!(stored.presentation.next_id.is_some(), "the inspector initialises the physical presentation");
    let positions = |editor: &Editor| editor.diagram.models[0].physical_models[0].schema.tables.iter()
        .map(|table| (table.x.to_bits(), table.y.to_bits())).collect::<std::collections::HashSet<_>>();
    assert_eq!(positions(&editor).len(), 2, "tables are no longer stacked after the first touch");
    editor.physical_editors.clear();
    editor.open_physical(0, 0);
    assert_eq!(positions(&editor).len(), 2);

    // Files saved by the old code (stacked, but already initialised) are repaired on Show full.
    for table in &mut editor.diagram.models[0].physical_models[0].schema.tables {
        (table.x, table.y) = (0.0, 0.0);
    }
    editor.physical_editors.clear();
    editor.open_physical(0, 0);
    assert_eq!(positions(&editor).len(), 2);
    let child = &editor.physical_editors[&(0, 0)].diagram;
    assert!(child.tables == editor.diagram.models[0].physical_models[0].schema.tables, "the arranged layout is saved to the model");
}

#[test]
fn physical_columnar_has_its_own_lane_layout_and_stays_in_sync_with_full_view() {
    let (dir, mut editor) = fixture();
    let physical = |editor: &Editor| editor.diagram.models[0].physical_models[0].clone();
    let before = physical(&editor).schema.tables;
    editor.open_physical(0, 0);
    editor.open_physical_columnar(0, 0);
    assert_eq!(editor.active_tab, DesignTab::PhysicalColumnar(0, 0));
    let stored = physical(&editor);
    assert_eq!(stored.presentation.columnar_positions.len(), 2, "every table gets a columnar position");
    let [parent, child] = [stored.schema.tables[0].id, stored.schema.tables[1].id];
    assert!(
        stored.presentation.columnar_positions[&parent][0] < stored.presentation.columnar_positions[&child][0],
        "the referenced table is in an earlier lane"
    );
    assert!(stored.schema.tables.iter().zip(&before).all(|(a, b)| (a.x, a.y) == (b.x, b.y)), "the full layout is untouched");

    // A rename in Columnar reaches the full physical editor, which must not overwrite it afterwards.
    editor.physical_columnar_editors.get_mut(&(0, 0)).unwrap().diagram.tables[0].name = "dbo.Renamed".into();
    editor.sync_physical_columnar(0, 0);
    assert_eq!(editor.physical_editors[&(0, 0)].diagram.tables[0].name, "dbo.Renamed");
    editor.sync_physical(0, 0, false);
    assert_eq!(physical(&editor).schema.tables[0].name, "dbo.Renamed");

    // And the other way round.
    editor.physical_editors.get_mut(&(0, 0)).unwrap().diagram.tables[1].name = "dbo.Other".into();
    editor.sync_physical(0, 0, false);
    assert_eq!(editor.physical_columnar_editors[&(0, 0)].diagram.tables[1].name, "dbo.Other");
    editor.sync_physical_columnar(0, 0);
    assert_eq!(physical(&editor).schema.tables[1].name, "dbo.Other");

    let path = dir.path().join("columnar.json");
    editor.save_diagram(&path).unwrap();
    editor.save_workspace().unwrap();
    let restored = Editor::new(Ok(dir.path().join("settings.json")));
    assert_eq!(restored.active_tab, DesignTab::PhysicalColumnar(0, 0));
    assert!(restored.physical_columnar_editors.contains_key(&(0, 0)));
    assert!(restored.physical_editors.contains_key(&(0, 0)));
    assert_eq!(
        restored.diagram.models[0].physical_models[0].presentation.columnar_positions,
        physical(&editor).presentation.columnar_positions
    );

    editor.close_design_tab(DesignTab::PhysicalColumnar(0, 0));
    assert!(!editor.physical_columnar_editors.contains_key(&(0, 0)));
    assert_eq!(editor.active_tab, DesignTab::Logical);
}
