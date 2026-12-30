use super::*;

#[test]
fn inspector_bottom_tabs_switch_between_properties_and_clipboard() {
    for tab in [DesignTab::Logical, DesignTab::Columnar] {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.active_tab = tab;
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
            events, ..Default::default()
        }, |root| editor.show_active_tab(root));
        let text_position = |output: &egui::FullOutput, label: &str| {
            output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label =>
                    Some(text.pos + text.galley.size() / 2.0),
                _ => None,
            }).unwrap_or_else(|| panic!("missing {label}"))
        };
        let click = |editor: &mut Editor, pos| {
            let button = |pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            };
            frame(editor, vec![egui::Event::PointerMoved(pos), button(true)]);
            frame(editor, vec![button(false)]);
        };
        let output = frame(&mut editor, vec![]);
        let properties = text_position(&output, "Properties");
        let clipboard = text_position(&output, "Clipboard");
        assert!(properties.y > 750.0 && clipboard.y > 750.0);
        assert!(!editor.clipboard_tab_open);
        click(&mut editor, clipboard);
        assert!(editor.clipboard_tab_open);
        let output = frame(&mut editor, vec![]);
        text_position(&output, "Copy columns or tables to add them here.");
        click(&mut editor, text_position(&output, "Properties"));
        assert!(!editor.clipboard_tab_open);
    }
}

#[test]
fn table_header_context_pastes_selected_history_columns_and_undoes() {
    for tab in [DesignTab::Logical, DesignTab::Columnar] {
        for tool in [Tool::Select, Tool::ColumnSelect] {
            let dir = tempfile::tempdir().unwrap();
            let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
            let source = editor.diagram.add_table();
            let target = editor.diagram.add_table();
            editor.diagram.tables[0].x = 390.0;
            editor.diagram.tables[1].x = 700.0;
            editor.diagram.columnar_positions.insert(source, [80.0, 80.0]);
            editor.diagram.columnar_positions.insert(target, [450.0, 80.0]);
            editor.diagram.tables[0].columns[0].name = "Reusable".into();
            let column = editor.diagram.tables[0].columns[0].id;
            editor.selected = Some(source);
            editor.selected_tables = HashSet::from([source]);
            editor.selected_column = Some((source, column));
            let text = editor.copy_selected_columns().unwrap().unwrap();
            editor.remember_diagram_clipboard(text).unwrap();
            editor.active_tab = tab;
            editor.set_tool(tool);
            editor.reset_history();
            let ctx = egui::Context::default();
            let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
                events, ..Default::default()
            }, |root| {
                egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
                editor.capture_history(root.ctx());
            });
            frame(&mut editor, vec![]);
            let base = if tab == DesignTab::Columnar { Vec2::from(editor.diagram.columnar_positions[&target]) }
                else { Vec2::new(editor.diagram.tables[1].x, editor.diagram.tables[1].y) };
            let header = editor.zoom.viewport_rect.min - editor.zoom.offset
                + (base + Vec2::new(80.0, 12.0)) * editor.zoom.scale;
            let button = |pos, button, pressed| egui::Event::PointerButton {
                pos, button, pressed, modifiers: egui::Modifiers::NONE,
            };
            frame(&mut editor, vec![egui::Event::PointerMoved(header), button(header, egui::PointerButton::Secondary, true)]);
            frame(&mut editor, vec![button(header, egui::PointerButton::Secondary, false)]);
            let output = frame(&mut editor, vec![]);
            let pos = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Paste columns" => Some(text.pos + text.galley.size() / 2.0),
                _ => None,
            }).expect("header paste menu");
            frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(pos, egui::PointerButton::Primary, true)]);
            frame(&mut editor, vec![button(pos, egui::PointerButton::Primary, false)]);
            assert!(editor.error.is_none(), "{:?}", editor.error);
            assert_eq!(editor.diagram.tables[0].columns.len(), 1);
            assert_eq!(editor.diagram.tables[1].columns.last().unwrap().name, "Reusable");
            assert_eq!(editor.selected, Some(target));
            editor.undo();
            assert_eq!(editor.diagram.tables[1].columns.len(), 1);
        }
    }
}

