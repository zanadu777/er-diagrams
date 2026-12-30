use super::*;
use crate::diagram::{Table, TableKind};
use er_diagrams::test_support::logical_types;
use er_diagrams::test_support::editor::table_details::{TableDetails, TableDetailsConfig, TableEdit, TypeRules};

#[test]
fn moving_a_mixed_column_selection_keeps_canvas_order_and_values() {
    let mut diagram = Diagram::new();
    let table = diagram.add_table();
    let key = diagram.tables[0].columns[0].id;
    for _ in 0..3 {
        TableEdit::AddColumn.apply(&mut diagram, table, "TEXT").unwrap();
    }
    let ids: Vec<_> = diagram.tables[0].columns.iter().map(|column| column.id).collect();
    diagram.tables[0].lookup_rows = vec![["key", "a", "b", "c"].into_iter()
        .map(|value| Some(value.to_owned())).collect()];
    TableEdit::MoveColumns {
        columns: HashSet::from([key, ids[2]]), primary_key: false, before: Some(ids[3]),
    }.apply(&mut diagram, table, "TEXT").unwrap();
    assert_eq!(diagram.tables[0].columns.iter().map(|column| column.id).collect::<Vec<_>>(),
        vec![ids[1], key, ids[2], ids[3]]);
    assert!(diagram.tables[0].columns.iter().all(|column| !column.primary_key));
    assert_eq!(diagram.tables[0].lookup_rows[0], ["a", "key", "b", "c"].into_iter()
        .map(|value| Some(value.to_owned())).collect::<Vec<_>>());
    let before = serde_json::to_string(&diagram).unwrap();
    TableEdit::MoveColumns {
        columns: HashSet::from([key, ids[2]]), primary_key: false, before: Some(ids[3]),
    }.apply(&mut diagram, table, "TEXT").unwrap();
    assert_eq!(serde_json::to_string(&diagram).unwrap(), before);
}

#[test]
fn moving_columns_preserves_values_and_rejects_invalid_or_locked_moves_atomically() {
    let mut diagram = Diagram::new();
    let table = diagram.add_table();
    let key = diagram.tables[0].columns[0].id;
    TableEdit::AddColumn.apply(&mut diagram, table, "TEXT").unwrap();
    let a = diagram.tables[0].columns[1].id;
    TableEdit::AddColumn.apply(&mut diagram, table, "TEXT").unwrap();
    let b = diagram.tables[0].columns[2].id;
    diagram.tables[0].lookup_rows = vec![vec![Some("key".into()), None, Some("b".into())]];
    diagram.tables[0].sync_key = true;
    TableEdit::MoveColumn { column: b, primary_key: false, before: Some(a) }.apply(&mut diagram, table, "TEXT").unwrap();
    assert_eq!(diagram.tables[0].lookup_rows[0], vec![Some("key".into()), Some("b".into()), None]);
    let before = serde_json::to_string(&diagram).unwrap();
    TableEdit::MoveColumn { column: b, primary_key: false, before: Some(a) }.apply(&mut diagram, table, "TEXT").unwrap();
    assert_eq!(serde_json::to_string(&diagram).unwrap(), before);
    assert!(TableEdit::MoveColumn { column: b, primary_key: true, before: Some(key) }
        .apply(&mut diagram, table, "TEXT").unwrap_err().contains("Sync key"));
    assert_eq!(serde_json::to_string(&diagram).unwrap(), before);
    assert!(TableEdit::MoveColumns { columns: HashSet::from([a, b]), primary_key: true, before: Some(key) }
        .apply(&mut diagram, table, "TEXT").unwrap_err().contains("Sync key"));
    assert_eq!(serde_json::to_string(&diagram).unwrap(), before);
    diagram.tables[0].sync_key = false;
    diagram.tables[0].lookup_rows[0].pop();
    let before = serde_json::to_string(&diagram).unwrap();
    assert!(TableEdit::MoveColumn { column: a, primary_key: true, before: None }
        .apply(&mut diagram, table, "TEXT").unwrap_err().contains("Lookup rows"));
    assert!(TableEdit::MoveColumns { columns: HashSet::from([a, b]), primary_key: true, before: None }
        .apply(&mut diagram, table, "TEXT").unwrap_err().contains("Lookup rows"));
    assert_eq!(serde_json::to_string(&diagram).unwrap(), before);
}

fn details_frame(
    ctx: &egui::Context, table: &Table, config: TableDetailsConfig, events: Vec<egui::Event>,
) -> (egui::FullOutput, Vec<TableEdit>) {
    let mut edits = Vec::new();
    let output = crate::editor::test_frame(ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1500.0, 1000.0))),
        events, ..Default::default()
    }, |root| {
        egui::CentralPanel::default().show(root, |ui| {
            edits = TableDetails { table, tables: std::slice::from_ref(table),
                relationships: &[], config }.show(ui);
        });
    });
    (output, edits)
}

fn details_config(editable: bool) -> TableDetailsConfig<'static> {
    TableDetailsConfig {
        id: egui::Id::unique(("logical", 0, 1)),
        types: TypeRules::Logical(logical_types::TYPES),
        identifier_quoting: Default::default(),
        editable, show_header: true, name_suffix: None, show_relationships: true, linked_column: None, selected_column: None, selected_columns: None, depth: None, logical_table: None,
    }
}

#[test]
fn composite_relationship_checkbox_edits_one_group_and_survives_history_and_copy() {
    let mut editor = Editor::new(Err("no settings".into()));
    let parent = editor.diagram.add_table();
    let child = editor.diagram.add_table();
    let id = editor.diagram.id();
    let mut key = editor.diagram.tables[0].columns[0].clone();
    key.id = id;
    key.name = "tenant_id".into();
    editor.diagram.tables[0].columns.push(key);
    editor.diagram.link_tables(child, parent).unwrap();
    let relationship = editor.diagram.relationships[0].id;
    editor.click_table(child);
    editor.reset_history();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        let output = crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
            events, ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| editor.inspector(ui));
        });
        editor.record_history(None);
        output
    };
    let output = frame(&mut editor, vec![]);
    let pos = text_pos(&output.shapes, "Show multiple connectors").unwrap();
    assert!(text_pos(&output.shapes, "Composite relationship").is_some());
    let readonly_ctx = egui::Context::default();
    let mut readonly_edits = Vec::new();
    let readonly_frame = |events, edits: &mut Vec<TableEdit>| crate::editor::test_frame(&readonly_ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
        events, ..Default::default()
    }, |root| {
        egui::CentralPanel::default().show(root, |ui| {
            *edits = TableDetails {
                table: &editor.diagram.tables[1], tables: &editor.diagram.tables,
                relationships: &editor.diagram.relationships, config: details_config(false),
            }.show(ui);
        });
    });
    let readonly = readonly_frame(vec![], &mut readonly_edits);
    let readonly_pos = text_pos(&readonly.shapes, "Show multiple connectors").unwrap();
    let readonly_button = |pressed| egui::Event::PointerButton {
        pos: readonly_pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    readonly_frame(vec![egui::Event::PointerMoved(readonly_pos), readonly_button(true)], &mut readonly_edits);
    readonly_frame(vec![readonly_button(false)], &mut readonly_edits);
    assert!(readonly_edits.is_empty());
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(true)]);
    frame(&mut editor, vec![button(false)]);
    assert!(editor.diagram.relationships.iter().all(|link| link.foreign_key.as_ref().unwrap().show_multiple_connectors));
    editor.undo();
    assert!(editor.diagram.relationships.iter().all(|link| !link.foreign_key.as_ref().unwrap().show_multiple_connectors));
    editor.redo();
    assert!(editor.diagram.relationships.iter().all(|link| link.foreign_key.as_ref().unwrap().show_multiple_connectors));
    let restored: Diagram = serde_json::from_str(&serde_json::to_string(&editor.diagram).unwrap()).unwrap();
    assert!(restored.relationships.iter().all(|link| link.foreign_key.as_ref().unwrap().show_multiple_connectors));
    editor.apply_selection(HashSet::from([parent, child]));
    let text = editor.copy_selected_tables().unwrap().unwrap();
    editor.paste_tables(&text).unwrap();
    assert_eq!(editor.diagram.relationships.len(), 4);
    assert!(editor.diagram.relationships.iter().all(|link| link.foreign_key.as_ref().unwrap().show_multiple_connectors));
    editor.selected_relationship = Some(relationship);
    editor.selected = None;
    let output = frame(&mut editor, vec![]);
    let pos = text_pos(&output.shapes, "Show multiple connectors").unwrap();
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(true)]);
    frame(&mut editor, vec![button(false)]);
    assert!(editor.diagram.relationships[..2].iter().all(|link| !link.foreign_key.as_ref().unwrap().show_multiple_connectors));
    assert!(editor.diagram.relationships[2..].iter().all(|link| link.foreign_key.as_ref().unwrap().show_multiple_connectors));
}

