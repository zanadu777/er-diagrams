use super::super::canvas::{
    column_row_y, move_selection, ordered_columns, relationship_points, table_rect, tables_in_rect,
};
use super::super::inspector::{column_grid, inspector_content_width};
use super::*;

#[test]
fn default_inspector_fits_column_grid() {
    let mut diagram = Diagram::new();
    diagram.add_table();
    let ctx = egui::Context::default();
    let mut widths = (0.0, 0.0, 0.0);
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0))),
            ..Default::default()
        };
        let _ = crate::editor::test_frame(&ctx, input, |root| {
            let ctx_owned = root.ctx().clone();
            let ctx = &ctx_owned;
            let expected_width = inspector_content_width(ctx);
            let id = root.scope_id().with("test_inspector");
            if let Some(mut state) = egui::containers::panel::PanelState::load(ctx, id) {
                state.outer_rect.min.x = state.outer_rect.max.x - expected_width;
                ctx.data_mut(|data| data.insert_persisted(id, state));
            }
            egui::Panel::right("test_inspector")
                .default_size(expected_width)
                .min_size(220.0)
                .show(root, |ui| {
                    ui.set_min_width(ui.available_width());
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        let (_, content, available) = column_grid(ui, &mut diagram.tables[0], &[]);
                        widths = (content, available, expected_width);
                    });
                });
        });
    }
    assert!(
        widths.0 <= widths.1,
        "grid width {} exceeds viewport {}",
        widths.0,
        widths.1
    );
    assert!(
        widths.1 - widths.0 < 40.0,
        "unused width: {}",
        widths.1 - widths.0
    );
}

#[test]
fn default_inspector_fits_text_length_editor() {
    let mut diagram = Diagram::new();
    diagram.add_table();
    diagram.tables[0].columns[0].name = "DbmsId".into();
    let id = diagram.id();
    let mut text = diagram.tables[0].columns[0].clone();
    text.id = id;
    text.name = "Name".into();
    text.data_type = "TEXT".into();
    text.primary_key = false;
    diagram.tables[0].columns.push(text);
    let relationship = diagram.id();
    diagram.relationships.push(Relationship {
        id: relationship,
        from_table: diagram.tables[0].id,
        from_column: diagram.tables[0].columns[0].id,
        to_table: diagram.tables[0].id,
        to_column: id,
        foreign_key: None,
    });
    let ctx = egui::Context::default();
    let mut widths = (0.0, 0.0);
    for _ in 0..3 {
        let _ = crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0))),
            ..Default::default()
        }, |root| {
            let ctx = root.ctx();
            let width = inspector_content_width(ctx);
            let id = root.scope_id().with("text_inspector");
            if let Some(mut state) = egui::containers::panel::PanelState::load(ctx, id) {
                state.outer_rect.min.x = state.outer_rect.max.x - width;
                ctx.data_mut(|data| data.insert_persisted(id, state));
            }
            egui::Panel::right("text_inspector").default_size(width).min_size(220.0)
                .show(root, |ui| {
                    ui.set_min_width(ui.available_width());
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        let config = er_diagrams::test_support::editor::table_details::TableDetailsConfig {
                            id: ui.scope_id().with("text_table"),
                            types: er_diagrams::test_support::editor::table_details::TypeRules::Logical(
                                er_diagrams::test_support::logical_types::TYPES,
                            ),
                            identifier_quoting: Default::default(),
                            editable: true, show_header: false, name_suffix: None,
                            show_relationships: false, linked_column: None, selected_column: None, selected_columns: None, depth: None, logical_table: None,
                        };
                        let output = egui::ScrollArea::horizontal().show(ui, |ui| {
                            er_diagrams::test_support::editor::table_details::TableDetails {
                                table: &diagram.tables[0],
                                tables: &diagram.tables,
                                relationships: &diagram.relationships,
                                config,
                            }.columns(ui, &mut Vec::new());
                        });
                        widths = (output.content_size.x, output.inner_rect.width());
                    });
                });
        });
    }
    assert!(widths.0 <= widths.1, "grid width {} exceeds viewport {}", widths.0, widths.1);
}