#[test]
fn column_multiselection_supports_modifiers_group_drag_and_delete() {
    for tab in [DesignTab::Logical, DesignTab::Columnar] {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        let table = editor.diagram.add_table();
        let key = editor.diagram.tables[0].columns[0].id;
        let mut ids = vec![key];
        for name in ["a", "b", "c", "d"] {
            let id = editor.diagram.id();
            let mut column = editor.diagram.tables[0].columns[0].clone();
            column.id = id;
            column.name = name.into();
            column.primary_key = false;
            editor.diagram.tables[0].columns.push(column);
            ids.push(id);
        }
        let [key, a, b, c, d] = ids[..] else { unreachable!() };
        editor.diagram.tables[0].is_lookup = true;
        editor.diagram.tables[0].specified_values = true;
        editor.diagram.tables[0].lookup_rows = vec![["K", "A", "B", "C", "D"].into_iter()
            .map(|value| Some(value.to_owned())).collect()];
        editor.diagram.tables[0].x = 390.0;
        editor.diagram.columnar_positions.insert(table, [80.0, 80.0]);
        let other_table = editor.diagram.add_table();
        let other_column = editor.diagram.tables[1].columns[0].id;
        editor.diagram.tables[1].x = 720.0;
        editor.diagram.columnar_positions.insert(other_table, [450.0, 80.0]);
        editor.active_tab = tab;
        editor.set_tool(Tool::ColumnSelect);
        editor.reset_history();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, modifiers, events: Vec<egui::Event>| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
            events: std::iter::once(egui::Event::ModifiersChanged(modifiers)).chain(events).collect(), ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
            editor.handle_delete_key(root.ctx());
            editor.capture_history(root.ctx());
        });
        frame(&mut editor, egui::Modifiers::NONE, vec![]);
        let point = |editor: &Editor, id: u64, offset: f32| {
            let table = &editor.diagram.tables[0];
            let (row, column) = canvas::ordered_columns(table).enumerate()
                .find(|(_, column)| column.id == id).unwrap();
            let base = if tab == DesignTab::Columnar { Vec2::from(editor.diagram.columnar_positions[&table.id]) }
                else { Vec2::new(table.x, table.y) };
            editor.zoom.viewport_rect.min - editor.zoom.offset
                + (base + Vec2::new(80.0, canvas::column_row_y(row, column.primary_key) + offset)) * editor.zoom.scale
        };
        let click = |editor: &mut Editor, id, modifiers| {
            let pos = point(editor, id, 0.0);
            let button = |pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers,
            };
            frame(editor, modifiers, vec![egui::Event::PointerMoved(pos), button(true)]);
            frame(editor, modifiers, vec![button(false)]);
        };
        let ctrl = egui::Modifiers { ctrl: true, command: true, ..Default::default() };
        let shift = egui::Modifiers { shift: true, ..Default::default() };
        click(&mut editor, a, egui::Modifiers::NONE);
        click(&mut editor, c, ctrl);
        assert_eq!(editor.selected_columns, HashSet::from([(table, a), (table, c)]));
        let output = frame(&mut editor, egui::Modifiers::NONE, vec![]);
        assert!(output.shapes.iter().filter(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.fill == Color32::from_rgb(212, 233, 251)
                && rect.rect.width() > 100.0)).count() >= 2);
        let other = &editor.diagram.tables[1];
        let base = if tab == DesignTab::Columnar { Vec2::from(editor.diagram.columnar_positions[&other_table]) }
            else { Vec2::new(other.x, other.y) };
        let pos = editor.zoom.viewport_rect.min - editor.zoom.offset
            + (base + Vec2::new(80.0, canvas::column_row_y(0, true))) * editor.zoom.scale;
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: ctrl,
        };
        frame(&mut editor, ctrl, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(&mut editor, ctrl, vec![button(false)]);
        assert_eq!(editor.selected_columns, HashSet::from([(other_table, other_column)]));
        click(&mut editor, a, egui::Modifiers::NONE);
        click(&mut editor, c, ctrl);
        click(&mut editor, a, ctrl);
        assert_eq!(editor.selected_columns, HashSet::from([(table, c)]));
        click(&mut editor, key, shift);
        assert_eq!(editor.selected_columns, HashSet::from([(table, key), (table, a), (table, b), (table, c)]));
        click(&mut editor, b, shift);
        assert_eq!(editor.selected_columns, HashSet::from([(table, b), (table, c)]));
        click(&mut editor, a, egui::Modifiers::NONE);
        click(&mut editor, c, ctrl);
        let start = point(&editor, c, 0.0);
        let end = point(&editor, key, -6.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, egui::Modifiers::NONE, vec![egui::Event::PointerMoved(start), button(start, true)]);
        frame(&mut editor, egui::Modifiers::NONE, vec![egui::Event::PointerMoved(end)]);
        frame(&mut editor, egui::Modifiers::NONE, vec![button(end, false)]);
        assert!(editor.error.is_none(), "{:?}", editor.error);
        assert_eq!(editor.diagram.tables[0].columns.iter().map(|column| column.id).collect::<Vec<_>>(), vec![a, c, key, b, d]);
        assert!(editor.diagram.tables[0].columns[..3].iter().all(|column| column.primary_key));
        assert_eq!(editor.diagram.tables[0].lookup_rows[0], ["A", "C", "K", "B", "D"].into_iter().map(|value| Some(value.to_owned())).collect::<Vec<_>>());
        assert_eq!(editor.selected_columns, HashSet::from([(table, a), (table, c)]));
        frame(&mut editor, egui::Modifiers::NONE, vec![egui::Event::Key {
            key: egui::Key::Delete, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert_eq!(editor.diagram.tables[0].columns.iter().map(|column| column.id).collect::<Vec<_>>(), vec![key, b, d]);
        assert_eq!(editor.diagram.tables[0].lookup_rows[0], ["K", "B", "D"].into_iter().map(|value| Some(value.to_owned())).collect::<Vec<_>>());
        editor.undo();
        assert_eq!(editor.diagram.tables[0].columns.iter().map(|column| column.id).collect::<Vec<_>>(), vec![a, c, key, b, d]);
        editor.undo();
        assert_eq!(editor.diagram.tables[0].columns.iter().map(|column| column.id).collect::<Vec<_>>(), ids);
    }
}

#[test]
fn column_drag_reorders_values_and_changes_key_membership_with_undo() {
    for tab in [DesignTab::Logical, DesignTab::Columnar] {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        let table = editor.diagram.add_table();
        let key = editor.diagram.tables[0].columns[0].id;
        let a = editor.diagram.id();
        let b = editor.diagram.id();
        for (id, name) in [(a, "a"), (b, "b")] {
            let mut column = editor.diagram.tables[0].columns[0].clone();
            column.id = id;
            column.name = name.into();
            column.primary_key = false;
            editor.diagram.tables[0].columns.push(column);
        }
        editor.diagram.tables[0].is_lookup = true;
        editor.diagram.tables[0].specified_values = true;
        editor.diagram.tables[0].lookup_rows = vec![vec![Some("K".into()), Some("A".into()), Some("B".into())]];
        editor.diagram.tables[0].x = 390.0;
        editor.diagram.columnar_positions.insert(table, [80.0, 80.0]);
        editor.active_tab = tab;
        editor.set_tool(Tool::ColumnSelect);
        editor.zoom.scale = 1.5;
        editor.zoom.requested_offset = Some(Vec2::new(20.0, 10.0));
        editor.reset_history();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
            events, ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
            editor.capture_history(root.ctx());
        });
        frame(&mut editor, vec![]);
        let point = |editor: &Editor, column: u64, offset: f32| {
            let table = &editor.diagram.tables[0];
            let (row, column) = canvas::ordered_columns(table).enumerate()
                .find(|(_, item)| item.id == column).unwrap();
            let base = if tab == DesignTab::Columnar {
                Vec2::from(editor.diagram.columnar_positions[&table.id])
            } else {
                Vec2::new(table.x, table.y)
            };
            editor.zoom.viewport_rect.min - editor.zoom.offset
                + (base + Vec2::new(80.0, canvas::column_row_y(row, column.primary_key) + offset)) * editor.zoom.scale
        };
        let drag = |editor: &mut Editor, start, end| {
            let button = |pos, pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            };
            frame(editor, vec![egui::Event::PointerMoved(start), button(start, true)]);
            frame(editor, vec![egui::Event::PointerMoved(end)]);
            assert!(editor.column_drag.is_some());
            frame(editor, vec![button(end, false)]);
            assert!(editor.column_drag.is_none());
            assert!(editor.error.is_none(), "{:?}", editor.error);
        };
        let order = |editor: &Editor| editor.diagram.tables[0].columns.iter().map(|column| column.id).collect::<Vec<_>>();
        let start = point(&editor, b, 0.0);
        let end = point(&editor, a, -6.0);
        drag(&mut editor, start, end);
        assert_eq!(order(&editor), vec![key, b, a]);
        assert_eq!(editor.diagram.tables[0].lookup_rows[0], vec![Some("K".into()), Some("B".into()), Some("A".into())]);
        assert_eq!(editor.selected_column, Some((table, b)));
        let start = point(&editor, a, 0.0);
        let end = point(&editor, key, -6.0);
        drag(&mut editor, start, end);
        assert_eq!(order(&editor), vec![a, key, b]);
        assert!(editor.diagram.tables[0].columns[0].primary_key);
        assert_eq!(editor.diagram.tables[0].lookup_rows[0], vec![Some("A".into()), Some("K".into()), Some("B".into())]);
        let start = point(&editor, a, 0.0);
        let end = point(&editor, b, 6.0);
        drag(&mut editor, start, end);
        assert_eq!(order(&editor), vec![key, b, a]);
        assert!(!editor.diagram.tables[0].columns[2].primary_key);
        editor.undo();
        assert_eq!(order(&editor), vec![a, key, b]);
        assert!(editor.diagram.tables[0].columns[0].primary_key);
        editor.undo();
        assert_eq!(order(&editor), vec![key, b, a]);
        editor.redo();
        assert_eq!(order(&editor), vec![a, key, b]);
        assert_eq!(editor.diagram.tables[0].x, 390.0);
        let before = serde_json::to_string(&editor.diagram).unwrap();
        let start = point(&editor, b, 0.0);
        drag(&mut editor, start, start + Vec2::new(500.0, 0.0));
        assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
        let saved = serde_json::to_string(&editor.diagram).unwrap();
        let restored: Diagram = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.tables[0].lookup_rows, editor.diagram.tables[0].lookup_rows);
        assert_eq!(restored.tables[0].columns.iter().map(|column| column.id).collect::<Vec<_>>(), vec![a, key, b]);
    }
}