#[test]
fn selected_column_highlights_its_inspector_row_and_remains_editable() {
    for dark in [false, true] {
        let mut editor = Editor::new(Err("no settings".into()));
        let table = editor.diagram.add_table();
        editor.diagram.tables[0].columns[0].name = "FirstColumn".into();
        TableEdit::AddColumn.apply(&mut editor.diagram, table, "TEXT").unwrap();
        editor.diagram.tables[0].columns[1].name = "OtherColumn".into();
        let first = editor.diagram.tables[0].columns[0].id;
        let second = editor.diagram.tables[0].columns[1].id;
        editor.selected = Some(table);
        editor.selected_tables = HashSet::from([table]);
        let ctx = egui::Context::default();
        ctx.set_visuals(if dark { egui::Visuals::dark() } else { egui::Visuals::light() });
        let color = if dark { Color32::from_rgb(39, 70, 94) } else { Color32::from_rgb(212, 233, 251) };
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
            events, ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| editor.inspector(ui));
        });
        let highlight = |output: &egui::FullOutput| output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if rect.fill == color && rect.rect.width() > 300.0 => Some(rect.rect),
            _ => None,
        });
        assert!(highlight(&frame(&mut editor, vec![])).is_none());
        editor.selected_column = Some((table, second));
        let output = frame(&mut editor, vec![]);
        let selected = highlight(&output).expect("selected column row background");
        let first_pos = text_pos(&output.shapes, "FirstColumn").unwrap();
        let second_pos = text_pos(&output.shapes, "OtherColumn").unwrap();
        assert!(selected.contains(second_pos));
        assert!(!selected.contains(first_pos));
        editor.selected_columns = HashSet::from([(table, first), (table, second)]);
        let output = frame(&mut editor, vec![]);
        let highlights: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if rect.fill == color && rect.rect.width() > 300.0 => Some(rect.rect),
            _ => None,
        }).collect();
        assert!(highlights.iter().any(|rect| rect.contains(first_pos)));
        assert!(highlights.iter().any(|rect| rect.contains(second_pos)));
        editor.selected_columns.clear();
        let button = |pressed| egui::Event::PointerButton {
            pos: second_pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(second_pos), button(true)]);
        frame(&mut editor, vec![button(false)]);
        frame(&mut editor, vec![egui::Event::Text("x".into())]);
        assert!(editor.diagram.tables[0].columns[1].name.contains('x'));
        editor.selected_column = Some((table, first));
        let output = frame(&mut editor, vec![]);
        let selected = highlight(&output).unwrap();
        assert!(selected.contains(text_pos(&output.shapes, "FirstColumn").unwrap()));
        editor.selected_column = Some((table + 1000, first));
        assert!(highlight(&frame(&mut editor, vec![])).is_none());
        editor.selected_column = None;
        assert!(highlight(&frame(&mut editor, vec![])).is_none());
    }
}

#[test]
fn identity_checkbox_is_only_available_for_supported_column_types() {
    fn text_origin(shapes: &[egui::epaint::ClippedShape], text: &str) -> Option<Pos2> {
        fn find(shape: &egui::Shape, text: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(shape) if shape.galley.job.text == text => Some(shape.pos),
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, text)),
                _ => None,
            }
        }
        shapes.iter().find_map(|shape| find(&shape.shape, text))
    }
    let mut diagram = Diagram::new();
    let id = diagram.add_table();
    diagram.tables[0].columns[0].name = "UniqueInteger".into();
    TableEdit::AddColumn.apply(&mut diagram, id, "TEXT").unwrap();
    diagram.tables[0].columns[1].name = "UniqueText".into();
    let table = &diagram.tables[0];
    let ctx = egui::Context::default();
    let config = details_config(true);
    let (output, _) = details_frame(&ctx, table, config, vec![]);
    let x = text_origin(&output.shapes, "Identity").unwrap().x + 8.0;
    let integer_pos = Pos2::new(x, text_pos(&output.shapes, "UniqueInteger").unwrap().y);
    let text_pos = Pos2::new(x, text_pos(&output.shapes, "UniqueText").unwrap().y);
    let click = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    details_frame(&ctx, table, config, vec![egui::Event::PointerMoved(integer_pos), click(integer_pos, true)]);
    let (_, edits) = details_frame(&ctx, table, config, vec![click(integer_pos, false)]);
    assert!(edits.iter().any(|edit| matches!(edit, TableEdit::SetIdentity { column, enabled: true } if *column == table.columns[0].id)));
    details_frame(&ctx, table, config, vec![egui::Event::PointerMoved(text_pos), click(text_pos, true)]);
    let (_, edits) = details_frame(&ctx, table, config, vec![click(text_pos, false)]);
    assert!(!edits.iter().any(|edit| matches!(edit, TableEdit::SetIdentity { .. })));
}

#[test]
fn specified_lookup_values_are_editable_undoable_and_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let id = editor.diagram.add_table();
    editor.diagram.tables[0].is_lookup = true;
    editor.click_table(id);
    editor.reset_history();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        let output = crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
            events, ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| editor.inspector(ui));
        });
        editor.record_history(None);
        output
    };
    let pos = text_pos(&frame(&mut editor, vec![]).shapes, "Specified values").unwrap();
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(true)]);
    frame(&mut editor, vec![button(false)]);
    assert!(editor.diagram.tables[0].specified_values);
    editor.undo();
    assert!(!editor.diagram.tables[0].specified_values);
    editor.redo();
    assert!(editor.diagram.tables[0].specified_values);
    assert!(text_pos(&frame(&mut editor, vec![]).shapes, "+ Add row").is_none());
    let column = editor.diagram.tables[0].columns[0].id;
    TableEdit::AppendLookupValue { row: 0, column, value: Some(String::new()) }
        .apply(&mut editor.diagram, id, "TEXT").unwrap();
    editor.record_history(None);
    TableEdit::SetLookupValue { row: 0, column, value: Some("O'Reilly".into()) }
        .apply(&mut editor.diagram, id, "TEXT").unwrap();
    editor.record_history(None);
    editor.undo();
    assert_eq!(editor.diagram.tables[0].lookup_rows, vec![vec![Some(String::new())]]);
    editor.redo();
    let path = dir.path().join("lookup-values.json");
    editor.save_diagram(&path).unwrap();
    let saved = crate::storage::load_diagram(&path).unwrap();
    assert_eq!(saved.tables[0].lookup_rows, vec![vec![Some("O'Reilly".into())]]);
    TableEdit::SetSpecifiedValues(false).apply(&mut editor.diagram, id, "TEXT").unwrap();
    assert_eq!(editor.diagram.tables[0].lookup_rows, saved.tables[0].lookup_rows);
    TableEdit::SetKind(TableKind::Subtype).apply(&mut editor.diagram, id, "TEXT").unwrap();
    assert!(!editor.diagram.tables[0].specified_values);
    assert_eq!(editor.diagram.tables[0].lookup_rows, saved.tables[0].lookup_rows);
}

#[test]
fn specified_values_create_rows_when_typing_in_the_blank_row() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let id = editor.diagram.add_table();
    let identity = editor.diagram.tables[0].columns[0].id;
    TableEdit::SetLookup(true).apply(&mut editor.diagram, id, "TEXT").unwrap();
    TableEdit::SetSpecifiedValues(true).apply(&mut editor.diagram, id, "TEXT").unwrap();
    TableEdit::SetIdentity { column: identity, enabled: true }
        .apply(&mut editor.diagram, id, "TEXT").unwrap();
    TableEdit::AddColumn.apply(&mut editor.diagram, id, "TEXT").unwrap();
    editor.click_table(id);
    editor.reset_history();
    let (readonly, _) = details_frame(
        &egui::Context::default(), &editor.diagram.tables[0], details_config(false), vec![],
    );
    assert!(text_pos(&readonly.shapes, "Type here").is_none());
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        let output = crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
            events, ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| editor.inspector(ui));
        });
        editor.record_history(None);
        output
    };
    let pos = text_pos(&frame(&mut editor, vec![]).shapes, "Type here").unwrap();
    let click = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![egui::Event::PointerMoved(pos), click(pos, true)]);
    frame(&mut editor, vec![click(pos, false)]);
    assert!(editor.diagram.tables[0].lookup_rows.is_empty());
    frame(&mut editor, vec![egui::Event::Text("Op".into())]);
    assert_eq!(editor.diagram.tables[0].lookup_rows, vec![vec![None, Some("Op".into())]]);
    frame(&mut editor, vec![egui::Event::Text("en".into())]);
    assert_eq!(editor.diagram.tables[0].lookup_rows, vec![vec![None, Some("Open".into())]]);
    let pos = text_pos(&frame(&mut editor, vec![]).shapes, "Type here").unwrap();
    frame(&mut editor, vec![egui::Event::PointerMoved(pos), click(pos, true)]);
    frame(&mut editor, vec![click(pos, false)]);
    frame(&mut editor, vec![egui::Event::Text("Closed".into())]);
    assert_eq!(editor.diagram.tables[0].lookup_rows, vec![
        vec![None, Some("Open".into())], vec![None, Some("Closed".into())],
    ]);
    editor.undo();
    assert_eq!(editor.diagram.tables[0].lookup_rows, vec![vec![None, Some("Open".into())]]);
    editor.redo();
    let path = dir.path().join("typed-values.json");
    editor.save_diagram(&path).unwrap();
    let saved = crate::storage::load_diagram(&path).unwrap();
    assert_eq!(saved.tables[0].lookup_rows, editor.diagram.tables[0].lookup_rows);
}

#[test]
fn append_lookup_value_handles_null_empty_and_stale_edits() {
    let mut diagram = Diagram::new();
    let id = diagram.add_table();
    let identity = diagram.tables[0].columns[0].id;
    TableEdit::SetLookup(true).apply(&mut diagram, id, "TEXT").unwrap();
    TableEdit::SetSpecifiedValues(true).apply(&mut diagram, id, "TEXT").unwrap();
    TableEdit::SetIdentity { column: identity, enabled: true }
        .apply(&mut diagram, id, "TEXT").unwrap();
    TableEdit::AddColumn.apply(&mut diagram, id, "TEXT").unwrap();
    let column = diagram.tables[0].columns[1].id;
    TableEdit::AppendLookupValue { row: 0, column, value: None }
        .apply(&mut diagram, id, "TEXT").unwrap();
    assert_eq!(diagram.tables[0].lookup_rows, vec![vec![None, None]]);
    assert!(TableEdit::AppendLookupValue { row: 0, column, value: Some("stale".into()) }
        .apply(&mut diagram, id, "TEXT").is_err());
    assert!(TableEdit::AppendLookupValue { row: 1, column: identity, value: Some("1".into()) }
        .apply(&mut diagram, id, "TEXT").is_err());
    TableEdit::AppendLookupValue { row: 1, column, value: Some(String::new()) }
        .apply(&mut diagram, id, "TEXT").unwrap();
    assert_eq!(diagram.tables[0].lookup_rows, vec![
        vec![None, None], vec![None, Some(String::new())],
    ]);
    let mut schema: crate::diagram::models::Schema =
        serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.tables = diagram.tables.clone();
    TableEdit::AppendLookupValue { row: 2, column, value: Some("model".into()) }
        .apply_to_schema(&mut schema, id, "TEXT").unwrap();
    assert_eq!(schema.tables[0].lookup_rows[2], vec![None, Some("model".into())]);
}