#[test]
fn primary_keys_are_ordered_above_divider_and_connectors_follow_rows() {
    let mut diagram = Diagram::new();
    let source = diagram.add_table();
    let target = diagram.add_table();
    let first = diagram.tables[0].columns[0].id;
    diagram.tables[0].columns[0].primary_key = false;
    let key = diagram.id();
    let other = diagram.id();
    diagram.tables[0].columns.push(Column {
        id: key,
        name: "key".into(),
        data_type: "INTEGER".into(),
        length: None,
        primary_key: true,
        nullable: false,
    });
    diagram.tables[0].columns.push(Column {
        id: other,
        name: "other".into(),
        data_type: "INTEGER".into(),
        length: None,
        primary_key: false,
        nullable: false,
    });
    let target_column = diagram.tables[1].columns[0].id;
    let relationship = Relationship {
        id: diagram.id(),
        from_table: source,
        from_column: first,
        to_table: target,
        to_column: target_column,
        foreign_key: None,
    };
    assert_eq!(
        ordered_columns(&diagram.tables[0])
            .map(|c| c.id)
            .collect::<Vec<_>>(),
        vec![key, first, other]
    );
    let (from, to) = relationship_points(&diagram, &relationship, Pos2::ZERO).unwrap();
    assert_eq!(from.y, diagram.tables[0].y + column_row_y(1, false));
    assert_eq!(to.y, diagram.tables[1].y + column_row_y(0, true));

    diagram.tables[0].columns[0].primary_key = true;
    let (from, _) = relationship_points(&diagram, &relationship, Pos2::ZERO).unwrap();
    assert_eq!(from.y, diagram.tables[0].y + column_row_y(0, true));
    assert_eq!(
        table_rect(&diagram.tables[0]).height(),
        HEADER_HEIGHT + 3.0 * ROW_HEIGHT + KEY_DIVIDER_HEIGHT + 8.0
    );
}

#[test]
fn rectangle_selection_and_group_movement_preserve_spacing() {
    let mut diagram = Diagram::new();
    let first = diagram.add_table();
    let second = diagram.add_table();
    let third = diagram.add_table();
    diagram.tables[0].x = 100.0;
    diagram.tables[0].y = 100.0;
    diagram.tables[1].x = 400.0;
    diagram.tables[1].y = 200.0;
    diagram.tables[2].x = 900.0;
    let selection = tables_in_rect(
        &diagram,
        Rect::from_two_pos(Pos2::new(50.0, 50.0), Pos2::new(410.0, 210.0)),
    );
    assert_eq!(selection, HashSet::from([first, second]));
    move_selection(&mut diagram, &selection, Vec2::new(-200.0, 50.0));
    assert_eq!((diagram.tables[0].x, diagram.tables[0].y), (0.0, 150.0));
    assert_eq!((diagram.tables[1].x, diagram.tables[1].y), (300.0, 250.0));
    assert_eq!(diagram.tables[2].x, 900.0);
    assert!(!selection.contains(&third));
}