#[test]
fn column_context_menu_deletes_the_right_clicked_column_and_supports_undo() {
    for tab in [DesignTab::Logical, DesignTab::Columnar] {
        let mut editor = Editor::new(Err("no settings".into()));
        let table = editor.diagram.add_table();
        editor.diagram.tables[0].x = 390.0;
        editor.diagram.columnar_positions.insert(table, [80.0, 80.0]);
        editor.active_tab = tab;
        let first = editor.diagram.tables[0].columns[0].id;
        let second = editor.diagram.id();
        let mut column = editor.diagram.tables[0].columns[0].clone();
        column.id = second;
        column.name = "other".into();
        column.primary_key = false;
        editor.diagram.tables[0].columns.push(column);
        editor.set_tool(Tool::ColumnSelect);
        editor.selected = Some(table);
        editor.selected_tables = HashSet::from([table]);
        editor.selected_column = Some((table, first));
        editor.reset_history();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
            events, ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
            editor.capture_history(root.ctx());
        });
        frame(&mut editor, vec![]);
        let position = if tab == DesignTab::Columnar {
            Vec2::from(editor.diagram.columnar_positions[&table])
        } else {
            Vec2::new(editor.diagram.tables[0].x, editor.diagram.tables[0].y)
        };
        let row = editor.zoom.viewport_rect.min - editor.zoom.offset
            + (position + Vec2::new(80.0, canvas::column_row_y(1, false))) * editor.zoom.scale;
        let button = |pos, button, pressed| egui::Event::PointerButton {
            pos, button, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(row), button(row, egui::PointerButton::Secondary, true)]);
        frame(&mut editor, vec![button(row, egui::PointerButton::Secondary, false)]);
        assert_eq!(editor.selected_column, Some((table, second)));
        let output = frame(&mut editor, vec![]);
        let pos = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Delete column other" => Some(text.pos + text.galley.size() / 2.0),
            _ => None,
        }).expect("column context menu");
        frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(pos, egui::PointerButton::Primary, true)]);
        frame(&mut editor, vec![button(pos, egui::PointerButton::Primary, false)]);
        assert!(editor.diagram.has_column(table, first));
        assert!(!editor.diagram.has_column(table, second));
        assert!(editor.selected_column.is_none());
        editor.undo();
        assert!(editor.diagram.has_column(table, second));
        assert_eq!(editor.diagram.tables[0].x, 390.0);
        editor.redo();
        assert!(!editor.diagram.has_column(table, second));
        assert_eq!(editor.diagram.tables[0].x, 390.0);
    }
}

