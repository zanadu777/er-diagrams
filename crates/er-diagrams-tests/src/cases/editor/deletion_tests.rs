use super::*;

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