#[test]
fn canvas_marquee_and_group_drag_work_through_pointer_events() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let first = editor.diagram.add_table();
    let second = editor.diagram.add_table();
    editor.diagram.tables[0].x = 100.0;
    editor.diagram.tables[0].y = 100.0;
    editor.diagram.tables[1].x = 400.0;
    editor.diagram.tables[1].y = 100.0;
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events: Vec<egui::Event>| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
            events,
            ..Default::default()
        };
        let _ = crate::editor::test_frame(&ctx, input, |root| {
            egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
        });
    };
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![]);
    frame(
        &mut editor,
        vec![
            egui::Event::PointerMoved(Pos2::new(30.0, 30.0)),
            button(Pos2::new(30.0, 30.0), true),
        ],
    );
    frame(
        &mut editor,
        vec![egui::Event::PointerMoved(Pos2::new(650.0, 200.0))],
    );
    frame(&mut editor, vec![button(Pos2::new(650.0, 200.0), false)]);
    assert_eq!(editor.selected_tables, HashSet::from([first, second]));
    frame(
        &mut editor,
        vec![
            egui::Event::PointerMoved(Pos2::new(130.0, 120.0)),
            button(Pos2::new(130.0, 120.0), true),
        ],
    );
    frame(
        &mut editor,
        vec![egui::Event::PointerMoved(Pos2::new(160.0, 150.0))],
    );
    frame(&mut editor, vec![button(Pos2::new(160.0, 150.0), false)]);
    assert_eq!(editor.selected_tables.len(), 2);
    assert_eq!(
        (editor.diagram.tables[0].x, editor.diagram.tables[0].y),
        (130.0, 130.0)
    );
    assert_eq!(
        (editor.diagram.tables[1].x, editor.diagram.tables[1].y),
        (430.0, 130.0)
    );
    frame(
        &mut editor,
        vec![
            egui::Event::PointerMoved(Pos2::new(160.0, 150.0)),
            button(Pos2::new(160.0, 150.0), true),
        ],
    );
    frame(&mut editor, vec![button(Pos2::new(160.0, 150.0), false)]);
    assert_eq!(editor.selected_tables, HashSet::from([first, second]));
    frame(
        &mut editor,
        vec![
            egui::Event::PointerMoved(Pos2::new(30.0, 30.0)),
            button(Pos2::new(30.0, 30.0), true),
        ],
    );
    frame(&mut editor, vec![button(Pos2::new(30.0, 30.0), false)]);
    assert!(editor.selected_tables.is_empty());
    assert_eq!(editor.selected, None);
    frame(
        &mut editor,
        vec![
            egui::Event::PointerMoved(Pos2::new(160.0, 150.0)),
            button(Pos2::new(160.0, 150.0), true),
        ],
    );
    frame(&mut editor, vec![button(Pos2::new(160.0, 150.0), false)]);
    assert_eq!(editor.selected_tables, HashSet::from([first]));
    assert_eq!(editor.selected, Some(first));
}

#[test]
fn zoomed_canvas_supports_selection_and_dragging_in_model_coordinates() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let table = editor.diagram.add_table();
    editor.diagram.tables[0].x = 100.0;
    editor.diagram.tables[0].y = 100.0;
    editor.zoom.scale = 2.0;
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        let _ = crate::editor::test_frame(&ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
            },
        );
    };
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![]);
    let start = Pos2::new(30.0, 30.0);
    let end = Pos2::new(230.0, 230.0);
    frame(
        &mut editor,
        vec![egui::Event::PointerMoved(start), button(start, true)],
    );
    frame(&mut editor, vec![egui::Event::PointerMoved(end)]);
    frame(&mut editor, vec![button(end, false)]);
    assert_eq!(editor.selected_tables, HashSet::from([table]));
    let start = Pos2::new(250.0, 240.0);
    let end = start + Vec2::new(60.0, 40.0);
    frame(
        &mut editor,
        vec![egui::Event::PointerMoved(start), button(start, true)],
    );
    frame(&mut editor, vec![egui::Event::PointerMoved(end)]);
    frame(&mut editor, vec![button(end, false)]);
    assert_eq!(
        (editor.diagram.tables[0].x, editor.diagram.tables[0].y),
        (130.0, 120.0)
    );
}