#[test]
fn column_selector_uses_pointing_cursor_over_canvas_and_temporary_hand_for_panning() {
    let mut editor = Editor::new(Err("no settings".into()));
    editor.diagram.add_table();
    editor.set_tool(Tool::ColumnSelect);
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
        events, ..Default::default()
    }, |root| {
        egui::Panel::right("cursor_test_inspector").exact_size(200.0).show(root, |ui| {
            ui.label("Inspector");
        });
        egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
    });
    frame(&mut editor, vec![]);
    let table = editor.zoom.viewport_rect.min + Vec2::new(120.0, 120.0);
    let blank = editor.zoom.viewport_rect.min + Vec2::new(450.0, 400.0);
    for pos in [table, blank] {
        let output = frame(&mut editor, vec![egui::Event::PointerMoved(pos)]);
        assert_eq!(output.platform_output.cursor_icon, egui::CursorIcon::PointingHand);
    }
    let key = |pressed| egui::Event::Key {
        key: egui::Key::Space, physical_key: None, pressed, repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    assert_eq!(frame(&mut editor, vec![key(true)]).platform_output.cursor_icon, egui::CursorIcon::None);
    assert_eq!(frame(&mut editor, vec![key(false)]).platform_output.cursor_icon, egui::CursorIcon::PointingHand);
    assert!(editor.tool == Tool::ColumnSelect);
    assert_ne!(
        frame(&mut editor, vec![egui::Event::PointerMoved(Pos2::new(950.0, 400.0))]).platform_output.cursor_icon,
        egui::CursorIcon::PointingHand,
    );
    editor.set_tool(Tool::Select);
    assert_ne!(
        frame(&mut editor, vec![egui::Event::PointerMoved(blank)]).platform_output.cursor_icon,
        egui::CursorIcon::PointingHand,
    );
}

