use super::*;

fn editor() -> (tempfile::TempDir, Editor, [u64; 5]) {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let ids = std::array::from_fn(|_| editor.diagram.add_table());
    editor.diagram.link_tables(ids[1], ids[0]).unwrap();
    editor.diagram.link_tables(ids[2], ids[1]).unwrap();
    editor.diagram.link_tables(ids[3], ids[0]).unwrap();
    (dir, editor, ids)
}

#[test]
fn rowversion_column_and_table_copy_preserve_postgres_generation() {
    let (_dir, mut source, ids) = editor();
    let table = ids[0];
    er_diagrams::test_support::editor::table_details::TableEdit::AddColumn
        .apply(&mut source.diagram, table, "ROWVERSION").unwrap();
    let column = source.diagram.tables[0].columns.last().unwrap().id;
    source.selected = Some(table);
    source.selected_tables = HashSet::from([table]);
    source.selected_column = Some((table, column));
    let copied = source.copy_selected_columns().unwrap().unwrap();

    let mut target = Editor::new(Err("no settings".into()));
    target.native_types = true;
    target.physical_dbms = Some(crate::diagram::models::Dbms::PostgreSql);
    let target_id = target.diagram.add_table();
    target.click_table(target_id);
    target.paste_columns(&copied).unwrap();
    let pasted = target.diagram.tables[0].columns.last().unwrap();
    assert_eq!(pasted.data_type, "bigint");
    assert!(target.diagram.tables[0].row_version_columns.contains(&pasted.id));
    let copied = target.copy_selected_tables().unwrap().unwrap();
    target.paste_tables(&copied).unwrap();
    let copied_table = target.diagram.tables.last().unwrap();
    assert!(copied_table.row_version_columns.contains(&copied_table.columns.last().unwrap().id));
    target.diagram.validate_with_types(true).unwrap();
}

#[test]
fn clipboard_preserves_internal_relationships_and_resolves_name_conflicts() {
    let (_dir, mut editor, ids) = editor();
    editor.diagram.tables[0].is_lookup = true;
    editor.diagram.link_tables(ids[0], ids[0]).unwrap();
    editor.diagram.tables[0].specified_values = true;
    editor.diagram.tables[0].lookup_rows = vec![vec![Some("1".into()), None]];
    let identity = editor.diagram.tables[0].columns[0].id;
    editor.diagram.tables[0].identity_overrides.insert(identity, true);
    let mut group = editor.diagram.relationships[0].clone();
    group.foreign_key = Some(crate::diagram::ForeignKeyPart {
        group: "fk_group".into(), ordinal: 0, count: 1,
        from_table: group.from_table, from_column: group.from_column,
        to_table: group.to_table, to_column: group.to_column,
        show_multiple_connectors: false,
    });
    editor.diagram.relationships[0] = group;
    editor.apply_selection(HashSet::from([ids[0], ids[1]]));
    let text = editor.copy_selected_tables().unwrap().unwrap();
    editor.paste_tables(&text).unwrap();
    assert_eq!(editor.selected_tables.len(), 2);
    let copied: Vec<_> = editor.diagram.tables.iter()
        .filter(|table| editor.selected_tables.contains(&table.id)).collect();
    assert_eq!(copied.iter().map(|table| table.name.as_str()).collect::<Vec<_>>(), vec!["table_1_1", "table_2_1"]);
    assert!(copied[0].is_lookup);
    assert!(copied[0].specified_values);
    assert_eq!(copied[0].lookup_rows, vec![vec![Some("1".into()), None]]);
    assert_ne!(copied[0].columns[0].id, editor.diagram.tables[0].columns[0].id);
    assert!(copied[0].column_is_identity(&copied[0].columns[0]));
    assert!(!copied[0].identity_overrides.contains_key(&identity));
    assert!(!copied[1].is_lookup);
    let links: Vec<_> = editor.diagram.relationships.iter()
        .filter(|link| editor.selected_tables.contains(&link.from_table)).collect();
    assert_eq!(links.len(), 2);
    assert!(links.iter().all(|link| editor.selected_tables.contains(&link.to_table)));
    let grouped = links.iter().find(|link| link.foreign_key.is_some()).unwrap();
    let part = grouped.foreign_key.as_ref().unwrap();
    assert_eq!((part.from_table, part.from_column, part.to_table, part.to_column),
        (grouped.from_table, grouped.from_column, grouped.to_table, grouped.to_column));
    assert_eq!(part.group, "fk_group");
    editor.diagram.validate().unwrap();

    let first_position = (copied[0].x, copied[0].y);
    editor.paste_tables(&text).unwrap();
    assert!(editor.diagram.tables.iter().any(|table| table.name == "table_1_2"));
    assert!(editor.diagram.tables.iter().any(|table| table.name == "table_2_2"));
    let second = editor.diagram.tables.iter().find(|table| table.name == "table_1_2").unwrap();
    assert_ne!((second.x, second.y), first_position);
}