#[test]
fn space_temporarily_pans_and_zooms_without_changing_tool_or_tables() {
    for tab in [DesignTab::Logical, DesignTab::Columnar] {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        let id = editor.diagram.add_table();
        editor.diagram.tables[0].x = 400.0;
        editor.diagram.tables[0].y = 300.0;
        editor.active_tab = tab;
        editor.click_table(id);
        editor.zoom.requested_offset = Some(Vec2::new(200.0, 100.0));
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0))),
                events, ..Default::default()
            }, |root| {
                egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
            },
        );
        let key = |pressed| egui::Event::Key {
            key: egui::Key::Space, physical_key: None, pressed, repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![]);
        let saved = editor.diagram.tables[0].clone();
        let positions = editor.diagram.columnar_positions.clone();
        let start = editor.zoom.viewport_rect.min + Vec2::new(220.0, 220.0);
        let end = start + Vec2::new(40.0, 30.0);
        let output = frame(&mut editor, vec![key(true), egui::Event::PointerMoved(start)]);
        assert_eq!(output.platform_output.cursor_icon, egui::CursorIcon::None);
        frame(&mut editor, vec![button(start, true)]);
        frame(&mut editor, vec![egui::Event::PointerMoved(end)]);
        frame(&mut editor, vec![button(end, false)]);
        assert_eq!(editor.zoom.offset, Vec2::new(160.0, 70.0));
        frame(&mut editor, vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: Vec2::new(0.0, 120.0),
            phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!(editor.zoom.scale > 1.0);
        let output = frame(&mut editor, vec![key(false)]);
        assert_ne!(output.platform_output.cursor_icon, egui::CursorIcon::None);
        assert!(editor.tool == Tool::Select);
        assert!(editor.diagram.tables[0] == saved);
        assert_eq!(editor.diagram.columnar_positions, positions);
        assert_eq!(editor.selected, Some(id));
    }
}

#[test]
fn space_does_not_override_canvas_when_text_field_has_focus() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let ctx = egui::Context::default();
    let mut text = String::new();
    let mut field = egui::Id::NULL;
    let frame = |editor: &mut Editor, text: &mut String, field: &mut egui::Id, events| crate::editor::test_frame(&ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0))),
            events, ..Default::default()
        }, |root| {
            egui::Panel::top("input").show(root, |ui| {
                *field = ui.text_edit_singleline(text).id;
            });
            egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
        },
    );
    frame(&mut editor, &mut text, &mut field, vec![]);
    ctx.memory_mut(|memory| memory.request_focus(field));
    let output = frame(&mut editor, &mut text, &mut field, vec![
        egui::Event::PointerMoved(Pos2::new(200.0, 200.0)),
        egui::Event::Key {
            key: egui::Key::Space, physical_key: None, pressed: true, repeat: false,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::Text(" ".into()),
    ]);
    assert_eq!(text, " ");
    assert_ne!(output.platform_output.cursor_icon, egui::CursorIcon::None);
}

#[test]
fn space_temporarily_overrides_link_tool_without_creating_relationships() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let first = editor.diagram.add_table();
    editor.diagram.add_table();
    editor.set_tool(Tool::Link);
    editor.click_table(first);
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0))),
            events, ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
        },
    );
    let key = |pressed| egui::Event::Key {
        key: egui::Key::Space, physical_key: None, pressed, repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![]);
    let pos = Pos2::new(140.0, 140.0);
    frame(&mut editor, vec![key(true), egui::Event::PointerMoved(pos)]);
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![button(true)]);
    frame(&mut editor, vec![button(false)]);
    frame(&mut editor, vec![key(false)]);
    assert!(editor.tool == Tool::Link);
    assert_eq!(editor.link_source, Some(first));
    assert!(editor.diagram.relationships.is_empty());
}