#[test]
fn column_selector_highlights_the_clicked_row_without_moving_or_deleting_the_table() {
    for tab in [DesignTab::Logical, DesignTab::Columnar] {
        let mut editor = Editor::new(Err("no settings".into()));
        let table_id = editor.diagram.add_table();
        let primary = editor.diagram.tables[0].columns[0].id;
        let other = editor.diagram.id();
        let mut column = editor.diagram.tables[0].columns[0].clone();
        column.id = other;
        column.name = "other".into();
        column.primary_key = false;
        editor.diagram.tables[0].columns.insert(0, column);
        let other_table = editor.diagram.add_table();
        editor.diagram.tables[1].x = 500.0;
        editor.active_tab = tab;
        editor.zoom.scale = 1.5;
        editor.zoom.requested_offset = Some(Vec2::new(30.0, 20.0));
        let ctx = egui::Context::default();
        super::click_command(&mut editor, &ctx, 1);
        assert!(editor.tool == Tool::ColumnSelect);
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
            events, ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
            editor.handle_delete_key(root.ctx());
        });
        frame(&mut editor, vec![]);
        let table_position = if tab == DesignTab::Columnar {
            Vec2::from(editor.diagram.columnar_positions[&table_id])
        } else {
            Vec2::new(editor.diagram.tables[0].x, editor.diagram.tables[0].y)
        };
        let point = |editor: &Editor, y: f32| {
            editor.zoom.viewport_rect.min - editor.zoom.offset
                + (table_position + Vec2::new(80.0, y)) * editor.zoom.scale
        };
        let click = |editor: &mut Editor, pos| {
            let button = |pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            };
            frame(editor, vec![egui::Event::PointerMoved(pos), button(true)]);
            frame(editor, vec![button(false)]);
        };
        let header = point(&editor, HEADER_HEIGHT / 2.0);
        click(&mut editor, header);
        assert_eq!(editor.selected, Some(table_id));
        assert!(editor.selected_column.is_none());
        assert!(editor.tool == Tool::ColumnSelect);
        let other_position = if tab == DesignTab::Columnar {
            Vec2::from(editor.diagram.columnar_positions[&other_table])
        } else {
            Vec2::new(editor.diagram.tables[1].x, editor.diagram.tables[1].y)
        };
        let other_header = editor.zoom.viewport_rect.min - editor.zoom.offset
            + (other_position + Vec2::new(80.0, HEADER_HEIGHT / 2.0)) * editor.zoom.scale;
        click(&mut editor, other_header);
        assert_eq!(editor.selected, Some(other_table));
        assert!(editor.selected_column.is_none());
        let pos = point(&editor, canvas::column_row_y(0, true));
        click(&mut editor, pos);
        assert_eq!(editor.selected_column, Some((table_id, primary)));
        assert_eq!(editor.selected, Some(table_id));
        click(&mut editor, header);
        assert_eq!(editor.selected, Some(table_id));
        assert!(editor.selected_column.is_none());
        assert!(editor.tool == Tool::ColumnSelect);
        click(&mut editor, pos);
        let output = frame(&mut editor, vec![]);
        assert_eq!(output.shapes.iter().filter(|shape| matches!(
            &shape.shape, egui::Shape::Rect(rect) if rect.fill == Color32::from_rgb(212, 233, 251)
        )).count(), 1);
        let inspector_ctx = egui::Context::default();
        let inspector = crate::editor::test_frame(&inspector_ctx, egui::RawInput::default(), |root| {
            egui::CentralPanel::default().show(root, |ui| editor.inspector(ui));
        });
        assert!(inspector.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Text(text) if text.galley.text() == "table_1"
        )));
        let pos = point(&editor, canvas::column_row_y(1, false));
        click(&mut editor, pos);
        assert_eq!(editor.selected_column, Some((table_id, other)));
        let before = editor.diagram.tables[0].clone();
        let positions = editor.diagram.columnar_positions.clone();
        let button = |pos, pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(pos, true)]);
        frame(&mut editor, vec![egui::Event::PointerMoved(pos + Vec2::new(40.0, 30.0))]);
        frame(&mut editor, vec![button(pos + Vec2::new(40.0, 30.0), false)]);
        assert!(editor.diagram.tables[0] == before);
        assert_eq!(editor.diagram.columnar_positions, positions);
        let pos = point(&editor, HEADER_HEIGHT + ROW_HEIGHT + KEY_DIVIDER_HEIGHT / 2.0);
        click(&mut editor, pos);
        assert!(editor.selected_column.is_none());
        assert!(editor.selected.is_none());
        let pos = point(&editor, canvas::column_row_y(1, false));
        click(&mut editor, pos);
        editor.diagram.tables[0].columns.retain(|column| column.id != other);
        frame(&mut editor, vec![]);
        assert!(editor.selected_column.is_none());
    }
}

#[test]
fn command_strip_switches_tools_and_adds_undoable_logical_tables() {
    let mut editor = Editor::new(Err("no settings".into()));
    editor.active_tab = DesignTab::Logical;
    editor.reset_history();
    let ctx = egui::Context::default();
    super::click_command(&mut editor, &ctx, 2);
    assert!(editor.tool == Tool::Link);
    editor.link_source = Some(123);
    super::click_command(&mut editor, &ctx, 3);
    assert!(editor.tool == Tool::Hand);
    assert!(editor.link_source.is_none());
    super::click_command(&mut editor, &ctx, 4);
    assert!(editor.tool == Tool::Select);
    assert_eq!(editor.diagram.tables.len(), 1);
    assert_eq!(editor.selected, Some(editor.diagram.tables[0].id));
    editor.undo();
    assert!(editor.diagram.tables.is_empty());
    editor.redo();
    assert_eq!(editor.diagram.tables.len(), 1);

    editor.active_tab = DesignTab::None;
    super::click_command(&mut editor, &ctx, 1);
    super::click_command(&mut editor, &ctx, 4);
    assert!(editor.tool == Tool::Select);
    assert_eq!(editor.diagram.tables.len(), 1);
}