#[test]
fn clipboard_shortcut_translation_preserves_focused_text_copy_and_system_paste() {
    let (_dir, mut editor, ids) = editor();
    let column = editor.diagram.tables[0].columns[0].id;
    editor.selected = Some(ids[0]);
    editor.selected_tables = HashSet::from([ids[0]]);
    editor.selected_column = Some((ids[0], column));
    editor.remember_diagram_clipboard(editor.copy_selected_columns().unwrap().unwrap()).unwrap();
    let ctx = egui::Context::default();
    let mut field = String::from("hello");
    let frame = |editor: &mut Editor, field: &mut String, events| crate::editor::test_frame(&ctx, egui::RawInput {
        events, ..Default::default()
    }, |root| {
        editor.handle_platform_clipboard_keys(root.ctx());
        egui::CentralPanel::default().show(root, |ui| { ui.text_edit_singleline(field); });
        editor.diagram_clipboard_shortcuts(root.ctx());
    });
    crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
        egui::CentralPanel::default().show(root, |ui| { ui.text_edit_singleline(&mut field).request_focus(); });
    });
    let ctrl = egui::Modifiers { ctrl: true, command: true, ..Default::default() };
    let key = |key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: ctrl };
    frame(&mut editor, &mut field, vec![key(egui::Key::A)]);
    let output = frame(&mut editor, &mut field, vec![key(egui::Key::C)]);
    assert!(output.platform_output.commands.iter().any(|command| matches!(command,
        egui::OutputCommand::CopyText(text) if text == "hello")));
    let output = frame(&mut editor, &mut field, vec![key(egui::Key::V)]);
    assert!(output.viewport_output.values().any(|viewport| viewport.commands.iter()
        .any(|command| matches!(command, egui::ViewportCommand::RequestPaste))));
    frame(&mut editor, &mut field, vec![egui::Event::Paste("external".into())]);
    assert_eq!(field, "external");
    assert_eq!(editor.diagram.tables[0].columns.len(), 1);
}

#[test]
fn clipboard_history_retains_pinned_entries_and_restores_selected_columns() {
    let (dir, mut editor, ids) = editor();
    let column = editor.diagram.tables[0].columns[0].id;
    editor.selected = Some(ids[0]);
    editor.selected_tables = HashSet::from([ids[0]]);
    editor.selected_column = Some((ids[0], column));
    editor.diagram.tables[0].columns[0].name = "Reusable".into();
    let reusable = editor.copy_selected_columns().unwrap().unwrap();
    editor.remember_diagram_clipboard(reusable.clone()).unwrap();
    editor.clipboard_history.lock().unwrap().entries[0].pinned = true;
    for index in 0..55 {
        editor.diagram.tables[0].columns[0].name = format!("Recent{index}");
        let text = editor.copy_selected_columns().unwrap().unwrap();
        editor.remember_diagram_clipboard(text).unwrap();
    }
    {
        let mut history = editor.clipboard_history.lock().unwrap();
        assert_eq!(history.entries.len(), 51);
        assert_eq!(history.entries.iter().filter(|entry| !entry.pinned).count(), 50);
        assert!(history.entries.iter().any(|entry| entry.pinned && entry.text == reusable));
        let index = history.entries.iter().position(|entry| entry.text == reusable).unwrap();
        history.selected = Some(index);
    }
    editor.remember_diagram_clipboard(reusable.clone()).unwrap();
    assert!(editor.clipboard_history.lock().unwrap().entries[0].pinned);
    assert_eq!(editor.clipboard_history.lock().unwrap().entries.len(), 51);
    editor.save_workspace().unwrap();
    let mut restored = Editor::new(Ok(dir.path().join("settings.json")));
    assert!(restored.error.is_none(), "{:?}", restored.error);
    assert_eq!(restored.clipboard_history.lock().unwrap().selected_text(), Some(reusable.as_str()));
    let destination = restored.diagram.add_table();
    restored.click_table(destination);
    let ctx = egui::Context::default();
    let ctrl = egui::Modifiers { ctrl: true, command: true, ..Default::default() };
    crate::editor::test_frame(&ctx, egui::RawInput { events: vec![egui::Event::Key {
        key: egui::Key::V, physical_key: None, pressed: true, repeat: false, modifiers: ctrl,
    }], ..Default::default() }, |root| {
        restored.handle_platform_clipboard_keys(root.ctx());
        restored.diagram_clipboard_shortcuts(root.ctx());
    });
    assert!(restored.error.is_none(), "{:?}", restored.error);
    assert_eq!(restored.diagram.tables[0].columns.last().unwrap().name, "Reusable");
    restored.undo();
    assert_eq!(restored.diagram.tables[0].columns.len(), 1);
    crate::editor::test_frame(&ctx, egui::RawInput {
        events: vec![egui::Event::Paste("external clipboard text".into())], ..Default::default()
    }, |root| restored.diagram_clipboard_shortcuts(root.ctx()));
    assert_eq!(restored.diagram.tables[0].columns.last().unwrap().name, "Reusable");
}

#[test]
fn clipboard_history_collapses_duplicate_items_and_keeps_pinned_state() {
    let (_dir, mut source, ids) = editor();
    source.selected_tables = HashSet::from([ids[0]]);
    let text = source.copy_selected_tables().unwrap().unwrap();
    source.remember_diagram_clipboard(text.clone()).unwrap();
    {
        let mut history = source.clipboard_history.lock().unwrap();
        let mut duplicate = history.entries[0].clone();
        duplicate.pinned = true;
        history.entries.push(duplicate);
        history.selected = Some(1);
    }

    source.remember_diagram_clipboard(text).unwrap();
    let history = source.clipboard_history.lock().unwrap();
    assert_eq!(history.entries.len(), 1);
    assert!(history.entries[0].pinned);
    assert_eq!(history.selected, Some(0));
}