#[test]
fn specified_lookup_value_cells_return_text_and_null_edits() {
    let mut diagram = Diagram::new();
    diagram.add_table();
    let table = &mut diagram.tables[0];
    table.is_lookup = true;
    table.specified_values = true;
    table.lookup_rows = vec![vec![Some("seed".into())]];
    let ctx = egui::Context::default();
    let config = details_config(true);
    let (output, _) = details_frame(&ctx, table, config, vec![]);
    let pos = text_pos(&output.shapes, "seed").unwrap();
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    details_frame(&ctx, table, config, vec![egui::Event::PointerMoved(pos), button(true)]);
    details_frame(&ctx, table, config, vec![button(false)]);
    let (_, edits) = details_frame(&ctx, table, config, vec![egui::Event::Text("x".into())]);
    assert!(edits.iter().any(|edit| matches!(edit, TableEdit::SetLookupValue { value: Some(text), .. } if text.contains('x'))));
    let (output, _) = details_frame(&ctx, table, config, vec![]);
    let pos = text_pos(&output.shapes, "seed").unwrap();
    let right_button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE,
    };
    details_frame(&ctx, table, config, vec![egui::Event::PointerMoved(pos), right_button(true)]);
    details_frame(&ctx, table, config, vec![right_button(false)]);
    let (output, _) = details_frame(&ctx, table, config, vec![]);
    let null_pos = text_pos(&output.shapes, "Set NULL").unwrap();
    let null_button = |pressed| egui::Event::PointerButton {
        pos: null_pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    details_frame(&ctx, table, config, vec![egui::Event::PointerMoved(null_pos), null_button(true)]);
    let (_, edits) = details_frame(&ctx, table, config, vec![null_button(false)]);
    assert!(edits.iter().any(|edit| matches!(edit, TableEdit::SetLookupValue { value: None, .. })));
    let (output, edits) = details_frame(&egui::Context::default(), table, details_config(false), vec![]);
    assert!(edits.is_empty());
    assert!(text_pos(&output.shapes, "+ Add row").is_none());
}

#[test]
fn specified_lookup_values_render_bordered_aligned_cells() {
    fn count_cells(shape: &egui::Shape) -> usize {
        match shape {
            egui::Shape::Rect(rect)
                if (138.0..=145.0).contains(&rect.rect.width())
                    && (20.0..=30.0).contains(&rect.rect.height())
                    && rect.stroke.width > 0.0 => 1,
            egui::Shape::Vec(shapes) => shapes.iter().map(count_cells).sum(),
            _ => 0,
        }
    }
    let mut diagram = Diagram::new();
    let id = diagram.add_table();
    TableEdit::AddColumn.apply(&mut diagram, id, "TEXT").unwrap();
    let table = &mut diagram.tables[0];
    table.is_lookup = true;
    table.specified_values = true;
    table.lookup_rows = vec![
        vec![Some("1".into()), Some("one".into())],
        vec![Some("2".into()), Some("two".into())],
    ];
    let (output, _) = details_frame(&egui::Context::default(), table, details_config(true), vec![]);
    let count: usize = output.shapes.iter().map(|shape| count_cells(&shape.shape)).sum();
    assert!(count >= 6, "Expected bordered headers and cells, found {count}.");
}

#[test]
fn identity_edit_is_undoable_preserves_existing_values_and_requires_integer() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let id = editor.diagram.add_table();
    let column = editor.diagram.tables[0].columns[0].id;
    editor.diagram.tables[0].is_lookup = true;
    editor.diagram.tables[0].specified_values = true;
    editor.diagram.tables[0].lookup_rows = vec![vec![Some("42".into())]];
    editor.diagram.tables[0].columns[0].nullable = true;
    editor.reset_history();
    TableEdit::SetIdentity { column, enabled: true }.apply(&mut editor.diagram, id, "TEXT").unwrap();
    editor.record_history(None);
    assert!(editor.diagram.tables[0].column_is_identity(&editor.diagram.tables[0].columns[0]));
    assert!(!editor.diagram.tables[0].columns[0].nullable);
    assert_eq!(editor.diagram.tables[0].lookup_rows[0][0].as_deref(), Some("42"));
    editor.undo();
    assert!(!editor.diagram.tables[0].column_is_identity(&editor.diagram.tables[0].columns[0]));
    assert!(editor.diagram.tables[0].columns[0].nullable);
    editor.redo();
    TableEdit::AddLookupRow.apply(&mut editor.diagram, id, "TEXT").unwrap();
    assert_eq!(editor.diagram.tables[0].lookup_rows[1][0], None);
    assert!(TableEdit::SetLookupValue { row: 0, column, value: None }
        .apply(&mut editor.diagram, id, "TEXT").is_err());
    let path = dir.path().join("identity.json");
    editor.save_diagram(&path).unwrap();
    let saved = crate::storage::load_diagram(&path).unwrap();
    assert!(saved.tables[0].column_is_identity(&saved.tables[0].columns[0]));
    TableEdit::SetIdentity { column, enabled: false }.apply(&mut editor.diagram, id, "TEXT").unwrap();
    assert_eq!(editor.diagram.tables[0].lookup_rows[0][0].as_deref(), Some("42"));
    let mut text = editor.diagram.tables[0].columns[0].clone();
    text.data_type = "TEXT".into();
    TableEdit::UpdateColumn(text).apply(&mut editor.diagram, id, "TEXT").unwrap();
    assert!(TableEdit::SetIdentity { column, enabled: true }.apply(&mut editor.diagram, id, "TEXT").is_err());
}

#[test]
fn specified_rows_follow_column_changes_and_keep_null_distinct_from_empty() {
    let mut diagram = Diagram::new();
    let table = diagram.add_table();
    TableEdit::SetLookup(true).apply(&mut diagram, table, "TEXT").unwrap();
    TableEdit::SetSpecifiedValues(true).apply(&mut diagram, table, "TEXT").unwrap();
    TableEdit::AddLookupRow.apply(&mut diagram, table, "TEXT").unwrap();
    let key = diagram.tables[0].columns[0].id;
    TableEdit::AddColumn.apply(&mut diagram, table, "TEXT").unwrap();
    let extra = diagram.tables[0].columns[1].id;
    assert_eq!(diagram.tables[0].lookup_rows, vec![vec![Some(String::new()), None]]);
    TableEdit::SetLookupValue { row: 0, column: extra, value: Some("value".into()) }
        .apply(&mut diagram, table, "TEXT").unwrap();
    TableEdit::RemoveColumn(key).apply(&mut diagram, table, "TEXT").unwrap();
    assert_eq!(diagram.tables[0].lookup_rows, vec![vec![Some("value".into())]]);
    let referenced = diagram.add_table();
    diagram.link_tables(table, referenced).unwrap();
    assert_eq!(diagram.tables[0].lookup_rows, vec![vec![Some("value".into()), None]]);
    diagram.validate().unwrap();
}

#[test]
fn table_type_dropdown_is_editable_undoable_and_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let id = editor.diagram.add_table();
    editor.click_table(id);
    editor.reset_history();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        let output = crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
            events, ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| editor.inspector(ui));
        });
        editor.record_history(None);
        output
    };
    let choose = |editor: &mut Editor, current: &str, choice: &str| {
        let pos = text_pos(&frame(editor, vec![]).shapes, current).unwrap();
        let click = |pos, pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(editor, vec![egui::Event::PointerMoved(pos), click(pos, true)]);
        frame(editor, vec![click(pos, false)]);
        let output = frame(editor, vec![]);
        let pos = text_pos(&output.shapes, choice).unwrap();
        frame(editor, vec![egui::Event::PointerMoved(pos), click(pos, true)]);
        frame(editor, vec![click(pos, false)]);
    };
    assert_eq!(editor.diagram.tables[0].kind(), TableKind::Standard);
    choose(&mut editor, "Standard", "Lookup");
    assert!(editor.diagram.tables[0].is_lookup);
    assert!(text_pos(&frame(&mut editor, vec![]).shapes, "Sync key").is_some());
    editor.undo();
    assert!(!editor.diagram.tables[0].is_lookup);
    editor.redo();
    assert!(editor.diagram.tables[0].is_lookup);
    let path = dir.path().join("lookup.json");
    editor.save_diagram(&path).unwrap();
    let saved = crate::storage::load_diagram(&path).unwrap();
    assert!(saved.tables[0].is_lookup);
    assert_eq!(saved.tables[0].kind(), TableKind::Lookup);

    let mut legacy = serde_json::to_value(&saved).unwrap();
    legacy["tables"][0].as_object_mut().unwrap().remove("is_lookup");
    let legacy: Diagram = serde_json::from_value(legacy).unwrap();
    assert!(!legacy.tables[0].is_lookup);
    assert!(serde_json::to_value(&legacy).unwrap()["tables"][0].get("is_lookup").is_none());
    choose(&mut editor, "Lookup", "Subtype");
    assert_eq!(editor.diagram.tables[0].kind(), TableKind::Subtype);
    assert!(text_pos(&frame(&mut editor, vec![]).shapes, "Sync key").is_none());
    choose(&mut editor, "Subtype", "Join");
    assert_eq!(editor.diagram.tables[0].kind(), TableKind::Join);
    choose(&mut editor, "Join", "Standard");
    assert_eq!(editor.diagram.tables[0].kind(), TableKind::Standard);
}