#[test]
fn command_strip_stays_left_of_navigation_at_fixed_width_when_collapsed() {
    let mut editor = Editor::new(Err("no settings".into()));
    let ctx = egui::Context::default();
    for open in [true, false] {
        editor.explorer.open = open;
        let mut toolbar_bottom = 0.0;
        let mut nav_left = 0.0;
        let mut nav_top = 0.0;
        let mut content_left = 0.0;
        let output = crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
            ..Default::default()
        }, |root| {
            toolbar_bottom = egui::Panel::top("toolbar").show(root, |ui| editor.show_toolbar(ui)).response.rect.bottom();
            editor.show_command_strip(root);
            nav_left = root.available_rect_before_wrap().left();
            nav_top = root.available_rect_before_wrap().top();
            editor.show_explorer(root);
            content_left = root.available_rect_before_wrap().left();
            egui::CentralPanel::default().show(root, |_| {});
        });
        assert!((nav_left - 52.0).abs() < 0.1);
        assert!((nav_top - toolbar_bottom).abs() < 0.1);
        assert!(content_left > nav_left);
        assert!(!output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Text(text)
                if ["Tools:", "Select", "Link", "Hand", "+ Add table"].contains(&text.galley.text())
        )));
    }
}

#[test]
fn lookup_badge_preserves_table_geometry_and_relationship_endpoints() {
    for (tab, notation) in [
        (DesignTab::Logical, crate::diagram::Notation::CrowsFoot),
        (DesignTab::Logical, crate::diagram::Notation::Idef1x),
        (DesignTab::Columnar, crate::diagram::Notation::CrowsFoot),
    ] {
        let mut editor = Editor::new(Err("no settings".into()));
        let lookup = editor.diagram.add_table();
        let other = editor.diagram.add_table();
        editor.diagram.tables[0].name = "A_lookup_table_with_a_very_long_name".into();
        editor.diagram.tables[0].is_lookup = true;
        editor.diagram.tables[1].x = 400.0;
        editor.diagram.link_tables(other, lookup).unwrap();
        editor.diagram.notation = notation;
        editor.active_tab = tab;
        let before_rect = canvas::table_rect(&editor.diagram.tables[0]);
        let before_link = canvas::relationship_points(
            &editor.diagram, &editor.diagram.relationships[0], Pos2::ZERO).unwrap();
        let ctx = egui::Context::default();
        let render = |editor: &mut Editor| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
            ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
        });
        let output = render(&mut editor);
        let badges: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Lookup" => Some(text),
            _ => None,
        }).collect();
        assert_eq!(badges.len(), 1);
        let title = output.shapes.iter().find(|shape| matches!(
            &shape.shape, egui::Shape::Text(text) if text.galley.text() == "A_lookup_table_with_a_very_long_name"
        )).unwrap();
        assert!(title.clip_rect.right() < badges[0].pos.x);
        assert_eq!(canvas::table_rect(&editor.diagram.tables[0]), before_rect);
        assert_eq!(canvas::relationship_points(
            &editor.diagram, &editor.diagram.relationships[0], Pos2::ZERO).unwrap(), before_link);
        editor.diagram.tables[0].is_lookup = false;
        let output = render(&mut editor);
        assert!(!output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Text(text) if text.galley.text() == "Lookup"
        )));
    }
}

#[test]
fn dragging_selected_tables_translates_internal_connector_in_both_canvas_views() {
    for tab in [DesignTab::Logical, DesignTab::Columnar] {
        let mut editor = Editor::new(Err("no settings".into()));
        let a = editor.diagram.add_table();
        let b = editor.diagram.add_table();
        editor.diagram.tables[0].x = 20.0;
        editor.diagram.tables[0].y = 100.0;
        editor.diagram.tables[1].x = 460.0;
        editor.diagram.tables[1].y = 100.0;
        editor.diagram.columnar_positions.insert(a, [20.0, 100.0]);
        editor.diagram.columnar_positions.insert(b, [460.0, 100.0]);
        editor.diagram.link_tables(a, b).unwrap();
        editor.active_tab = tab;
        editor.selected_tables = HashSet::from([a, b]);
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| {
            crate::editor::test_frame(&ctx, egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
                events, ..Default::default()
            }, |root| {
                egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
            });
        };
        frame(&mut editor, vec![]);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while if tab == DesignTab::Columnar { editor.columnar_route_cache.is_routing() } else { editor.route_cache.is_routing() } {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(1));
            frame(&mut editor, vec![]);
        }
        let positions = editor.begin_columnar();
        let initial = editor.route_cache.path(&editor.diagram, &editor.diagram.relationships[0]).unwrap();
        let start = Pos2::new(editor.diagram.tables[0].x, editor.diagram.tables[0].y);
        editor.end_columnar(positions);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        let pointer = start + Vec2::new(30.0, 20.0);
        frame(&mut editor, vec![egui::Event::PointerMoved(pointer), button(pointer, true)]);
        for offset in [Vec2::new(0.0, 40.0), Vec2::new(0.0, 90.0)] {
            frame(&mut editor, vec![egui::Event::PointerMoved(pointer + offset)]);
            frame(&mut editor, vec![]);
            let positions = editor.begin_columnar();
            let current = Pos2::new(editor.diagram.tables[0].x, editor.diagram.tables[0].y);
            assert!(current.y > start.y, "table did not move in {tab:?}");
            assert_eq!(editor.route_cache.drag_routes.len(), 1);
            assert_eq!(
                editor.route_cache.path(&editor.diagram, &editor.diagram.relationships[0]).unwrap(),
                initial.iter().map(|point| *point + (current - start)).collect::<Vec<_>>(),
            );
            editor.end_columnar(positions);
        }
        frame(&mut editor, vec![button(pointer + Vec2::new(0.0, 90.0), false)]);
        let cache = if tab == DesignTab::Columnar { &editor.columnar_route_cache } else { &editor.route_cache };
        assert!(cache.drag_routes.is_empty());
    }
}