#[test]
fn clipboard_history_tab_selects_and_manages_reusable_items() {
    let (_dir, mut editor, ids) = editor();
    let column = editor.diagram.tables[0].columns[0].id;
    editor.selected = Some(ids[0]);
    editor.selected_tables = HashSet::from([ids[0]]);
    editor.selected_column = Some((ids[0], column));
    for name in ["Name", "Description"] {
        editor.diagram.tables[0].columns[0].name = name.into();
        editor.remember_diagram_clipboard(editor.copy_selected_columns().unwrap().unwrap()).unwrap();
    }
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
        events, ..Default::default()
    }, |root| {
        egui::CentralPanel::default().show(root, |ui| editor.show_clipboard_history(ui));
    });
    let find = |output: &egui::FullOutput, value: &str| output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text() == value => Some(text.pos + text.galley.size() / 2.0),
        _ => None,
    }).unwrap_or_else(|| panic!("missing {value}"));
    let output = frame(&mut editor, vec![]);
    let first = find(&output, "Description");
    let name = find(&output, "Name");
    assert!(first.y < name.y);
    assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Text(text) if text.galley.text().starts_with("Columns:"))));
    let border = |output: &egui::FullOutput| {
        let rects: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if rect.stroke.color == ctx.style_of(ctx.theme()).visuals.hyperlink_color =>
                Some(rect.rect),
            _ => None,
        }).collect();
        assert_eq!(rects.len(), 1);
        rects[0]
    };
    assert!(border(&output).contains(first));
    assert!(!border(&output).contains(name));
    let selects: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text() == "Select" => Some(text.pos + text.galley.size() / 2.0),
        _ => None,
    }).collect();
    assert_eq!(selects.len(), 1);
    assert!(selects[0].y > first.y && selects[0].y < name.y);
    let click = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![egui::Event::PointerMoved(selects[0]), click(selects[0], true)]);
    frame(&mut editor, vec![click(selects[0], false)]);
    let output = frame(&mut editor, vec![]);
    assert!(border(&output).contains(name));
    assert!(!border(&output).contains(first));
    assert_eq!(find(&output, "Name"), name);
    assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Text(text) if text.galley.text() == "INTEGER" && text.pos.y > selects[0].y)));
    let remaining_selects: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text() == "Select" => Some(text.pos + text.galley.size() / 2.0),
        _ => None,
    }).collect();
    assert_eq!(remaining_selects.len(), 1);
    assert!(remaining_selects[0].y < first.y);
    find(&output, "Column name");
    find(&output, "Logical type");
    assert!(editor.clipboard_history.lock().unwrap().selected_text().unwrap().contains("\"name\":\"Name\""));
    assert!(!ctx.egui_wants_keyboard_input(), "clipboard selection must not capture keyboard shortcuts");
    let pins: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text() == "Remove" =>
            Some(Pos2::new(text.pos.x - 22.0, text.pos.y + text.galley.size().y / 2.0)),
        _ => None,
    }).collect();
    let pin = pins[1];
    frame(&mut editor, vec![egui::Event::PointerMoved(pin), click(pin, true)]);
    frame(&mut editor, vec![click(pin, false)]);
    assert!(editor.clipboard_history.lock().unwrap().entries[1].pinned);
    assert_eq!(editor.clipboard_history.lock().unwrap().selected, Some(1));
    let output = frame(&mut editor, vec![]);
    assert!(find(&output, "Name").y < find(&output, "Description").y);
    let removes: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text() == "Remove" => Some(text.pos + text.galley.size() / 2.0),
        _ => None,
    }).collect();
    let remove = removes[1];
    frame(&mut editor, vec![egui::Event::PointerMoved(remove), click(remove, true)]);
    frame(&mut editor, vec![click(remove, false)]);
    assert_eq!(editor.clipboard_history.lock().unwrap().entries.len(), 1);
    assert!(editor.clipboard_history.lock().unwrap().entries[0].pinned);
    let output = frame(&mut editor, vec![]);
    assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Text(text) if text.galley.text() == "Select")));
}

#[test]
fn clipboard_pins_sort_above_recent_entries_without_changing_selection() {
    let (_dir, mut editor, ids) = editor();
    let column = editor.diagram.tables[0].columns[0].id;
    editor.selected = Some(ids[0]);
    editor.selected_tables = HashSet::from([ids[0]]);
    editor.selected_column = Some((ids[0], column));
    for name in ["Alpha", "Bravo", "Charlie", "Delta"] {
        editor.diagram.tables[0].columns[0].name = name.into();
        editor.remember_diagram_clipboard(editor.copy_selected_columns().unwrap().unwrap()).unwrap();
    }
    let selected = editor.clipboard_history.lock().unwrap().selected_text().unwrap().to_owned();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 1000.0))),
        events, ..Default::default()
    }, |root| {
        egui::CentralPanel::default().show(root, |ui| editor.show_clipboard_history(ui));
    });
    let name_order = |output: &egui::FullOutput| {
        let mut names: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if ["Alpha", "Bravo", "Charlie", "Delta"].contains(&text.galley.text()) =>
                Some((text.pos.y, text.galley.text().to_owned())),
            _ => None,
        }).collect();
        names.sort_by(|a, b| a.0.total_cmp(&b.0));
        names.into_iter().map(|(_, name)| name).collect::<Vec<_>>()
    };
    let click_pin = |editor: &mut Editor, name: &str| {
        let output = frame(editor, vec![]);
        let y = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == name => Some(text.pos.y),
            _ => None,
        }).unwrap();
        let remove = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Remove" && text.pos.y < y =>
                Some(text),
            _ => None,
        }).max_by(|a, b| a.pos.y.total_cmp(&b.pos.y)).unwrap();
        let pos = Pos2::new(remove.pos.x - 22.0, remove.pos.y + remove.galley.size().y / 2.0);
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(editor, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(editor, vec![button(false)]);
    };
    assert_eq!(name_order(&frame(&mut editor, vec![])), ["Delta", "Charlie", "Bravo", "Alpha"]);
    click_pin(&mut editor, "Bravo");
    assert_eq!(name_order(&frame(&mut editor, vec![])), ["Bravo", "Delta", "Charlie", "Alpha"]);
    click_pin(&mut editor, "Alpha");
    assert_eq!(name_order(&frame(&mut editor, vec![])), ["Bravo", "Alpha", "Delta", "Charlie"]);
    assert_eq!(editor.clipboard_history.lock().unwrap().selected_text(), Some(selected.as_str()));
    let output = frame(&mut editor, vec![]);
    let charlie_y = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text() == "Charlie" => Some(text.pos.y),
        _ => None,
    }).unwrap();
    let select = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text() == "Select" && text.pos.y < charlie_y =>
            Some(text.pos + text.galley.size() / 2.0),
        _ => None,
    }).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    let button = |pressed| egui::Event::PointerButton {
        pos: select, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![egui::Event::PointerMoved(select), button(true)]);
    frame(&mut editor, vec![button(false)]);
    let selected = editor.clipboard_history.lock().unwrap().selected_text().unwrap().to_owned();
    assert!(selected.contains("\"name\":\"Charlie\""));
    click_pin(&mut editor, "Bravo");
    assert_eq!(name_order(&frame(&mut editor, vec![])), ["Alpha", "Delta", "Charlie", "Bravo"]);
    assert_eq!(editor.clipboard_history.lock().unwrap().selected_text(), Some(selected.as_str()));
}