#[test]
fn table_kinds_are_exclusive_and_persisted() {
    let mut diagram = Diagram::new();
    let id = diagram.add_table();
    TableEdit::SetKind(TableKind::Lookup)
        .apply(&mut diagram, id, "TEXT")
        .unwrap();
    diagram.tables[0].sync_key = true;
    TableEdit::SetKind(TableKind::Subtype)
        .apply(&mut diagram, id, "TEXT")
        .unwrap();

    assert_eq!(diagram.tables[0].kind(), TableKind::Subtype);
    assert!(!diagram.tables[0].is_lookup);
    assert!(!diagram.tables[0].is_join);
    assert!(!diagram.tables[0].sync_key);

    let saved = serde_json::to_value(&diagram).unwrap();
    let restored: Diagram = serde_json::from_value(saved).unwrap();
    assert_eq!(restored.tables[0].kind(), TableKind::Subtype);

    let mut invalid = restored;
    invalid.tables[0].is_join = true;
    assert!(invalid.validate().unwrap_err().contains("more than one table kind"));
}

#[test]
fn sync_key_checkbox_only_appears_for_lookup_tables_and_is_undoable() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let id = editor.diagram.add_table();
    editor.diagram.tables[0].name = "Dbms".into();
    editor.diagram.tables[0].columns[0].name = "DbmsId".into();
    editor.click_table(id);
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        let output = crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
            events, ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| editor.inspector(ui));
        });
        editor.record_history(None);
        output
    };
    assert!(text_pos(&frame(&mut editor, vec![]).shapes, "Sync key").is_none());
    editor.diagram.tables[0].is_lookup = true;
    editor.reset_history();
    let pos = text_pos(&frame(&mut editor, vec![]).shapes, "Sync key").unwrap();
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(true)]);
    frame(&mut editor, vec![button(false)]);
    assert!(editor.diagram.tables[0].sync_key);
    assert_eq!(editor.diagram.tables[0].columns[0].name, "Dbms_Id");
    editor.undo();
    assert!(!editor.diagram.tables[0].sync_key);
    assert_eq!(editor.diagram.tables[0].columns[0].name, "DbmsId");
    editor.redo();
    assert!(editor.diagram.tables[0].sync_key);
    let path = dir.path().join("sync.json");
    editor.save_diagram(&path).unwrap();
    let saved = crate::storage::load_diagram(&path).unwrap();
    assert!(saved.tables[0].sync_key);
    assert_eq!(saved.tables[0].columns[0].name, "Dbms_Id");
    let mut legacy = serde_json::to_value(&saved).unwrap();
    legacy["tables"][0].as_object_mut().unwrap().remove("sync_key");
    let legacy: Diagram = serde_json::from_value(legacy).unwrap();
    assert!(!legacy.tables[0].sync_key);
    assert!(serde_json::to_value(&legacy).unwrap()["tables"][0].get("sync_key").is_none());
    TableEdit::SetLookup(false).apply(&mut editor.diagram, id, "TEXT").unwrap();
    assert!(!editor.diagram.tables[0].sync_key);
    assert_eq!(editor.diagram.tables[0].columns[0].name, "Dbms_Id");
    assert!(text_pos(&frame(&mut editor, vec![]).shapes, "Sync key").is_none());
}

#[test]
fn sync_key_renames_only_matching_foreign_key_columns() {
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let matching = diagram.add_table();
    let custom = diagram.add_table();
    diagram.tables[0].name = "Dbms".into();
    diagram.tables[0].is_lookup = true;
    diagram.tables[0].columns[0].name = "DbmsId".into();
    diagram.link_tables(matching, parent).unwrap();
    diagram.link_tables(custom, parent).unwrap();
    let custom_fk = diagram.relationships[1].from_column;
    diagram.tables[2].columns.iter_mut().find(|column| column.id == custom_fk).unwrap().name = "custom_ref".into();
    let links = diagram.relationships.clone();
    TableEdit::SetSyncKey(true).apply(&mut diagram, parent, "TEXT").unwrap();
    assert_eq!(diagram.tables[0].columns[0].name, "Dbms_Id");
    assert!(diagram.tables[1].columns.iter().any(|column| column.name == "Dbms_Id"));
    assert!(diagram.tables[2].columns.iter().any(|column| column.name == "custom_ref"));
    assert!(diagram.relationships == links);
    TableEdit::Rename("Database".into()).apply(&mut diagram, parent, "TEXT").unwrap();
    assert_eq!(diagram.tables[0].columns[0].name, "Database_Id");
    assert!(diagram.tables[1].columns.iter().any(|column| column.name == "Database_Id"));
    assert!(diagram.tables[2].columns.iter().any(|column| column.name == "custom_ref"));
    assert!(diagram.relationships == links);
    diagram.validate().unwrap();
}

#[test]
fn sync_key_rejects_conflicts_and_protects_the_primary_key() {
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    diagram.tables[0].name = "Dbms".into();
    diagram.tables[0].is_lookup = true;
    diagram.tables[0].columns[0].name = "DbmsId".into();
    diagram.link_tables(child, parent).unwrap();
    let duplicate = diagram.id();
    let mut column = diagram.tables[1].columns[0].clone();
    column.id = duplicate;
    column.name = "Dbms_Id".into();
    column.primary_key = false;
    diagram.tables[1].columns.push(column);
    let before = serde_json::to_string(&diagram).unwrap();
    assert!(TableEdit::SetSyncKey(true).apply(&mut diagram, parent, "TEXT").is_err());
    assert_eq!(serde_json::to_string(&diagram).unwrap(), before);
    diagram.tables[1].columns.retain(|column| column.id != duplicate);
    TableEdit::SetSyncKey(true).apply(&mut diagram, parent, "TEXT").unwrap();
    let key = diagram.tables[0].columns[0].clone();
    let mut edited = key.clone();
    edited.name = "custom".into();
    assert!(TableEdit::UpdateColumn(edited).apply(&mut diagram, parent, "TEXT").is_err());
    assert!(TableEdit::RemoveColumn(key.id).apply(&mut diagram, parent, "TEXT").is_err());
    let mut another_key = diagram.tables[1].columns[0].clone();
    another_key.id = diagram.id();
    another_key.name = "Database_Id".into();
    another_key.primary_key = false;
    diagram.tables[1].columns.push(another_key);
    let before = serde_json::to_string(&diagram).unwrap();
    assert!(TableEdit::Rename("Database".into()).apply(&mut diagram, parent, "TEXT").is_err());
    assert_eq!(serde_json::to_string(&diagram).unwrap(), before);
    TableEdit::SetSyncKey(false).apply(&mut diagram, parent, "TEXT").unwrap();
    assert!(!diagram.tables[0].sync_key);
    assert_eq!(diagram.tables[0].columns[0].name, "Dbms_Id");
}

#[test]
fn sync_key_requires_a_lookup_table_with_one_primary_key() {
    let mut diagram = Diagram::new();
    let id = diagram.add_table();
    assert!(TableEdit::SetSyncKey(true).apply(&mut diagram, id, "TEXT").is_err());
    diagram.tables[0].is_lookup = true;
    diagram.tables[0].columns[0].primary_key = false;
    assert!(TableEdit::SetSyncKey(true).apply(&mut diagram, id, "TEXT").is_err());
    diagram.tables[0].columns[0].primary_key = true;
    let mut extra = diagram.tables[0].columns[0].clone();
    extra.id = diagram.id();
    diagram.tables[0].columns.push(extra);
    assert!(TableEdit::SetSyncKey(true).apply(&mut diagram, id, "TEXT").is_err());
    assert!(!diagram.tables[0].sync_key);
}

#[test]
fn native_table_inspector_lists_imported_indexes_and_expands_their_properties() {
    use crate::ddl::metadata::{IndexDefinition, TableDefinition};
    use crate::diagram::models::Dbms;
    let mut diagram = Diagram::new();
    diagram.add_table();
    let table = &mut diagram.tables[0];
    table.columns[0].name = "Id".into();
    table.columns[0].data_type = "int".into();
    table.native = Some(TableDefinition {
        original_columns: table.columns.clone(),
        indexes: vec![IndexDefinition {
            name: "IX_Example".into(), kind: "NONCLUSTERED".into(), unique: true,
            columns: vec![("Id".into(), true)], included: vec!["Id".into()],
            filter: Some("[Id] > 0".into()), disabled: true, ..Default::default()
        }, IndexDefinition {
            name: "IX_Columnstore".into(), kind: "CLUSTERED COLUMNSTORE".into(), ..Default::default()
        }],
        unsupported: vec!["CLUSTERED COLUMNSTORE index 'IX_Columnstore' cannot be scripted yet".into()],
        ..Default::default()
    });
    let config = TableDetailsConfig {
        types: TypeRules::Native(Some(crate::system(Dbms::SqlServer))), ..details_config(false)
    };
    let ctx = egui::Context::default();
    ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
    let (output, edits) = details_frame(&ctx, table, config, vec![]);
    assert!(edits.is_empty());
    assert!(text_pos(&output.shapes, "Indexes (2)").is_some());
    assert!(text_pos(&output.shapes, "IX_Columnstore - CLUSTERED COLUMNSTORE").is_some());
    let pos = text_pos(&output.shapes, "IX_Example - Unique / NONCLUSTERED (disabled)").unwrap();
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    details_frame(&ctx, table, config, vec![egui::Event::PointerMoved(pos), button(true)]);
    details_frame(&ctx, table, config, vec![button(false)]);
    let (output, edits) = details_frame(&ctx, table, config, vec![]);
    assert!(edits.is_empty());
    for label in ["Columns: Id DESC", "Included: Id", "[Id] > 0"] {
        assert!(text_pos(&output.shapes, label).is_some(), "Missing {label}");
    }
    let (output, _) = details_frame(&egui::Context::default(), table, details_config(false), vec![]);
    assert!(text_pos(&output.shapes, "Indexes (2)").is_none(),
        "Native indexes must not appear in logical details");
}