#[test]
fn hand_pan_and_wheel_zoom_work_over_tables_without_editing_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let id = editor.diagram.add_table();
    editor.diagram.tables[0].x = 400.0;
    editor.diagram.tables[0].y = 300.0;
    editor.click_table(id);
    editor.set_tool(Tool::Hand);
    editor.zoom.requested_offset = Some(Vec2::new(200.0, 100.0));
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(&ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
            },
        )
    };
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![]);
    let start = editor.zoom.viewport_rect.min + Vec2::new(220.0, 220.0);
    let end = start + Vec2::new(40.0, 30.0);
    let hand_cursor = egui::CursorIcon::None;
    let output = frame(
        &mut editor,
        vec![egui::Event::PointerMoved(start), button(start, true)],
    );
    assert_eq!(output.platform_output.cursor_icon, hand_cursor);
    assert_eq!(editor.zoom.offset, Vec2::new(200.0, 100.0));
    let middle = start + Vec2::new(15.0, 10.0);
    let output = frame(&mut editor, vec![egui::Event::PointerMoved(middle)]);
    assert_eq!(output.platform_output.cursor_icon, hand_cursor);
    assert_eq!(editor.zoom.offset, Vec2::new(185.0, 90.0));
    frame(&mut editor, vec![egui::Event::PointerMoved(end)]);
    assert_eq!(editor.zoom.offset, Vec2::new(160.0, 70.0));
    let output = frame(&mut editor, vec![button(end, false)]);
    assert_eq!(output.platform_output.cursor_icon, hand_cursor);
    frame(&mut editor, vec![]);
    assert_eq!(editor.zoom.offset, Vec2::new(160.0, 70.0));
    assert_eq!(
        (editor.diagram.tables[0].x, editor.diagram.tables[0].y),
        (400.0, 300.0)
    );
    assert_eq!(editor.selected, Some(id));
    let start = editor.zoom.viewport_rect.min + Vec2::new(700.0, 500.0);
    let output = frame(&mut editor, vec![egui::Event::PointerMoved(start)]);
    assert_eq!(output.platform_output.cursor_icon, hand_cursor);
    frame(&mut editor, vec![button(start, true)]);
    for step in 1..=8 {
        let pos = start - Vec2::splat(step as f32);
        frame(&mut editor, vec![egui::Event::PointerMoved(pos)]);
        assert_eq!(
            editor.zoom.offset,
            Vec2::new(160.0, 70.0) + Vec2::splat(step as f32)
        );
    }
    let end = start - Vec2::splat(9.0);
    frame(
        &mut editor,
        vec![egui::Event::PointerMoved(end), button(end, false)],
    );
    assert_eq!(editor.zoom.offset, Vec2::new(169.0, 79.0));
    frame(
        &mut editor,
        vec![egui::Event::PointerMoved(end - Vec2::splat(10.0))],
    );
    assert_eq!(editor.zoom.offset, Vec2::new(169.0, 79.0));
    assert_eq!(editor.selected_tables, HashSet::from([id]));
    let pointer = editor.zoom.viewport_rect.min + Vec2::new(300.0, 250.0);
    let before =
        (editor.zoom.offset + (pointer - editor.zoom.viewport_rect.min)) / editor.zoom.scale;
    frame(
        &mut editor,
        vec![
            egui::Event::PointerMoved(pointer),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, 120.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    assert!(editor.zoom.scale > 1.0);
    frame(&mut editor, vec![]);
    let after =
        (editor.zoom.offset + (pointer - editor.zoom.viewport_rect.min)) / editor.zoom.scale;
    assert!(
        (before - after).length() < 1.0,
        "before {before:?}, after {after:?}"
    );
    frame(
        &mut editor,
        vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, -120.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!((editor.zoom.scale - 1.0).abs() < 0.0001);
    frame(&mut editor, vec![]);
    let after =
        (editor.zoom.offset + (pointer - editor.zoom.viewport_rect.min)) / editor.zoom.scale;
    assert!((before - after).length() < 1.0);
    let scale = editor.zoom.scale;
    let output = frame(
        &mut editor,
        vec![
            egui::Event::PointerMoved(Pos2::new(895.0, 695.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, 120.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    assert_eq!(editor.zoom.scale, scale);
    assert_ne!(output.platform_output.cursor_icon, egui::CursorIcon::None);
    editor.set_tool(Tool::Select);
    let output = frame(&mut editor, vec![egui::Event::PointerMoved(pointer)]);
    assert_ne!(output.platform_output.cursor_icon, egui::CursorIcon::None);
}

#[test]
fn diagram_round_trips_and_validates() {
    let mut diagram = Diagram::new();
    let first = diagram.add_table();
    let second = diagram.add_table();
    let from_column = diagram.tables[0].columns[0].id;
    let to_column = diagram.tables[1].columns[0].id;
    let id = diagram.id();
    diagram.relationships.push(Relationship {
        id,
        from_table: first,
        from_column,
        to_table: second,
        to_column,
        foreign_key: None,
    });
    let json = serde_json::to_string(&diagram).unwrap();
    let decoded: Diagram = serde_json::from_str(&json).unwrap();
    assert!(decoded.validate().is_ok());
    assert_eq!(decoded.relationships.len(), 1);
    assert!(relationship_points(&decoded, &decoded.relationships[0], Pos2::ZERO).is_some());
}