#[test]
fn clipboard_selected_item_has_logical_background_and_distinct_grid_rows() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let (_dir, mut editor, ids) = editor();
        editor.diagram.tables[0].columns[0].name = "Alpha".into();
        for name in ["Beta", "Gamma"] {
            let id = editor.diagram.id();
            let mut column = editor.diagram.tables[0].columns[0].clone();
            column.id = id;
            column.name = name.into();
            column.primary_key = false;
            editor.diagram.tables[0].columns.push(column);
        }
        let columns = &editor.diagram.tables[0].columns;
        editor.selected = Some(ids[0]);
        editor.selected_tables = HashSet::from([ids[0]]);
        editor.selected_column = Some((ids[0], columns[0].id));
        editor.selected_columns = columns.iter().map(|column| (ids[0], column.id)).collect();
        editor.remember_diagram_clipboard(editor.copy_selected_columns().unwrap().unwrap()).unwrap();
        let ctx = egui::Context::default();
        ctx.set_theme(theme);
        let output = crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
            ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| editor.show_clipboard_history(ui));
        });
        let text = |label: &str| output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label => Some(text),
            _ => None,
        }).unwrap_or_else(|| panic!("missing {label}"));
        let center = |label: &str| {
            let text = text(label);
            text.pos + text.galley.size() / 2.0
        };
        let filled_at = |color, pos| output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.fill == color && rect.rect.contains(pos)));
        let background = egui::Color32::from_rgb(235, 245, 253);
        let header = egui::Color32::from_rgb(210, 227, 241);
        assert!(filled_at(background, center("Beta")));
        assert!(filled_at(header, center("Column name")));
        assert!(filled_at(egui::Color32::WHITE, center("Alpha")));
        assert!(!filled_at(egui::Color32::WHITE, center("Beta")));
        assert!(filled_at(egui::Color32::WHITE, center("Gamma")));
        assert!(text("Beta").fallback_color.r() < 128, "text must remain readable on the light background");
    }
}

#[test]
fn clipboard_select_button_copies_table_entry_to_system_clipboard() {
    let (_dir, mut editor, ids) = editor();
    editor.apply_selection(HashSet::from([ids[0]]));
    let table = editor.copy_selected_tables().unwrap().unwrap();
    editor.remember_diagram_clipboard(table.clone()).unwrap();
    let column = editor.diagram.tables[0].columns[0].id;
    editor.selected_column = Some((ids[0], column));
    editor.remember_diagram_clipboard(editor.copy_selected_columns().unwrap().unwrap()).unwrap();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
        events, ..Default::default()
    }, |root| {
        egui::CentralPanel::default().show(root, |ui| editor.show_clipboard_history(ui));
    });
    let output = frame(&mut editor, vec![]);
    let selects: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text() == "Select" => Some(text.pos + text.galley.size() / 2.0),
        _ => None,
    }).collect();
    assert_eq!(selects.len(), 1);
    let pos = selects[0];
    let click = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![egui::Event::PointerMoved(pos), click(true)]);
    let output = frame(&mut editor, vec![click(false)]);
    assert_eq!(editor.clipboard_history.lock().unwrap().selected_text(), Some(table.as_str()));
    assert!(output.platform_output.commands.iter().any(|command| matches!(command,
        egui::OutputCommand::CopyText(text) if text == &table)));
}

#[test]
fn clipboard_table_preview_shows_read_only_column_details() {
    let (_dir, mut editor, ids) = editor();
    editor.diagram.tables[0].columns[0].name = "PreviewKey".into();
    let column = editor.diagram.tables[0].columns[0].id;
    editor.diagram.tables[0].identity_overrides.insert(column, true);
    editor.apply_selection(HashSet::from([ids[0]]));
    editor.remember_diagram_clipboard(editor.copy_selected_tables().unwrap().unwrap()).unwrap();
    let before = editor.clipboard_history.lock().unwrap().selected_text().unwrap().to_owned();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
        events, ..Default::default()
    }, |root| {
        egui::CentralPanel::default().show(root, |ui| editor.show_clipboard_history(ui));
    });
    let output = frame(&mut editor, vec![]);
    let position = |label: &str| output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos + text.galley.size() / 2.0),
        _ => None,
    });
    for label in ["table_1", "Column name", "Logical type", "Length", "Identity", "Allow nulls", "PreviewKey", "INTEGER"] {
        assert!(position(label).is_some(), "missing {label}");
    }
    assert!(position("+ Add column").is_none());
    let name = position("PreviewKey").unwrap();
    let button = |pressed| egui::Event::PointerButton {
        pos: name, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![egui::Event::PointerMoved(name), button(true)]);
    frame(&mut editor, vec![button(false), egui::Event::Text("changed".into())]);
    assert!(!ctx.egui_wants_keyboard_input());
    assert_eq!(editor.clipboard_history.lock().unwrap().selected_text(), Some(before.as_str()));
}