#[test]
fn logical_and_physical_canvas_backgrounds_are_distinct() {
    let ctx = egui::Context::default();
    for (native, tab, expected) in [
        (false, DesignTab::Logical, canvas::LOGICAL_BACKGROUND),
        (false, DesignTab::Columnar, canvas::LOGICAL_BACKGROUND),
        (true, DesignTab::Logical, canvas::PHYSICAL_BACKGROUND),
    ] {
        let mut editor = Editor::new(Err("no settings".into()));
        editor.native_types = native;
        editor.active_tab = tab;
        let output = crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
            ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
        });
        assert!(output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Rect(rect) if rect.fill == expected
        )), "missing background for {tab:?}");
    }
}

#[test]
fn diagram_background_reaches_central_panel_edges() {
    for (native, tab, color) in [
        (false, DesignTab::Logical, canvas::LOGICAL_BACKGROUND),
        (false, DesignTab::Columnar, canvas::LOGICAL_BACKGROUND),
        (true, DesignTab::Logical, canvas::PHYSICAL_BACKGROUND),
    ] {
        let ctx = egui::Context::default();
        let mut editor = Editor::new(Err("no settings".into()));
        editor.native_types = native;
        editor.active_tab = tab;
        let mut panel_rect = Rect::NOTHING;
        let output = crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
            ..Default::default()
        }, |root| {
            editor.show_logical_design(root);
            panel_rect = editor.zoom.viewport_rect;
        });
        assert!(output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Rect(rect)
                if rect.fill == color
                    && (rect.rect.left() - panel_rect.left()).abs() < 0.1
                    && (rect.rect.top() - panel_rect.top()).abs() < 0.1
                    && rect.rect.right() >= panel_rect.right()
                    && rect.rect.bottom() >= panel_rect.bottom()
        )), "canvas panel leaves a margin for {tab:?}");
    }
}

#[test]
fn link_tool_creates_foreign_key_and_relationship() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let source = editor.diagram.add_table();
    let target = editor.diagram.add_table();
    editor.diagram.tables[1].name = "users".into();
    editor.diagram.tables[1].columns[0].data_type = "UUID".into();
    let target_column = editor.diagram.tables[1].columns[0].id;
    editor.set_tool(Tool::Link);
    editor.click_table(target);
    assert_eq!(editor.link_source, Some(target));
    assert!(editor.diagram.relationships.is_empty());
    editor.click_table(source);
    assert_eq!(editor.link_source, None);
    let foreign_key = &editor.diagram.tables[0].columns[1];
    assert_eq!(foreign_key.name, "users_id");
    assert_eq!(foreign_key.data_type, "UUID");
    assert!(!foreign_key.primary_key);
    assert!(!foreign_key.nullable);
    let relationship = &editor.diagram.relationships[0];
    assert_eq!(
        (relationship.from_table, relationship.from_column),
        (source, foreign_key.id)
    );
    assert_eq!(
        (relationship.to_table, relationship.to_column),
        (target, target_column)
    );
    assert!(editor.diagram.validate().is_ok());
    let json = serde_json::to_string(&editor.diagram).unwrap();
    let restored: Diagram = serde_json::from_str(&json).unwrap();
    assert!(restored.validate().is_ok());
    assert_eq!(restored.relationships.len(), 1);
}

#[test]
fn link_tool_connects_composite_key_and_undoes_it_as_one_action() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let parent = editor.diagram.add_table();
    let child = editor.diagram.add_table();
    editor.diagram.tables[0].name = "Model".into();
    editor.diagram.tables[0].columns[0].name = "ModelId".into();
    for name in ["DiagramId", "DbmsId", "ModelType_Id"] {
        let id = editor.diagram.id();
        let mut key = editor.diagram.tables[0].columns[0].clone();
        key.id = id;
        key.name = name.into();
        editor.diagram.tables[0].columns.push(key);
    }
    editor.reset_history();
    editor.set_tool(Tool::Link);
    editor.click_table(parent);
    editor.click_table(child);
    editor.record_history(None);
    assert!(editor.error.is_none());
    assert_eq!(editor.diagram.relationships.len(), 4);
    assert_eq!(editor.diagram.tables[1].columns.len(), 5);
    editor.undo();
    assert!(editor.diagram.relationships.is_empty());
    assert_eq!(editor.diagram.tables[1].columns.len(), 1);
    editor.redo();
    assert_eq!(editor.diagram.relationships.len(), 4);
    assert_eq!(editor.diagram.tables[1].columns.len(), 5);
}

#[test]
fn switching_tools_cancels_pending_link() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let table = editor.diagram.add_table();
    editor.set_tool(Tool::Link);
    editor.click_table(table);
    editor.set_tool(Tool::Select);
    editor.set_tool(Tool::Link);
    assert_eq!(editor.link_source, None);
    editor.click_table(table);
    assert!(editor.diagram.relationships.is_empty());
}