#[test]
fn column_names_fit_and_short_logical_types_do_not_reserve_excess_width() {
    let mut diagram = Diagram::new();
    diagram.add_table();
    diagram.tables[0].columns[0].name = "DatabaseLogID".into();
    let mut other = diagram.tables[0].columns[0].clone();
    other.id = diagram.id();
    other.name = "DatabaseUser".into();
    other.data_type = "DATETIME".into();
    diagram.tables[0].columns.push(other);
    let (output, _) = details_frame(&egui::Context::default(),
        &diagram.tables[0], details_config(true), vec![]);
    for name in ["DatabaseLogID", "DatabaseUser"] {
        let text = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == name => Some((shape.clip_rect, text)),
            _ => None,
        }).expect("column name rendered");
        assert!(text.0.contains_rect(Rect::from_min_size(text.1.pos, text.1.galley.size())),
            "{name} must not be clipped");
    }
    let type_heading = text_pos(&output.shapes, "Logical type").unwrap();
    let length_heading = text_pos(&output.shapes, "Length").unwrap();
    assert!(length_heading.x - type_heading.x < 160.0,
        "Short logical types should use a compact column");
}

#[test]
fn narrow_column_grid_scrollbar_does_not_cover_last_row() {
    let mut diagram = Diagram::new();
    diagram.add_table();
    let id = diagram.id();
    let mut column = diagram.tables[0].columns[0].clone();
    column.id = id;
    column.name = "LastColumn".into();
    column.data_type = "TEXT".into();
    diagram.tables[0].columns.push(column);
    diagram.tables[0].columns[0].name = "A_very_long_column_name_that_requires_horizontal_scrolling".into();
    let measure = |width: f32| {
        let ctx = egui::Context::default();
        ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
        let mut positions = None;
        for _ in 0..4 {
            let output = crate::editor::test_frame(&ctx, egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 800.0))),
                ..Default::default()
            }, |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    TableDetails {
                        table: &diagram.tables[0], tables: &diagram.tables,
                        relationships: &[], config: details_config(true),
                    }.show(ui);
                });
            });
            positions = text_pos(&output.shapes, "LastColumn")
                .zip(text_pos(&output.shapes, "+ Add column"));
        }
        let (row, add) = positions.expect("last column and add button are visible");
        add.y - row.y
    };
    let wide_gap = measure(1300.0);
    let narrow_gap = measure(350.0);
    assert!(narrow_gap >= wide_gap + 5.0,
        "horizontal scrollbar should have its own space: wide {wide_gap}, narrow {narrow_gap}");
}

#[test]
fn table_trash_icon_requests_deletion_without_a_text_button() {
    let mut diagram = Diagram::new();
    diagram.add_table();
    let ctx = egui::Context::default();
    let table = &diagram.tables[0];
    let config = details_config(true);
    let (output, _) = details_frame(&ctx, table, config, vec![]);
    assert!(text_pos(&output.shapes, "Delete table").is_none());
    let pos = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Path(path) if path.points.len() == 4 && !path.closed =>
            Some(Rect::from_points(&path.points).center()),
        _ => None,
    }).expect("trash icon outline");
    let name_pos = text_pos(&output.shapes, &table.name).expect("table name");
    assert!(pos.x > name_pos.x, "Trash icon must follow the table name");
    assert!((pos.y - name_pos.y).abs() < 5.0, "Trash icon must share the name row");
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    details_frame(&ctx, table, config, vec![egui::Event::PointerMoved(pos), button(true)]);
    let (_, edits) = details_frame(&ctx, table, config, vec![button(false)]);
    assert!(edits.iter().any(|edit| matches!(edit, TableEdit::DeleteTable)));
}

#[test]
fn compact_trash_button_preserves_click_action() {
    use er_diagrams::test_support::editor::table_details::trash_button::trash_button;
    let ctx = egui::Context::default();
    let mut rect = Rect::NOTHING;
    let mut clicked = false;
    let mut frame = |events| {
        crate::editor::test_frame(&ctx, egui::RawInput { events, ..Default::default() }, |root| {
            egui::CentralPanel::default().show(root, |ui| {
                let response = trash_button(ui, "Remove column Example");
                rect = response.rect;
                clicked = response.clicked();
            });
        });
        (rect, clicked)
    };
    let (rect, _) = frame(vec![]);
    assert!(rect.width() <= 24.0, "Icon button should stay compact: {rect:?}");
    let pos = rect.center();
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(vec![egui::Event::PointerMoved(pos), button(true)]);
    assert!(frame(vec![button(false)]).1);
}

#[test]
fn logical_details_ignore_database_alias_metadata_and_explain_logical_types() {
    use crate::ddl::metadata::{ColumnDefinition, TableDefinition};
    let mut diagram = Diagram::new();
    diagram.add_table();
    let table = &mut diagram.tables[0];
    table.columns[0].data_type = "TEXT".into();
    table.columns[0].length = Some(50);
    table.native = Some(TableDefinition {
        original_columns: table.columns.clone(),
        columns: [(table.columns[0].name.clone(), ColumnDefinition {
            alias_base_type: Some("nvarchar(50)".into()),
            alias_length: Some(999),
            ..Default::default()
        })].into(),
        ..Default::default()
    });
    let ctx = egui::Context::default();
    ctx.style_mut_of(ctx.theme(), |style| style.interaction.tooltip_delay = 0.0);
    let config = details_config(false);
    let (output, _) = details_frame(&ctx, table, config, vec![]);
    let position = text_pos(&output.shapes, "TEXT").unwrap();
    assert!(text_pos(&output.shapes, "Logical type").is_some());
    assert!(text_pos(&output.shapes, "50").is_some());
    assert!(text_pos(&output.shapes, "999").is_none());
    let mut output = output;
    for _ in 0..4 {
        output = details_frame(&ctx, table, config, vec![egui::Event::PointerMoved(position)]).0;
    }
    assert!(text_pos(&output.shapes, logical_types::description("TEXT")).is_some());
    assert!(text_pos(&output.shapes, "nvarchar(50)").is_none());
    assert!(logical_types::validate_definition("[dbo].[Name]", None).is_err());
    assert!(logical_types::validate_definition("nvarchar(50)", None).is_err());
    assert!(logical_types::validate_definition("TEXT", Some(50)).is_ok());
    assert!(logical_types::validate_definition("DECIMAL(18,2)", None).is_ok());
}

#[test]
fn native_alias_tooltip_explains_declared_and_underlying_types() {
    use crate::ddl::metadata::{ColumnDefinition, TableDefinition};
    let mut diagram = Diagram::new();
    diagram.add_table();
    let table = &mut diagram.tables[0];
    table.columns[0].data_type = "[dbo].[Name]".into();
    table.native = Some(TableDefinition {
        original_columns: table.columns.clone(),
        columns: [(table.columns[0].name.clone(), ColumnDefinition {
            alias_base_type: Some("nvarchar(50)".into()),
            alias_length: Some(50), ..Default::default()
        })].into(), ..Default::default()
    });
    let ctx = egui::Context::default();
    ctx.style_mut_of(ctx.theme(), |style| style.interaction.tooltip_delay = 0.0);
    let config = TableDetailsConfig { types: TypeRules::Native(Some(crate::system(crate::diagram::models::Dbms::SqlServer))), ..details_config(false) };
    let (mut output, _) = details_frame(&ctx, table, config, vec![]);
    let position = text_pos(&output.shapes, "dbo.Name").unwrap();
    for _ in 0..4 {
        output = details_frame(&ctx, table, config, vec![egui::Event::PointerMoved(position)]).0;
    }
    let tooltip = "Alias type: dbo.Name\nUnderlying type: nvarchar(50)\nThe length is inherited from the alias definition, not set on this column.";
    assert!(text_pos(&output.shapes, tooltip).is_some());
}

#[test]
fn native_alias_presentation_never_edits_metadata_and_respects_quoting_policy() {
    use crate::ddl::identifier_quoting::IdentifierQuoting;
    use crate::ddl::metadata::{ColumnDefinition, TableDefinition, alias_column_metadata};
    let mut diagram = Diagram::new();
    diagram.add_table();
    let table = &mut diagram.tables[0];
    table.columns[0].data_type = "[dbo].[Name]".into();
    table.native = Some(TableDefinition {
        original_columns: table.columns.clone(),
        columns: [(table.columns[0].name.clone(), ColumnDefinition {
            alias_base_type: Some("nvarchar(50)".into()),
            alias_length: Some(50), ..Default::default()
        })].into(), ..Default::default()
    });
    for editable in [false, true] {
        for (quoting, expected) in [(IdentifierQuoting::WhenNeeded, "dbo.Name"),
            (IdentifierQuoting::Always, "[dbo].[Name]")] {
            let config = TableDetailsConfig { types: TypeRules::Native(Some(crate::system(crate::diagram::models::Dbms::SqlServer))),
                identifier_quoting: quoting, ..details_config(editable) };
            let (output, edits) = details_frame(&egui::Context::default(), table, config, vec![]);
            assert!(edits.is_empty());
            assert!(text_pos(&output.shapes, expected).is_some(), "{expected}");
            assert!(text_pos(&output.shapes, "50").is_some());
            assert!(alias_column_metadata(table, &table.columns[0]).is_some());
            assert_eq!(table.columns[0].data_type, "[dbo].[Name]");
        }
    }
    table.columns[0].data_type = "[ schema 2].[Select]".into();
    let config = TableDetailsConfig { types: TypeRules::Native(None), ..details_config(false) };
    let (output, edits) = details_frame(&egui::Context::default(), table, config, vec![]);
    assert!(edits.is_empty());
    assert!(text_pos(&output.shapes, "[ schema 2].[Select]").is_some());
}

#[test]
fn shared_details_returns_edits_without_mutating_the_table() {
    let mut diagram = Diagram::new();
    let id = diagram.add_table();
    diagram.tables[0].columns[0].name = "UniqueColumn".into();
    let table = diagram.tables[0].clone();
    let ctx = egui::Context::default();
    let config = details_config(true);
    let (output, edits) = details_frame(&ctx, &table, config, vec![]);
    assert!(edits.is_empty());
    let pos = text_pos(&output.shapes, "UniqueColumn").unwrap();
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    details_frame(&ctx, &table, config, vec![egui::Event::PointerMoved(pos), button(true)]);
    details_frame(&ctx, &table, config, vec![button(false)]);
    let (_, edits) = details_frame(&ctx, &table, config, vec![egui::Event::Text("x".into())]);
    assert!(edits.iter().any(|edit| matches!(edit, TableEdit::UpdateColumn(_))));
    assert!(diagram.tables[0] == table);
    for edit in edits { edit.apply(&mut diagram, id, "TEXT").unwrap(); }
    assert!(diagram.tables[0].columns[0].name.contains('x'));
}