#[test]
fn column_clipboard_copies_between_tables_with_unique_names_and_undo() {
    let (_dir, mut editor, ids) = editor();
    let source = ids[1];
    let destination = ids[4];
    let first = editor.diagram.tables[1].columns[0].id;
    let second = editor.diagram.tables[1].columns[1].id;
    editor.diagram.tables[1].columns[0].name = "Code".into();
    editor.diagram.tables[1].columns[1].name = "Name".into();
    editor.diagram.tables[1].identity_overrides.insert(first, true);
    editor.diagram.tables[4].columns[0].name = "code".into();
    er_diagrams::test_support::editor::table_details::TableEdit::AddColumn
        .apply(&mut editor.diagram, destination, "TEXT").unwrap();
    editor.diagram.tables[4].columns[1].name = "CODE_1".into();
    editor.diagram.tables[4].is_lookup = true;
    editor.diagram.tables[4].specified_values = true;
    editor.diagram.tables[4].lookup_rows = vec![vec![Some("a".into()), Some("b".into())]];
    editor.selected = Some(source);
    editor.selected_tables = HashSet::from([source]);
    editor.selected_column = Some((source, second));
    editor.selected_columns = HashSet::from([(source, first), (source, second)]);
    editor.reset_history();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, event| crate::editor::test_frame(&ctx, egui::RawInput {
        events: vec![event], ..Default::default()
    }, |root| editor.diagram_clipboard_shortcuts(root.ctx()));
    let copied = frame(&mut editor, egui::Event::Copy);
    let text = copied.platform_output.commands.iter().find_map(|command| match command {
        egui::OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    }).unwrap();
    assert!(text.starts_with("er-diagrams:columns:v1\n"));
    let relationships = editor.diagram.relationships.len();
    editor.click_table(destination);
    frame(&mut editor, egui::Event::Paste(text.clone()));
    assert!(editor.error.is_none(), "{:?}", editor.error);
    let table = &editor.diagram.tables[4];
    assert_eq!(table.columns.iter().map(|column| column.name.as_str()).collect::<Vec<_>>(),
        vec!["code", "CODE_1", "Code_2", "Name"]);
    assert!(table.columns[2..].iter().all(|column| !column.primary_key));
    assert!(table.column_is_identity(&table.columns[2]));
    assert!(!table.column_is_identity(&table.columns[3]));
    assert_ne!(table.columns[2].id, first);
    assert_ne!(table.columns[3].id, second);
    assert_eq!(table.lookup_rows[0], vec![Some("a".into()), Some("b".into()), None, None]);
    assert_eq!(editor.diagram.relationships.len(), relationships);
    assert_eq!(editor.selected_columns.len(), 2);
    editor.undo();
    assert_eq!(editor.diagram.tables[4].columns.len(), 2);
    editor.redo();
    assert_eq!(editor.diagram.tables[4].columns.len(), 4);
    editor.click_table(destination);
    frame(&mut editor, egui::Event::Paste(text.clone()));
    assert_eq!(editor.diagram.tables[4].columns[4].name, "Code_3");
    assert_eq!(editor.diagram.tables[4].columns[5].name, "Name_1");
    editor.click_table(source);
    frame(&mut editor, egui::Event::Paste(text));
    let copied = &editor.diagram.tables[1].columns;
    assert_eq!(copied[copied.len() - 2].name, "Code_1");
    assert_eq!(copied[copied.len() - 1].name, "Name_1");
    editor.diagram.validate().unwrap();
}

#[test]
fn column_clipboard_resolves_unicode_case_name_conflicts() {
    let (_dir, mut editor, ids) = editor();
    editor.diagram.tables[0].columns[0].name = "\u{c9}lan".into();
    editor.diagram.tables[4].columns[0].name = "\u{e9}lan".into();
    let column = editor.diagram.tables[0].columns[0].id;
    editor.selected = Some(ids[0]);
    editor.selected_tables = HashSet::from([ids[0]]);
    editor.selected_column = Some((ids[0], column));
    let text = editor.copy_selected_columns().unwrap().unwrap();
    editor.click_table(ids[4]);
    editor.paste_columns(&text).unwrap();
    assert_eq!(editor.diagram.tables[4].columns.last().unwrap().name, "\u{c9}lan_1");
}

#[test]
fn column_clipboard_requires_one_target_and_rejects_bad_data_atomically() {
    let (_dir, mut editor, ids) = editor();
    let column = editor.diagram.tables[0].columns[0].id;
    editor.selected = Some(ids[0]);
    editor.selected_tables = HashSet::from([ids[0]]);
    editor.selected_column = Some((ids[0], column));
    let text = editor.copy_selected_columns().unwrap().unwrap();
    editor.apply_selection(HashSet::from([ids[1], ids[2]]));
    let before = serde_json::to_string(&editor.diagram).unwrap();
    assert!(editor.paste_columns(&text).unwrap_err().contains("one destination"));
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    editor.click_table(ids[2]);
    let (_, json) = text.split_once('\n').unwrap();
    let mut payload: serde_json::Value = serde_json::from_str(json).unwrap();
    payload["columns"][0]["column"]["data_type"] = "not a logical type".into();
    let malformed = format!("er-diagrams:columns:v1\n{payload}");
    assert!(editor.paste_columns(&malformed).is_err());
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
}

#[test]
fn column_clipboard_does_not_intercept_focused_text_fields() {
    let (_dir, mut editor, ids) = editor();
    let column = editor.diagram.tables[0].columns[0].id;
    editor.selected = Some(ids[0]);
    editor.selected_tables = HashSet::from([ids[0]]);
    editor.selected_column = Some((ids[0], column));
    let text = editor.copy_selected_columns().unwrap().unwrap();
    let ctx = egui::Context::default();
    let mut field = String::new();
    crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
        egui::CentralPanel::default().show(root, |ui| { ui.text_edit_singleline(&mut field).request_focus(); });
    });
    let before = serde_json::to_string(&editor.diagram).unwrap();
    crate::editor::test_frame(&ctx, egui::RawInput {
        events: vec![egui::Event::Paste(text.clone())], ..Default::default()
    }, |root| {
        egui::CentralPanel::default().show(root, |ui| { ui.text_edit_singleline(&mut field); });
        editor.diagram_clipboard_shortcuts(root.ctx());
    });
    assert_eq!(field, text.replace('\n', " "));
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
}

