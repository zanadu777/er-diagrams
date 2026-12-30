use super::*;

#[test]
fn selected_column_delete_cleans_dependencies_and_is_undoable() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let target = editor.diagram.add_table();
    let source = editor.diagram.add_table();
    editor.diagram.link_tables(source, target).unwrap();
    let column = editor.diagram.tables[0].columns[0].id;
    editor.diagram.tables[0].is_lookup = true;
    editor.diagram.tables[0].specified_values = true;
    editor.diagram.tables[0].lookup_rows = vec![vec![Some("one".into())]];
    editor.selected = Some(target);
    editor.selected_tables = HashSet::from([target]);
    editor.selected_column = Some((target, column));
    editor.reset_history();
    let ctx = egui::Context::default();
    let key = egui::Event::Key {
        key: egui::Key::Delete, physical_key: None, pressed: true, repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    crate::editor::test_frame(&ctx, egui::RawInput { events: vec![key], ..Default::default() }, |root| {
        egui::CentralPanel::default().show(root, |_| {});
        editor.handle_delete_key(root.ctx());
    });
    assert!(editor.diagram.tables[0].columns.is_empty());
    assert_eq!(editor.diagram.tables[0].lookup_rows, vec![Vec::<Option<String>>::new()]);
    assert!(editor.diagram.relationships.is_empty());
    assert!(editor.selected_column.is_none());
    assert!(editor.pending_delete.is_none());
    editor.undo();
    assert_eq!(editor.diagram.tables[0].columns[0].id, column);
    assert_eq!(editor.diagram.relationships.len(), 1);
    editor.redo();
    assert!(editor.diagram.tables[0].columns.is_empty());
}

#[test]
fn selected_column_delete_respects_sync_key_and_text_focus() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let table = editor.diagram.add_table();
    let column = editor.diagram.tables[0].columns[0].id;
    editor.diagram.tables[0].sync_key = true;
    editor.selected = Some(table);
    editor.selected_tables = HashSet::from([table]);
    editor.selected_column = Some((table, column));
    let ctx = egui::Context::default();
    let key = || egui::Event::Key {
        key: egui::Key::Delete, physical_key: None, pressed: true, repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    let mut text = "text".to_string();
    for _ in 0..2 {
        crate::editor::test_frame(&ctx, egui::RawInput { events: vec![key()], ..Default::default() }, |root| {
            egui::CentralPanel::default().show(root, |ui| { ui.text_edit_singleline(&mut text).request_focus(); });
            editor.handle_delete_key(root.ctx());
        });
    }
    assert!(editor.error.is_none());
    assert!(editor.diagram.has_column(table, column));
    let ctx = egui::Context::default();
    crate::editor::test_frame(&ctx, egui::RawInput { events: vec![key()], ..Default::default() }, |root| {
        egui::CentralPanel::default().show(root, |_| {});
        editor.handle_delete_key(root.ctx());
    });
    assert!(editor.error.as_deref().unwrap().contains("Turn off Sync key"));
    assert!(editor.diagram.has_column(table, column));
    assert_eq!(editor.selected_column, Some((table, column)));
}

#[test]
fn multi_column_delete_is_atomic_when_a_key_is_locked() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let table = editor.diagram.add_table();
    let key = editor.diagram.tables[0].columns[0].id;
    er_diagrams::test_support::editor::table_details::TableEdit::AddColumn
        .apply(&mut editor.diagram, table, "TEXT").unwrap();
    let other = editor.diagram.tables[0].columns[1].id;
    editor.diagram.tables[0].sync_key = true;
    editor.selected = Some(table);
    editor.selected_tables = HashSet::from([table]);
    editor.selected_column = Some((table, other));
    editor.selected_columns = HashSet::from([(table, key), (table, other)]);
    let before = serde_json::to_string(&editor.diagram).unwrap();
    let ctx = egui::Context::default();
    crate::editor::test_frame(&ctx, egui::RawInput { events: vec![egui::Event::Key {
        key: egui::Key::Delete, physical_key: None, pressed: true, repeat: false,
        modifiers: egui::Modifiers::NONE,
    }], ..Default::default() }, |root| {
        egui::CentralPanel::default().show(root, |_| {});
        editor.handle_delete_key(root.ctx());
    });
    assert!(editor.error.as_deref().unwrap().contains("Sync key"));
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    assert_eq!(editor.selected_columns.len(), 2);
}

#[test]
fn delete_key_requires_confirmation_and_cancel_preserves_diagram() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let first = editor.diagram.add_table();
    let second = editor.diagram.add_table();
    let survivor = editor.diagram.add_table();
    editor.diagram.link_tables(second, first).unwrap();
    editor.diagram.link_tables(survivor, first).unwrap();
    editor.diagram.link_tables(survivor, survivor).unwrap();
    editor.selected_tables = HashSet::from([first, second]);
    let before = serde_json::to_string(&editor.diagram).unwrap();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                events,
                ..Default::default()
            },
            |root| {
                let ctx_owned = root.ctx().clone();
                let ctx = &ctx_owned;
                egui::CentralPanel::default().show(root, |_| {});
                editor.handle_delete_key(ctx);
                editor.show_delete_confirmation(ctx);
            },
        )
    };
    let key = |key| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = frame(&mut editor, vec![key(egui::Key::Delete)]);
    assert_eq!(editor.pending_delete, Some(HashSet::from([first, second])));
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    let _ = frame(&mut editor, vec![key(egui::Key::Escape)]);
    assert!(editor.pending_delete.is_none());
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    editor.request_delete();
    let output = frame(&mut editor, vec![]);
    let position = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "Delete tables" => {
                Some(text.pos + text.galley.size() / 2.0)
            }
            _ => None,
        })
        .unwrap();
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
    assert!(editor.pending_delete.is_none());
    assert_eq!(editor.diagram.tables.len(), 1);
    assert_eq!(editor.diagram.tables[0].id, survivor);
    assert_eq!(editor.diagram.relationships.len(), 1);
    assert_eq!(editor.diagram.relationships[0].to_table, survivor);
    assert!(editor.selected_tables.is_empty());
    assert!(editor.selected.is_none());
    editor.diagram.validate().unwrap();
}

#[test]
fn delete_does_not_remove_tables_when_editing_text() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let id = editor.diagram.add_table();
    editor.click_table(id);
    let ctx = egui::Context::default();
    let mut text = "table name".to_owned();
    for _ in 0..2 {
        let _ = crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::Delete,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |root| {
                let ctx_owned = root.ctx().clone();
                let ctx = &ctx_owned;
                egui::CentralPanel::default().show(root, |ui| {
                    ui.text_edit_singleline(&mut text).request_focus();
                });
                editor.handle_delete_key(ctx);
            },
        );
    }
    assert!(editor.pending_delete.is_none());
    assert_eq!(editor.diagram.tables.len(), 1);
}