#[test]
fn relationship_click_selects_and_clears_in_both_diagrams() {
    for tab in [DesignTab::Logical, DesignTab::Columnar] {
        for style in [crate::diagram::ConnectionStyle::Straight, crate::diagram::ConnectionStyle::Orthogonal, crate::diagram::ConnectionStyle::Curved] {
            let dir = tempfile::tempdir().unwrap();
            let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
            let parent = editor.diagram.add_table();
            let child = editor.diagram.add_table();
            editor.diagram.tables[0].x = 20.0;
            editor.diagram.tables[0].y = 100.0;
            editor.diagram.tables[1].x = 460.0;
            editor.diagram.tables[1].y = 100.0;
            editor.diagram.columnar_positions.insert(parent, [20.0, 100.0]);
            editor.diagram.columnar_positions.insert(child, [460.0, 100.0]);
            editor.diagram.link_tables(child, parent).unwrap();
            editor.diagram.connection_style = style;
            let link_id = editor.diagram.relationships[0].id;
            editor.active_tab = tab;
            let ctx = egui::Context::default();
            let frame = |editor: &mut Editor, events| {
                let _ = crate::editor::test_frame(&ctx, egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
                    events, ..Default::default()
                }, |root| {
                    egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
                });
            };
            frame(&mut editor, vec![]);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while if tab == DesignTab::Columnar { editor.columnar_route_cache.is_routing() } else { editor.route_cache.is_routing() } {
                assert!(std::time::Instant::now() < deadline, "routing did not finish");
                std::thread::sleep(std::time::Duration::from_millis(5));
                frame(&mut editor, vec![]);
            }
            let original = editor.begin_columnar();
            let path = editor.route_cache.path(&editor.diagram, &editor.diagram.relationships[0]).unwrap();
            let segment = if style == crate::diagram::ConnectionStyle::Curved {
                &path[path.len() / 2 - 1..=path.len() / 2]
            } else {
                path.windows(2).max_by(|a, b| a[0].distance(a[1]).total_cmp(&b[0].distance(b[1]))).unwrap()
            };
            let position = segment[0] + (segment[1] - segment[0]) * 0.5 + Vec2::splat(8.0);
            editor.end_columnar(original);
            let button = |pos, pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            };
            frame(&mut editor, vec![egui::Event::PointerMoved(position), button(position, true)]);
            frame(&mut editor, vec![button(position, false)]);
            assert_eq!(editor.selected_relationship, Some(link_id), "columnar={} straight={} pos={position:?} path={path:?}", tab == DesignTab::Columnar, style == crate::diagram::ConnectionStyle::Straight);
            assert!(editor.selected_tables.is_empty());
            let empty = Pos2::new(700.0, 500.0);
            frame(&mut editor, vec![egui::Event::PointerMoved(empty), button(empty, true)]);
            frame(&mut editor, vec![button(empty, false)]);
            assert_eq!(editor.selected_relationship, None);
        }
    }
}

#[test]
fn relationship_inspector_shows_referenced_table_first_and_linked_columns() {
            let dir = tempfile::tempdir().unwrap();
            let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
            let parent = editor.diagram.add_table();
            let child = editor.diagram.add_table();
            editor.diagram.tables[0].name = "Parent".into();
            editor.diagram.tables[1].name = "Child".into();
            editor.diagram.link_tables(child, parent).unwrap();
            editor.selected_relationship = Some(editor.diagram.relationships[0].id);
            let ctx = egui::Context::default();
            ::logical_grid::install_fonts(&ctx);
            let output = crate::editor::test_frame(&ctx, egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 800.0))),
                ..Default::default()
            }, |root| {
                egui::CentralPanel::default().show(root, |ui| editor.inspector(ui));
            });
            let text: Vec<_> = output.shapes.iter().filter_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape { Some((text.galley.text().to_owned(), text.pos.y)) } else { None }
            }).collect();
            let position = |name: &str| text.iter().find(|(text, _)| text == name).unwrap().1;
            assert!(position("Parent") < position("Child"));
            assert!(position("Referenced table") < position("Referencing table"));
            assert!(text.iter().any(|(text, _)| text == "id <-"));
            assert!(text.iter().any(|(text, _)| text == "Parent_id <-"));
            for name in ["id <-", "Parent_id <-"] {
                let shape = output.shapes.iter().find_map(|shape| {
                    if let egui::Shape::Text(text) = &shape.shape {
                        (text.galley.text() == name).then_some(text)
                    } else { None }
                }).unwrap();
                assert_eq!(shape.galley.job.sections[0].format.font_id.family, ::logical_grid::bold_font_family());
            }
            assert!(text.iter().any(|(text, _)| text == "Child.Parent_id -> Parent.id"));
            assert!(text.iter().any(|(text, _)| text == "PK"));
            assert!(text.iter().any(|(text, _)| text == "FK"));
            assert!(text.iter().any(|(text, _)| text == "Logical type"));
            assert!(!text.iter().any(|(text, _)| text == "Native type"));
            editor.click_table(parent);
            assert_eq!(editor.selected_relationship, None);
            assert_eq!(editor.selected, Some(parent));
}