#[test]
fn clipboard_events_work_across_diagrams_and_support_undo() {
    let (_dir, mut editor, ids) = editor();
    editor.apply_selection(HashSet::from([ids[0], ids[1]]));
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, event| {
        crate::editor::test_frame(&ctx, egui::RawInput { events: vec![event], ..Default::default() }, |root| {
            editor.diagram_clipboard_shortcuts(root.ctx());
        })
    };
    let copied = frame(&mut editor, egui::Event::Copy);
    let text = copied.platform_output.commands.iter().find_map(|command| match command {
        egui::OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    }).unwrap();
    editor.replace_diagram(Diagram::new(), None);
    let _ = frame(&mut editor, egui::Event::Paste(text.clone()));
    assert_eq!(editor.diagram.tables.len(), 2);
    assert_eq!(editor.diagram.relationships.len(), 1);
    assert_eq!(editor.diagram.tables[0].name, "table_1");
    editor.undo();
    assert!(editor.diagram.tables.is_empty());
    editor.redo();
    assert_eq!(editor.diagram.tables.len(), 2);
    let before = serde_json::to_string(&editor.diagram).unwrap();
    let _ = frame(&mut editor, egui::Event::Paste("ordinary clipboard text".into()));
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
}

#[test]
fn clipboard_rejects_bad_payloads_without_modifying_the_diagram() {
    let (_dir, mut editor, ids) = editor();
    editor.apply_selection(HashSet::from([ids[0]]));
    let text = editor.copy_selected_tables().unwrap().unwrap();
    let (_, json) = text.split_once('\n').unwrap();
    let mut payload: serde_json::Value = serde_json::from_str(json).unwrap();
    payload["tables"][0]["columns"][0]["id"] = payload["tables"][0]["id"].clone();
    let malformed = format!("er-diagrams:tables:v1\n{payload}");
    let before = serde_json::to_string(&editor.diagram).unwrap();
    assert!(editor.paste_tables(&malformed).is_err());
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
}

#[test]
fn clipboard_detects_name_conflicts_per_schema_without_case_sensitivity() {
    let (_dir, mut editor, ids) = editor();
    editor.diagram.tables[0].name = "Users".into();
    editor.diagram.tables[0].schema_name = Some("Sales".into());
    editor.diagram.tables[1].name = "users_1".into();
    editor.diagram.tables[1].schema_name = Some("sales".into());
    editor.apply_selection(HashSet::from([ids[0]]));
    let text = editor.copy_selected_tables().unwrap().unwrap();
    editor.paste_tables(&text).unwrap();
    assert!(editor.diagram.tables.iter().any(|table| table.name == "Users_2"));
}

#[test]
fn clipboard_pastes_in_columnar_view_and_preserves_logical_positions() {
    let (_dir, mut editor, ids) = editor();
    editor.active_tab = DesignTab::Columnar;
    let positions = editor.begin_columnar();
    editor.end_columnar(positions);
    let original_positions: Vec<_> = editor.diagram.tables.iter().map(|table| (table.id, table.x, table.y)).collect();
    editor.apply_selection(HashSet::from([ids[0], ids[1]]));
    let text = editor.copy_selected_tables().unwrap().unwrap();
    editor.paste_tables(&text).unwrap();
    assert!(editor.selected_tables.iter().all(|id| editor.diagram.columnar_positions.contains_key(id)));
    for (id, x, y) in original_positions {
        let table = editor.diagram.tables.iter().find(|table| table.id == id).unwrap();
        assert_eq!((table.x, table.y), (x, y));
    }
    editor.diagram.validate().unwrap();
}

#[test]
fn clipboard_renames_synchronized_keys_and_matching_copied_foreign_keys() {
    let (_dir, mut editor, ids) = editor();
    editor.diagram.tables[0].name = "Dbms".into();
    editor.diagram.tables[0].is_lookup = true;
    editor.diagram.tables[0].columns[0].name = "DbmsId".into();
    let fk = editor.diagram.relationships[0].from_column;
    editor.diagram.tables[1].columns.iter_mut().find(|column| column.id == fk).unwrap().name = "DbmsId".into();
    er_diagrams::test_support::editor::table_details::TableEdit::SetSyncKey(true)
        .apply(&mut editor.diagram, ids[0], "TEXT").unwrap();
    editor.apply_selection(HashSet::from([ids[0], ids[1]]));
    let text = editor.copy_selected_tables().unwrap().unwrap();
    editor.paste_tables(&text).unwrap();
    let parent = editor.diagram.tables.iter().find(|table| table.name == "Dbms_1").unwrap();
    let child = editor.diagram.tables.iter().find(|table| table.name == "table_2_1").unwrap();
    assert!(parent.sync_key);
    assert_eq!(parent.columns[0].name, "Dbms_1_Id");
    assert!(child.columns.iter().any(|column| column.name == "Dbms_1_Id"));
    let link = editor.diagram.relationships.iter().find(|link|
        link.from_table == child.id && link.to_table == parent.id).unwrap();
    assert!(child.columns.iter().any(|column| column.id == link.from_column && column.name == "Dbms_1_Id"));
    assert_eq!(editor.diagram.tables[0].columns[0].name, "Dbms_Id");
    editor.diagram.validate().unwrap();
}