#[test]
fn read_only_details_never_returns_edits_or_exposes_mutation_controls() {
    let mut diagram = Diagram::new();
    diagram.add_table();
    let table = &diagram.tables[0];
    let ctx = egui::Context::default();
    for types in [TypeRules::Logical(logical_types::TYPES), TypeRules::Native(Some(crate::system(crate::diagram::models::Dbms::SqlServer)))] {
        let config = TableDetailsConfig { types, ..details_config(false) };
        let (output, edits) = details_frame(&ctx, table, config, vec![egui::Event::Text("changed".into())]);
        assert!(edits.is_empty());
        for label in ["Remove", "Delete table", "+ Add column", "+ Add relationship", "Custom type:"] {
            assert!(text_pos(&output.shapes, label).is_none(), "{label}");
        }
        for label in ["Column name", "Length", "Allow nulls", "Keys"] {
            assert!(text_pos(&output.shapes, label).is_some(), "{label}");
        }
    }
}

#[test]
fn table_identity_scopes_keyboard_focus_even_when_column_ids_are_identical() {
    let mut diagram = Diagram::new();
    diagram.add_table();
    diagram.tables[0].columns[0].name = "FirstColumn".into();
    let table = &diagram.tables[0];
    let ctx = egui::Context::default();
    let first = details_config(true);
    let (output, _) = details_frame(&ctx, table, first, vec![]);
    let pos = text_pos(&output.shapes, "FirstColumn").unwrap();
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    details_frame(&ctx, table, first, vec![egui::Event::PointerMoved(pos), button(true)]);
    details_frame(&ctx, table, first, vec![button(false)]);
    let second = TableDetailsConfig { id: egui::Id::unique(("physical", 0, 1)), ..first };
    let (_, edits) = details_frame(&ctx, table, second, vec![egui::Event::Text("wrong model".into())]);
    assert!(edits.is_empty());
}

#[test]
fn displaying_invalid_lengths_does_not_silently_change_model_data() {
    let mut diagram = Diagram::new();
    diagram.add_table();
    diagram.tables[0].columns[0].length = Some(42);
    let (_, edits) = details_frame(&egui::Context::default(), &diagram.tables[0], details_config(true), vec![]);
    assert!(edits.is_empty());
    assert_eq!(diagram.tables[0].columns[0].length, Some(42));
}

#[test]
fn native_type_dropdown_prioritizes_matching_logical_type_and_preserves_length() {
    let mut diagram = Diagram::new();
    let table_id = diagram.add_table();
    let column = &mut diagram.tables[0].columns[0];
    column.name = "TypeTest".into();
    column.primary_key = false;
    column.data_type = "nvarchar(max)".into();
    let mut logical = diagram.tables[0].clone();
    logical.columns[0].data_type = "TEXT".into();
    let config = TableDetailsConfig {
        types: TypeRules::Native(Some(crate::system(crate::diagram::models::Dbms::SqlServer))),
        logical_table: Some(&logical),
        ..details_config(true)
    };
    let ctx = egui::Context::default();
    let frame = |diagram: &mut Diagram, events| {
        let (output, edits) = details_frame(&ctx, &diagram.tables[0], config, events);
        for edit in edits {
            edit.apply(diagram, table_id, "nvarchar(max)").unwrap();
        }
        output
    };
    frame(&mut diagram, vec![]);
    let output = frame(&mut diagram, vec![]);
    let heading = text_pos(&output.shapes, "Native type").unwrap();
    let row = text_pos(&output.shapes, "TypeTest").unwrap();
    let pos = Pos2::new(heading.x + 76.0, row.y);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut diagram, vec![egui::Event::PointerMoved(pos), button(pos, true)]);
    frame(&mut diagram, vec![button(pos, false)]);
    let output = frame(&mut diagram, vec![]);
    let compatible = text_pos(&output.shapes, "Compatible with logical type").unwrap();
    let char_type = text_pos(&output.shapes, "char").unwrap();
    let nchar = text_pos(&output.shapes, "nchar").unwrap();
    let ntext = text_pos(&output.shapes, "ntext").unwrap();
    let nvarchar = output.shapes.iter().rev()
        .find_map(|shape| text_pos(std::slice::from_ref(shape), "nvarchar")).unwrap();
    let text = text_pos(&output.shapes, "text").unwrap();
    let varchar = text_pos(&output.shapes, "varchar").unwrap();
    let other = text_pos(&output.shapes, "Other native types").unwrap();
    let integer = text_pos(&output.shapes, "bigint").unwrap();
    assert!(compatible.y < char_type.y && char_type.y < nchar.y && nchar.y < ntext.y
        && ntext.y < nvarchar.y && nvarchar.y < text.y && text.y < varchar.y
        && varchar.y < other.y && other.y < integer.y);
    let heading_right = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text == "Compatible with logical type" =>
            Some(text.pos.x + text.galley.size().x),
        _ => None,
    }).unwrap();
    let scrollbar_right = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Rect(rect) if rect.rect.width() < 2.0 && rect.rect.height() >= 150.0
            && rect.rect.left() > heading_right && rect.rect.y_range().contains(compatible.y) =>
            Some(rect.rect.right()),
        _ => None,
    }).unwrap();
    assert!(heading_right + ctx.style_of(ctx.theme()).spacing.scroll.bar_width <= scrollbar_right);
    frame(&mut diagram, vec![egui::Event::PointerMoved(varchar), button(varchar, true)]);
    frame(&mut diagram, vec![button(varchar, false)]);
    assert_eq!(diagram.tables[0].columns[0].data_type, "varchar(max)");
    let output = frame(&mut diagram, vec![]);
    let type_pos = text_pos(&output.shapes, "varchar").unwrap();
    frame(&mut diagram, vec![egui::Event::PointerMoved(type_pos), button(type_pos, true)]);
    frame(&mut diagram, vec![button(type_pos, false)]);
    frame(&mut diagram, vec![
        egui::Event::Key {
            key: egui::Key::A, physical_key: None, pressed: true, repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        },
        egui::Event::Text("dbo.CustomType".into()),
    ]);
    assert_eq!(diagram.tables[0].columns[0].data_type, "dbo.CustomType");
}

#[test]
fn native_type_dropdown_is_ungrouped_without_matching_column_lineage() {
    let mut diagram = Diagram::new();
    diagram.add_table();
    let column = &mut diagram.tables[0].columns[0];
    column.name = "TypeTest".into();
    column.data_type = "nvarchar(max)".into();
    let mut logical = diagram.tables[0].clone();
    logical.columns[0].data_type = "TEXT".into();
    logical.columns[0].name = "DifferentName".into();
    let mut different_id = logical.clone();
    different_id.columns[0].name = "TypeTest".into();
    different_id.columns[0].id += 1000;
    for logical_table in [None, Some(&logical), Some(&different_id)] {
        let config = TableDetailsConfig {
            types: TypeRules::Native(Some(crate::system(crate::diagram::models::Dbms::SqlServer))),
            logical_table,
            ..details_config(true)
        };
        let ctx = egui::Context::default();
        details_frame(&ctx, &diagram.tables[0], config, vec![]);
        let (output, _) = details_frame(&ctx, &diagram.tables[0], config, vec![]);
        let heading = text_pos(&output.shapes, "Native type").unwrap();
        let row = text_pos(&output.shapes, "TypeTest").unwrap();
        let pos = Pos2::new(heading.x + 76.0, row.y);
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        details_frame(&ctx, &diagram.tables[0], config, vec![egui::Event::PointerMoved(pos), button(true)]);
        details_frame(&ctx, &diagram.tables[0], config, vec![button(false)]);
        let (output, _) = details_frame(&ctx, &diagram.tables[0], config, vec![]);
        assert!(text_pos(&output.shapes, "bigint").unwrap().y < text_pos(&output.shapes, "char").unwrap().y);
        assert!(text_pos(&output.shapes, "Compatible with logical type").is_none());
        assert!(text_pos(&output.shapes, "Other native types").is_none());
    }
}

#[test]
fn physical_inspector_only_matches_logical_tables_with_same_id_and_identity() {
    let mut editor = Editor::new(Err("no settings".into()));
    let table = editor.diagram.add_table();
    editor.diagram.tables[0].columns[0].name = "TypeTest".into();
    editor.diagram.tables[0].columns[0].data_type = "nvarchar(max)".into();
    editor.native_types = true;
    editor.physical_dbms = Some(crate::diagram::models::Dbms::SqlServer);
    editor.selected = Some(table);
    let mut logical = editor.diagram.tables[0].clone();
    logical.columns[0].data_type = "TEXT".into();
    for mismatch in ["none", "id", "name", "schema"] {
        let mut candidate = logical.clone();
        match mismatch {
            "id" => candidate.id += 1000,
            "name" => candidate.name.push_str("_other"),
            "schema" => candidate.schema_name = Some("other".into()),
            _ => {}
        }
        editor.physical_logical_tables = vec![candidate];
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1500.0, 1000.0))),
            events, ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| editor.inspector(ui));
        });
        frame(&mut editor, vec![]);
        let output = frame(&mut editor, vec![]);
        let heading = text_pos(&output.shapes, "Native type").unwrap();
        let row = text_pos(&output.shapes, "TypeTest").unwrap();
        let pos = Pos2::new(heading.x + 76.0, row.y);
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(&mut editor, vec![button(false)]);
        let output = frame(&mut editor, vec![]);
        assert!(text_pos(&output.shapes, "char").is_some());
        assert_eq!(text_pos(&output.shapes, "Compatible with logical type").is_some(), mismatch == "none", "{mismatch}");
    }
}

