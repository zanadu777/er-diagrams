use super::*;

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