#[test]
fn clipboard_shortcuts_leave_focused_text_edits_alone() {
    let (_dir, mut editor, ids) = editor();
    editor.apply_selection(HashSet::from([ids[0]]));
    let text = editor.copy_selected_tables().unwrap().unwrap();
    let ctx = egui::Context::default();
    let mut field = String::new();
    let _ = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
        egui::CentralPanel::default().show(root, |ui| {
            ui.text_edit_singleline(&mut field).request_focus();
        });
    });
    let before = editor.diagram.tables.len();
    let _ = crate::editor::test_frame(&ctx, egui::RawInput {
        events: vec![egui::Event::Paste(text)], ..Default::default()
    }, |root| {
        egui::CentralPanel::default().show(root, |ui| { ui.text_edit_singleline(&mut field); });
        editor.diagram_clipboard_shortcuts(root.ctx());
    });
    assert_eq!(editor.diagram.tables.len(), before);
    assert!(field.starts_with("er-diagrams:tables:v1"));
}

#[test]
fn explicitly_marked_lookups_are_selected_independently_of_connections() {
    let (_dir, mut editor, ids) = editor();
    editor.diagram.tables[0].is_lookup = true;
    editor.diagram.tables[4].is_lookup = true;
    editor.apply_selection(HashSet::from([ids[2]]));
    editor.select_marked_lookup_tables();
    assert_eq!(editor.selected_tables, HashSet::from([ids[0], ids[4]]));
    editor.select_lookup_tables(LookupDirection::Either);
    assert_eq!(editor.selected_tables, HashSet::from([ids[2], ids[3]]));
}

#[test]
fn lookup_tables_have_exactly_one_distinct_other_neighbor() {
    let (_dir, mut editor, ids) = editor();
    editor.diagram.link_tables(ids[0], ids[3]).unwrap();
    editor.diagram.link_tables(ids[3], ids[3]).unwrap();
    editor.diagram.link_tables(ids[4], ids[4]).unwrap();
    let mut duplicate = editor.diagram.relationships[0].clone();
    duplicate.id = editor.diagram.id();
    editor.diagram.relationships.push(duplicate);
    editor.set_tool(Tool::Link);
    let before = serde_json::to_string(&editor.diagram).unwrap();
    editor.select_lookup_tables(LookupDirection::Either);
    assert_eq!(editor.selected_tables, HashSet::from([ids[2], ids[3]]));
    assert!(editor.tool == Tool::Select);
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
}

#[test]
fn lookup_direction_distinguishes_parents_children_and_reciprocal_links() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let ids: Vec<_> = (0..7).map(|_| editor.diagram.add_table()).collect();
    for (child, parent) in [(1, 0), (3, 2), (2, 3), (4, 4), (5, 0)] {
        editor.diagram.link_tables(ids[child], ids[parent]).unwrap();
    }
    let mut duplicate = editor.diagram.relationships[0].clone();
    duplicate.id = editor.diagram.id();
    editor.diagram.relationships.push(duplicate);
    editor.select_lookup_tables(LookupDirection::Independent);
    assert_eq!(editor.selected_tables, HashSet::from([ids[2], ids[3]]));
    editor.select_lookup_tables(LookupDirection::Dependent);
    assert_eq!(
        editor.selected_tables,
        HashSet::from([ids[1], ids[2], ids[3], ids[5]])
    );
    editor
        .diagram
        .relationships
        .retain(|link| link.from_table != ids[5]);
    editor.select_lookup_tables(LookupDirection::Independent);
    assert_eq!(
        editor.selected_tables,
        HashSet::from([ids[0], ids[2], ids[3]])
    );
}

#[test]
fn directional_lookup_menu_items_select_expected_tables() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let parent = editor.diagram.add_table();
    let child = editor.diagram.add_table();
    editor.diagram.link_tables(child, parent).unwrap();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 500.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| editor.selection_menu(ui));
            },
        )
    };
    for (label, expected) in [
        ("Select independent lookup tables", parent),
        ("Select dependent lookup tables", child),
    ] {
        let output = frame(&mut editor, vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.pos + text.galley.size() / 2.0)
                }
                _ => None,
            })
            .expect("directional lookup menu item");
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(
            &mut editor,
            vec![egui::Event::PointerMoved(pos), button(true)],
        );
        let _ = frame(&mut editor, vec![button(false)]);
        assert_eq!(editor.selected_tables, HashSet::from([expected]));
    }
}

#[test]
fn lookup_menu_selects_both_ends_of_a_single_relationship() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let first = editor.diagram.add_table();
    let second = editor.diagram.add_table();
    editor.diagram.link_tables(first, second).unwrap();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 500.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| editor.selection_menu(ui));
            },
        )
    };
    let output = frame(&mut editor, vec![]);
    let pos = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Select lookup tables" => {
                Some(text.pos + text.galley.size() / 2.0)
            }
            _ => None,
        })
        .expect("lookup selection menu item");
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = frame(
        &mut editor,
        vec![egui::Event::PointerMoved(pos), button(true)],
    );
    let _ = frame(&mut editor, vec![button(false)]);
    assert_eq!(editor.selected_tables, HashSet::from([first, second]));
}

#[test]
fn disconnected_means_no_relationships_not_no_key_columns() {
    let (_dir, mut editor, ids) = editor();
    editor.click_table(ids[0]);
    editor.select_disconnected();
    assert_eq!(editor.selected_tables, HashSet::from([ids[4]]));
    assert_eq!(editor.selected, Some(ids[4]));
    editor.diagram.link_tables(ids[4], ids[4]).unwrap();
    editor.select_disconnected();
    assert!(editor.selected_tables.is_empty());
    assert_eq!(editor.selected, None);
}