#[test]
fn native_type_catalogs_cover_all_databases_and_logical_categories() {
    use crate::diagram::models::Dbms;
    use er_diagrams::test_support::editor::table_details::native_types::compatible;
    for dbms in [Dbms::SqlServer, Dbms::PostgreSql, Dbms::MySql, Dbms::MariaDb,
        Dbms::Sqlite, Dbms::Turso, Dbms::LibSql, Dbms::TursoRemote, Dbms::DuckDb,
        Dbms::Access, Dbms::Firebird, Dbms::ClickHouse, Dbms::GlueSql, Dbms::SurrealDb]
    {
        let choices = crate::system(dbms).native_type_choices();
        assert!(!choices.is_empty(), "{dbms:?}");
        for logical in ["TEXT", "INTEGER", "DECIMAL(18,2)", "REAL", "BOOLEAN",
            "DATE", "TIME", "DATETIME", "BINARY", "UUID"]
        {
            assert!(choices.iter().any(|(_, category)| compatible(Some(logical), category)),
                "{dbms:?} has no choice for {logical}");
        }
        assert!(choices.iter().all(|(_, category)| !compatible(None, category)));
    }
    let sqlite = crate::system(Dbms::Sqlite).native_type_choices();
    for dbms in [Dbms::Turso, Dbms::LibSql, Dbms::TursoRemote] {
        assert_eq!(crate::system(dbms).native_type_choices(), sqlite, "{dbms:?}");
    }
    assert_eq!(crate::system(Dbms::MySql).native_type_choices(), crate::system(Dbms::MariaDb).native_type_choices());
}

#[test]
fn column_errors_are_below_the_grid_and_wrap_to_the_available_width() {
    let mut diagram = Diagram::new();
    diagram.add_table();
    let table = &mut diagram.tables[0];
    table.columns[0].name = "FirstColumn".into();
    table.columns[0].primary_key = false;
    table.columns[0].data_type = "nvarchar".into();
    let mut second = table.columns[0].clone();
    second.id += 1000;
    second.name = "SecondColumn".into();
    table.columns.push(second);
    let config = TableDetailsConfig {
        types: TypeRules::Native(Some(crate::system(crate::diagram::models::Dbms::SqlServer))),
        ..details_config(true)
    };

    for width in [430.0, 900.0] {
        let ctx = egui::Context::default();
        let frame = || crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 1000.0))),
            ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| {
                TableDetails { table, tables: std::slice::from_ref(table), relationships: &[], config }.show(ui);
            });
        });
        frame();
        let output = frame();
        let errors: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text.contains("Specify an explicit length") => Some(text),
            _ => None,
        }).collect();
        assert_eq!(errors.len(), 2);
        assert!(errors[0].galley.job.text.starts_with("FirstColumn:"));
        assert!(errors[1].galley.job.text.starts_with("SecondColumn:"));
        let last_column = text_pos(&output.shapes, "SecondColumn").unwrap();
        assert!(errors[0].pos.y > last_column.y);
        assert!(errors.iter().all(|text| text.pos.x + text.galley.size().x <= width));
        if width == 430.0 {
            assert!(errors.iter().all(|text| text.galley.rows.len() > 1));
        }
    }
}

#[test]
fn sql_server_blank_length_keeps_focus_when_becoming_valid() {
    let mut diagram = Diagram::new();
    let table_id = diagram.add_table();
    let column = &mut diagram.tables[0].columns[0];
    column.name = "LengthTest".into();
    column.primary_key = false;
    column.data_type = "nvarchar".into();
    column.length = None;
    let config = TableDetailsConfig {
        types: TypeRules::Native(Some(crate::system(crate::diagram::models::Dbms::SqlServer))),
        ..details_config(true)
    };
    let ctx = egui::Context::default();
    let frame = |diagram: &mut Diagram, events| {
        let (output, edits) = details_frame(&ctx, &diagram.tables[0], config, events);
        for edit in edits {
            edit.apply(diagram, table_id, "nvarchar(max)").unwrap();
        }
        output
    };
    frame(&mut diagram, vec![]);
    let output = frame(&mut diagram, vec![]);
    let header = text_pos(&output.shapes, "Length").unwrap();
    let row = text_pos(&output.shapes, "LengthTest").unwrap();
    let pos = Pos2::new(header.x, row.y);
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut diagram, vec![egui::Event::PointerMoved(pos), button(true)]);
    frame(&mut diagram, vec![button(false)]);
    frame(&mut diagram, vec![egui::Event::Text("5".into())]);
    frame(&mut diagram, vec![egui::Event::Text("0".into())]);
    assert_eq!(diagram.tables[0].columns[0].data_type, "nvarchar(50)");
    assert_eq!(diagram.tables[0].columns[0].length, None);
    let select_all = || egui::Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    };
    frame(&mut diagram, vec![select_all(), egui::Event::Text("m".into())]);
    assert_eq!(diagram.tables[0].columns[0].data_type, "nvarchar(m)");
    assert!(crate::ddl::column_type_error(&diagram.tables[0].columns[0], crate::system(crate::diagram::models::Dbms::SqlServer)).is_some());
    frame(&mut diagram, vec![egui::Event::Text("a".into())]);
    frame(&mut diagram, vec![egui::Event::Text("x".into())]);
    assert_eq!(diagram.tables[0].columns[0].data_type, "nvarchar(max)");
    assert!(crate::ddl::column_type_error(&diagram.tables[0].columns[0], crate::system(crate::diagram::models::Dbms::SqlServer)).is_none());
    frame(&mut diagram, vec![select_all(), egui::Event::Text("5".into())]);
    frame(&mut diagram, vec![egui::Event::Text("0".into())]);
    assert_eq!(diagram.tables[0].columns[0].data_type, "nvarchar(50)");
}

#[test]
fn sql_server_numeric_length_can_be_changed_to_max() {
    for (data_type, length) in [("nvarchar", Some(50)), ("nvarchar(50)", None)] {
        let mut diagram = Diagram::new();
        let table_id = diagram.add_table();
        let column = &mut diagram.tables[0].columns[0];
        column.name = "LengthTest".into();
        column.primary_key = false;
        column.data_type = data_type.into();
        column.length = length;
        let config = TableDetailsConfig {
            types: TypeRules::Native(Some(crate::system(crate::diagram::models::Dbms::SqlServer))),
            ..details_config(true)
        };
        let ctx = egui::Context::default();
        let frame = |diagram: &mut Diagram, events| {
            let (output, edits) = details_frame(&ctx, &diagram.tables[0], config, events);
            for edit in edits {
                edit.apply(diagram, table_id, "nvarchar(max)").unwrap();
            }
            output
        };
        frame(&mut diagram, vec![]);
        let output = frame(&mut diagram, vec![]);
        let pos = text_pos(&output.shapes, "50").unwrap();
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut diagram, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(&mut diagram, vec![button(false)]);
        frame(&mut diagram, vec![
            egui::Event::Key {
                key: egui::Key::A, physical_key: None, pressed: true, repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            },
            egui::Event::Text("m".into()),
        ]);
        frame(&mut diagram, vec![egui::Event::Text("a".into())]);
        frame(&mut diagram, vec![egui::Event::Text("x".into())]);
        assert_eq!(diagram.tables[0].columns[0].data_type, "nvarchar(max)");
        assert_eq!(diagram.tables[0].columns[0].length, None);
    }
}

#[test]
fn logical_length_editor_reports_invalid_text_without_applying_it() {
    let mut diagram = Diagram::new();
    let table_id = diagram.add_table();
    let column = &mut diagram.tables[0].columns[0];
    column.name = "LengthTest".into();
    column.data_type = "TEXT".into();
    column.length = Some(12);
    let ctx = egui::Context::default();
    let frame = |diagram: &mut Diagram, events| {
        let (output, edits) = details_frame(&ctx, &diagram.tables[0], details_config(true), events);
        for edit in edits {
            edit.apply(diagram, table_id, "TEXT").unwrap();
        }
        output
    };
    frame(&mut diagram, vec![]);
    let output = frame(&mut diagram, vec![]);
    let pos = text_pos(&output.shapes, "12").unwrap();
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    let select_all = || egui::Event::Key {
        key: egui::Key::A, physical_key: None, pressed: true, repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    };
    frame(&mut diagram, vec![egui::Event::PointerMoved(pos), button(true)]);
    frame(&mut diagram, vec![button(false)]);
    frame(&mut diagram, vec![select_all(), egui::Event::Text("bad".into())]);
    let output = frame(&mut diagram, vec![]);
    assert_eq!(diagram.tables[0].columns[0].length, Some(12));
    assert!(text_pos(&output.shapes, "bad").is_some());
    assert!(text_pos(&output.shapes, "LengthTest: Enter a non-negative whole number. This value has not been applied.").is_some());
    frame(&mut diagram, vec![select_all(), egui::Event::Text("50".into())]);
    assert_eq!(diagram.tables[0].columns[0].length, Some(50));
}

#[test]
fn native_length_fields_share_a_background_color() {
    let mut diagram = Diagram::new();
    diagram.add_table();
    let table = &mut diagram.tables[0];
    table.columns[0].name = "IntegerColumn".into();
    table.columns[0].data_type = "int".into();
    table.columns[0].length = None;
    let mut max = table.columns[0].clone();
    max.id += 1000;
    max.name = "MaxColumn".into();
    max.primary_key = false;
    max.data_type = "nvarchar(max)".into();
    let mut sized = max.clone();
    sized.id += 1;
    sized.name = "SizedColumn".into();
    sized.data_type = "nvarchar".into();
    sized.length = Some(50);
    table.columns.extend([max, sized]);
    let config = TableDetailsConfig {
        types: TypeRules::Native(Some(crate::system(crate::diagram::models::Dbms::SqlServer))),
        ..details_config(true)
    };
    for visuals in [egui::Visuals::light(), egui::Visuals::dark()] {
        let ctx = egui::Context::default();
        ctx.set_visuals(visuals);
        details_frame(&ctx, table, config, vec![]);
        let (output, _) = details_frame(&ctx, table, config, vec![]);
        let x = text_pos(&output.shapes, "Length").unwrap().x;
        let fields: Vec<_> = ["IntegerColumn", "MaxColumn", "SizedColumn"].iter().map(|name| {
            let pos = Pos2::new(x, text_pos(&output.shapes, name).unwrap().y);
            output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect)
                    if rect.rect.contains(pos)
                        && (25.0..=100.0).contains(&rect.rect.width())
                        && (10.0..=50.0).contains(&rect.rect.height())
                        && rect.fill != egui::Color32::TRANSPARENT => Some((rect.fill, rect.rect.width())),
                _ => None,
            }).last().expect("length control background")
        }).collect();
        assert_eq!(fields[0], fields[1]);
        assert_eq!(fields[1], fields[2]);
        assert_eq!(fields[0].1, 65.0);
    }
}

#[test]
fn logical_native_and_read_only_grids_align_columns_in_separate_rows() {
    let mut diagram = Diagram::new();
    diagram.add_table();
    diagram.tables[0].columns[0].name = "FirstColumn".into();
    let mut second = diagram.tables[0].columns[0].clone();
    second.id = diagram.id();
    second.name = "OtherColumn".into();
    diagram.tables[0].columns.push(second);
    for (types, editable) in [
        (TypeRules::Logical(logical_types::TYPES), true),
        (TypeRules::Native(None), true),
        (TypeRules::Native(None), false),
    ] {
        let config = TableDetailsConfig { types, editable, ..details_config(editable) };
        let (output, _) = details_frame(&egui::Context::default(), &diagram.tables[0], config, vec![]);
        let first = text_pos(&output.shapes, "FirstColumn").unwrap();
        let second = text_pos(&output.shapes, "OtherColumn").unwrap();
        assert!(second.y > first.y, "Columns must be on separate rows");
        assert!((first.x - second.x).abs() < 5.0, "Column names must be aligned");
    }
}

#[test]
fn separate_table_schema_fields_persist_and_edit_independently() {
    let mut diagram = Diagram::new();
    let id = diagram.add_table();
    let legacy = serde_json::to_value(&diagram.tables[0]).unwrap();
    assert!(legacy.get("schema_name").is_none());
    let restored: crate::diagram::Table = serde_json::from_value(legacy).unwrap();
    assert!(restored.schema_name.is_none());
    diagram.tables[0].schema_name = Some("odd.schema".into());
    diagram.tables[0].name = "table.name".into();
    let saved = serde_json::to_string(&diagram.tables[0]).unwrap();
    let restored: crate::diagram::Table = serde_json::from_str(&saved).unwrap();
    assert_eq!(restored.schema_name.as_deref(), Some("odd.schema"));
    assert_eq!(restored.name, "table.name");
    let (output, _) = details_frame(
        &egui::Context::default(),
        &diagram.tables[0],
        details_config(true),
        vec![],
    );
    assert!(text_pos(&output.shapes, "Schema").is_some());
    assert!(text_pos(&output.shapes, "Table name").is_some());
    TableEdit::RenameSchema("new.schema".into())
        .apply(&mut diagram, id, "TEXT")
        .unwrap();
    TableEdit::Rename("new.table".into())
        .apply(&mut diagram, id, "TEXT")
        .unwrap();
    assert_eq!(diagram.tables[0].schema_name.as_deref(), Some("new.schema"));
    assert_eq!(diagram.tables[0].name, "new.table");
    let mut schema: crate::diagram::models::Schema =
        serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.tables = diagram.tables.clone();
    let before = schema.definition_key(true);
    schema.tables[0].schema_name = Some("different.schema".into());
    assert_ne!(before, schema.definition_key(true));
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(crate::diagram::models::Dbms::DuckDb);
    assert_eq!(
        er_diagrams::test_support::ddl::table_parts(&diagram.tables[0], system).unwrap(),
        vec!["new.schema", "new.table"]
    );
    let mut legacy_table = diagram.tables[0].clone();
    legacy_table.schema_name = None;
    legacy_table.name = "new.schema.table".into();
    assert_eq!(
        er_diagrams::test_support::ddl::table_parts(&legacy_table, system).unwrap(),
        vec!["new.schema.table"]
    );
    legacy_table.schema_name = Some("".into());
    assert!(er_diagrams::test_support::ddl::table_parts(&legacy_table, system).is_err());
    assert!(
        er_diagrams::test_support::ddl::generate(
            &schema,
            system,
            er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting::WhenNeeded,
        )
        .unwrap()
        .contains("CREATE TABLE \"different.schema\".\"new.table\"")
    );
}

#[test]
fn edit_actions_keep_relationships_valid_and_deletion_requires_confirmation() {
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    let parent_column = diagram.tables[0].columns[0].id;
    let child_column = diagram.tables[1].columns[0].id;
    let link = TableEdit::AddRelationship { from_column: child_column, to_table: parent, to_column: parent_column };
    link.clone().apply(&mut diagram, child, "TEXT").unwrap();
    assert!(link.apply(&mut diagram, child, "TEXT").is_err());
    assert!(TableEdit::DeleteTable.apply(&mut diagram, child, "TEXT").is_err());
    TableEdit::RemoveColumn(child_column).apply(&mut diagram, child, "TEXT").unwrap();
    assert!(diagram.relationships.is_empty());
    assert_eq!(diagram.tables.len(), 2);
}

#[test]
fn logical_schema_actions_allocate_unique_ids_and_preserve_data_on_error() {
    use crate::diagram::models::Schema;
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    let parent_column = diagram.tables[0].columns[0].id;
    let child_column = diagram.tables[1].columns[0].id;
    let mut schema = Schema {
        tables: diagram.tables, relationships: vec![], procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: vec![],
        refresh_baseline: Some("baseline".into()), island_names: vec![],
    };
    let before = schema.clone();
    assert!(TableEdit::RemoveColumn(u64::MAX).apply_to_schema(&mut schema, child, "TEXT").is_err());
    assert!(schema == before);
    TableEdit::AddRelationship { from_column: child_column, to_table: parent, to_column: parent_column }
        .apply_to_schema(&mut schema, child, "TEXT").unwrap();
    TableEdit::AddColumn.apply_to_schema(&mut schema, child, "TEXT").unwrap();
    schema.validate().unwrap();
    assert_eq!(schema.refresh_baseline.as_deref(), Some("baseline"));
    TableEdit::RemoveColumn(child_column).apply_to_schema(&mut schema, child, "TEXT").unwrap();
    assert!(schema.relationships.is_empty());
}

fn text_pos(shapes: &[egui::epaint::ClippedShape], text: &str) -> Option<Pos2> {
    fn find(shape: &egui::Shape, text: &str) -> Option<Pos2> {
        match shape {
            egui::Shape::Text(shape) if shape.galley.job.text == text => {
                Some(shape.pos + shape.galley.size() / 2.0)
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, text)),
            _ => None,
        }
    }
    shapes.iter().find_map(|shape| find(&shape.shape, text))
}

#[test]
fn dropdown_selects_standard_type_and_preserves_legacy_and_custom_values() {
    let ctx = egui::Context::default();
    let mut column = Column {
        id: 1,
        name: "test".into(),
        data_type: "nvarchar(200)".into(),
        length: None,
        primary_key: false,
        nullable: false,
    };
    let mut combo_rect = Rect::NOTHING;
    let run = |column: &mut Column, combo_rect: &mut Rect, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    *combo_rect = logical_type_selector(ui, column.id, &mut column.data_type).rect;
                });
            },
        )
    };
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = run(&mut column, &mut combo_rect, vec![]);
    assert_eq!(column.data_type, "nvarchar(200)");
    let pos = combo_rect.center();
    let _ = run(
        &mut column,
        &mut combo_rect,
        vec![egui::Event::PointerMoved(pos), button(pos, true)],
    );
    let _ = run(&mut column, &mut combo_rect, vec![button(pos, false)]);
    let output = run(&mut column, &mut combo_rect, vec![]);
    let boolean = text_pos(&output.shapes, "BOOLEAN").expect("logical type dropdown opens");
    let _ = run(
        &mut column,
        &mut combo_rect,
        vec![egui::Event::PointerMoved(boolean), button(boolean, true)],
    );
    let _ = run(&mut column, &mut combo_rect, vec![button(boolean, false)]);
    assert_eq!(column.data_type, "BOOLEAN");

    let pos = combo_rect.center();
    let _ = run(
        &mut column,
        &mut combo_rect,
        vec![egui::Event::PointerMoved(pos), button(pos, true)],
    );
    let _ = run(&mut column, &mut combo_rect, vec![button(pos, false)]);
    let output = run(&mut column, &mut combo_rect, vec![]);
    let label = text_pos(&output.shapes, "Custom type:").expect("custom type input is available");
    let input = label + Vec2::new(0.0, 23.0);
    let _ = run(
        &mut column,
        &mut combo_rect,
        vec![egui::Event::PointerMoved(input), button(input, true)],
    );
    let output = run(&mut column, &mut combo_rect, vec![button(input, false)]);
    assert!(
        text_pos(&output.shapes, "Custom type:").is_some(),
        "clicking input must keep dropdown open"
    );
    let _ = run(
        &mut column,
        &mut combo_rect,
        vec![egui::Event::Text("x".into())],
    );
    assert!(column.data_type.contains('x'));

    let output = run(&mut column, &mut combo_rect, vec![]);
    let scroll_pos = text_pos(&output.shapes, "TIME").expect("dropdown contains scrollable options");
    let _ = run(&mut column, &mut combo_rect, vec![
        egui::Event::PointerMoved(scroll_pos),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, -400.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    let output = run(&mut column, &mut combo_rect, vec![]);
    let rowversion = text_pos(&output.shapes, "ROWVERSION").expect("row version is reachable by scrolling");
    let _ = run(&mut column, &mut combo_rect, vec![egui::Event::PointerMoved(rowversion), button(rowversion, true)]);
    let _ = run(&mut column, &mut combo_rect, vec![button(rowversion, false)]);
    assert_eq!(column.data_type, "ROWVERSION");
}