#[test]
fn no_foreign_keys_selects_only_referenced_roots() {
    let (_dir, mut editor, ids) = editor();
    editor.click_table(ids[2]);
    let before = serde_json::to_string(&editor.diagram).unwrap();
    editor.select_no_foreign_keys();
    assert_eq!(editor.selected_tables, HashSet::from([ids[0]]));
    assert_eq!(editor.selected, Some(ids[0]));
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    editor.diagram.link_tables(ids[4], ids[4]).unwrap();
    editor.select_no_foreign_keys();
    assert_eq!(editor.selected_tables, HashSet::from([ids[0]]));
    assert_eq!(editor.selected, Some(ids[0]));
    editor.diagram.link_tables(ids[0], ids[2]).unwrap();
    editor.select_no_foreign_keys();
    assert!(editor.selected_tables.is_empty());
    assert_eq!(editor.selected, None);
}

#[test]
fn no_foreign_keys_handles_empty_diagrams() {
    let (_dir, mut editor, _) = editor();
    editor.diagram = Diagram::new();
    editor.select_no_foreign_keys();
    assert!(editor.selected_tables.is_empty());
    assert_eq!(editor.selected, None);
}

#[test]
fn connected_expands_both_directions_but_excludes_other_components() {
    let (_dir, mut editor, ids) = editor();
    editor.diagram.link_tables(ids[4], ids[4]).unwrap();
    editor.diagram.link_tables(ids[0], ids[2]).unwrap();
    editor.click_table(ids[1]);
    let before = serde_json::to_string(&editor.diagram).unwrap();
    editor.select_connected();
    assert_eq!(
        editor.selected_tables,
        HashSet::from([ids[0], ids[1], ids[2], ids[3]])
    );
    assert_eq!(editor.selected, None);
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    editor.selected_tables.insert(ids[4]);
    editor.select_connected();
    assert_eq!(editor.selected_tables, HashSet::from(ids));
}

#[test]
fn connected_without_selection_selects_all_non_disconnected_tables() {
    let (_dir, mut editor, ids) = editor();
    editor.select_connected();
    assert_eq!(
        editor.selected_tables,
        HashSet::from([ids[0], ids[1], ids[2], ids[3]])
    );
    editor.apply_selection(HashSet::new());
    editor.diagram.link_tables(ids[4], ids[4]).unwrap();
    editor.select_connected();
    assert_eq!(editor.selected_tables, HashSet::from(ids));
}

#[test]
fn connected_keeps_selected_isolated_tables_and_handles_empty_diagrams() {
    let (_dir, mut editor, ids) = editor();
    editor.click_table(ids[4]);
    editor.select_connected();
    assert_eq!(editor.selected_tables, HashSet::from([ids[4]]));
    assert_eq!(editor.selected, Some(ids[4]));
    editor.apply_selection(HashSet::from([ids[1], ids[4]]));
    editor.select_connected();
    assert_eq!(editor.selected_tables, HashSet::from(ids));
    editor.apply_selection(HashSet::new());
    editor.diagram = Diagram::new();
    editor.select_connected();
    assert!(editor.selected_tables.is_empty());
    assert_eq!(editor.selected, None);
}

#[test]
fn color_selection_replaces_selection_and_supports_custom_colors() {
    let (_dir, mut editor, ids) = editor();
    editor.diagram.tables[1].header_color = [1, 2, 3];
    editor.diagram.tables[4].header_color = [1, 2, 3];
    editor.click_table(ids[0]);
    editor.select_color([1, 2, 3]);
    assert_eq!(editor.selected_tables, HashSet::from([ids[1], ids[4]]));
    assert_eq!(editor.selected, None);
    editor.select_color([9, 8, 7]);
    assert!(editor.selected_tables.is_empty());
}

#[test]
fn direct_children_keep_roots_without_grandchildren_or_parents() {
    let (_dir, mut editor, ids) = editor();
    editor.click_table(ids[0]);
    editor.select_children(false);
    assert_eq!(
        editor.selected_tables,
        HashSet::from([ids[0], ids[1], ids[3]])
    );
    editor.click_table(ids[1]);
    editor.select_children(false);
    assert_eq!(editor.selected_tables, HashSet::from([ids[1], ids[2]]));
}

#[test]
fn descendants_handle_multiple_roots_cycles_and_duplicate_links() {
    let (_dir, mut editor, ids) = editor();
    editor.diagram.link_tables(ids[0], ids[2]).unwrap();
    editor.diagram.link_tables(ids[1], ids[1]).unwrap();
    let mut duplicate = editor.diagram.relationships[0].clone();
    duplicate.id = editor.diagram.id();
    editor.diagram.relationships.push(duplicate);
    editor.selected_tables = HashSet::from([ids[0], ids[4]]);
    let before = serde_json::to_string(&editor.diagram).unwrap();
    editor.select_children(true);
    assert_eq!(editor.selected_tables, HashSet::from(ids));
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
}

#[test]
fn selection_actions_reset_pending_interactions_and_handle_empty_selection() {
    let (_dir, mut editor, ids) = editor();
    editor.set_tool(Tool::Link);
    editor.click_table(ids[0]);
    editor.selection_start = Some(Pos2::ZERO);
    editor.hand_dragging = true;
    editor.relationship_source = Some(ids[0]);
    editor.select_color(DEFAULT_HEADER_COLOR);
    assert!(editor.tool == Tool::Select);
    assert!(editor.link_source.is_none());
    assert!(editor.selection_start.is_none());
    assert!(!editor.hand_dragging);
    assert!(editor.relationship_source.is_none());
    editor.apply_selection(HashSet::new());
    editor.select_children(true);
    assert!(editor.selected_tables.is_empty());
}

#[test]
fn selection_menu_executes_disconnected_command() {
    let (_dir, mut editor, ids) = editor();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 500.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| editor.selection_menu(ui));
            },
        )
    };
    let output = frame(&mut editor, vec![]);
    let pos = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "Select disconnected" => {
                Some(text.pos + text.galley.size() / 2.0)
            }
            _ => None,
        })
        .unwrap();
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
    assert_eq!(editor.selected_tables, HashSet::from([ids[4]]));
}
