use super::*;
use crate::editor::query::QueryStateTestExt;

fn design_tab(
    ui: &mut egui::Ui,
    title: &str,
    active: bool,
) -> egui::Response {
    tab(ui, title, active, false, TabKind::Logical).response
}

#[test]
fn selected_tab_bottom_matches_its_surface() {
    for (kind, expected) in [
        (TabKind::Logical, super::super::canvas::LOGICAL_BACKGROUND),
        (TabKind::Physical, super::super::canvas::PHYSICAL_BACKGROUND),
    ] {
        let ctx = egui::Context::default();
        let mut rect = Rect::NOTHING;
        let output = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
            egui::CentralPanel::default().show(root, |ui| {
                rect = tab(ui, "Design", true, false, kind).response.rect;
            });
        });
        assert!(output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::LineSegment { points, stroke }
                if points[0] == rect.left_bottom() + Vec2::new(1.0, 0.0)
                    && points[1] == rect.right_bottom() + Vec2::new(-1.0, 0.0)
                    && stroke.color == expected
        )));
    }
}

#[test]
fn selected_tabs_use_type_colors_and_inactive_tabs_are_flat() {
    let ctx = egui::Context::default();
    ctx.set_visuals(egui::Visuals::light());
    let mut queries = super::super::query::QueryState::default();
    let query = queries.open(crate::diagram::models::DatabaseSource::Sqlite {
        path: "test.db".into(),
    });
    for selected in [
        DesignTab::Logical,
        DesignTab::Columnar,
        DesignTab::Grid,
        DesignTab::Physical(0, 0),
        DesignTab::ViewDiagram(1),
        DesignTab::Query(query),
    ] {
        let mut active = selected;
        let output = crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 600.0))),
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    tab_strip(
                        ui,
                        &mut active,
                        &[true; 3],
                        &queries,
                        &[(DesignTab::Physical(0, 0), "Physical".into())],
                        &[(1, "View diagram".into(), true)],
                        &[],
                    );
                });
            },
        );
        let fills: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Path(path) if path.closed && path.points.len() == 6 => Some(path.fill),
                _ => None,
            })
            .collect();
        let expected = match selected {
            DesignTab::Physical(_, _) | DesignTab::ViewDiagram(_) => TabKind::Physical,
            DesignTab::Query(_) => TabKind::Query,
            _ => TabKind::Logical,
        }
        .selected_color(false);
        assert_eq!(fills, vec![expected], "only the active tab is filled");
        assert!(output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Rect(rect) if rect.fill == strip_color(false)
        )));
    }
}

#[test]
fn invalid_physical_tabs_use_error_color() {
    let ctx = egui::Context::default();
    ctx.set_visuals(egui::Visuals::light());
    let queries = super::super::query::QueryState::default();
    let mut active = DesignTab::Physical(0, 0);
    let errors = [(
        DesignTab::Physical(0, 0),
        "Customers.Name: Invalid SQL Server length".to_owned(),
    )];
    let output = crate::editor::test_frame(
        &ctx,
        egui::RawInput::default(),
        |root| {
            egui::CentralPanel::default().show(root, |ui| {
                tab_strip_with_errors(
                    ui,
                    &mut active,
                    &[false; 3],
                    &queries,
                    &[(DesignTab::Physical(0, 0), "Example: SQL Server physical".into())],
                    &[],
                    &[],
                    &errors,
                );
            });
        },
    );
    assert!(output.shapes.iter().any(|shape| matches!(
        &shape.shape,
        egui::Shape::Path(path)
            if path.closed
                && path.points.len() == 6
                && path.fill == egui::Color32::from_rgb(255, 190, 190)
    )));
}

#[test]
fn only_active_tabs_paint_and_accept_close_controls() {
    for title in [
        "Logical Model",
        "Columnar",
        "Logical grid",
        "Query 1",
        "Example: SQLite physical",
    ] {
        let ctx = egui::Context::default();
        let mut selected = false;
        let mut rect = Rect::NOTHING;
        let mut closed = false;
        let mut frame = |selected: bool, events| {
            crate::editor::test_frame(
                &ctx,
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        let output = tab(ui, title, selected, false, TabKind::Logical);
                        rect = output.response.rect;
                        closed = output.close;
                    });
                },
            )
        };
        let crosses = |output: &egui::FullOutput| {
            output
                .shapes
                .iter()
                .filter(|s| {
                    matches!(&s.shape, egui::Shape::LineSegment { points, .. }
                    if ((points[1].x - points[0].x).abs() - 7.0).abs() < 0.01
                    && ((points[1].y - points[0].y).abs() - 7.0).abs() < 0.01)
                })
                .count()
        };
        let output = frame(selected, vec![]);
        assert_eq!(crosses(&output), 0);
        selected = true;
        let output = frame(selected, vec![]);
        assert_eq!(crosses(&output), 2);
        drop(frame);
        let pos = close_button_center(rect);
        let pointer = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [
            vec![egui::Event::PointerMoved(pos), pointer(true)],
            vec![pointer(false)],
        ] {
            crate::editor::test_frame(
                &ctx,
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        closed = tab(ui, title, true, false, TabKind::Logical).close;
                    });
                },
            );
        }
        assert!(closed, "{title}");
    }
}

#[test]
fn closing_design_tabs_preserves_canvas_selection_and_reopens_existing_views() {
    let mut editor = Editor::new(Err("no settings".into()));
    let id = editor.diagram.add_table();
    editor.click_table(id);
    editor.diagram.tables[0].x = 120.0;
    editor.diagram.tables[0].y = 340.0;
    let before = serde_json::to_value(&editor.diagram).unwrap();
    editor.close_design_tab(DesignTab::Logical);
    assert_eq!(editor.active_tab, DesignTab::Columnar);
    editor.close_design_tab(DesignTab::Columnar);
    assert_eq!(editor.active_tab, DesignTab::Grid);
    editor.close_design_tab(DesignTab::Grid);
    assert_eq!(editor.active_tab, DesignTab::None);
    let ctx = egui::Context::default();
    let output = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
        editor.show_active_tab(root);
    });
    assert!(
        !output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(_)))
    );
    for tab in [DesignTab::Grid, DesignTab::Columnar, DesignTab::Logical] {
        editor.reopen_design_tab(tab);
        assert_eq!(editor.active_tab, tab);
        assert!(editor.design_tab_open(tab));
    }
    assert_eq!(serde_json::to_value(&editor.diagram).unwrap(), before);
    assert_eq!(editor.selected, Some(id));
    assert!(editor.selected_tables.contains(&id));
}

#[test]
fn view_menu_reopens_closed_design_views_with_pointer() {
    for (tab_id, title) in DESIGN_TABS {
        let ctx = egui::Context::default();
        let mut editor = Editor::new(Err("no settings".into()));
        editor.open_design_tabs = [false; 3];
        editor.active_tab = DesignTab::None;
        let frame = |editor: &mut Editor, events| {
            crate::editor::test_frame(
                &ctx,
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| editor.design_view_menu(ui));
                },
            )
        };
        let output = frame(&mut editor, vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == title => {
                    Some(t.pos + t.galley.size() / 2.0)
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
        frame(
            &mut editor,
            vec![egui::Event::PointerMoved(pos), pointer(true)],
        );
        frame(&mut editor, vec![pointer(false)]);
        assert_eq!(editor.active_tab, tab_id);
        assert!(editor.design_tab_open(tab_id));
        editor.active_tab = DesignTab::None;
        frame(&mut editor, vec![pointer(true)]);
        frame(&mut editor, vec![pointer(false)]);
        assert_eq!(
            editor.active_tab,
            DesignTab::None,
            "open views are disabled"
        );
    }
}

#[test]
fn tab_strip_closes_selected_design_with_pointer() {
    for (tab_id, title) in DESIGN_TABS {
        let ctx = egui::Context::default();
        let mut active = tab_id;
        let frame = |active: &mut DesignTab, events| {
            let mut close = None;
            let output = crate::editor::test_frame(
                &ctx,
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        close = tab_strip(
                            ui,
                            active,
                            &[true; 3],
                            &super::super::query::QueryState::default(),
                            &[],
                            &[],
                            &[],
                        );
                    });
                },
            );
            (output, close)
        };
        let (output, _) = frame(&mut active, vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == title => Some(Pos2::new(
                    t.pos.x + t.galley.size().x + 28.0,
                    t.pos.y + t.galley.size().y / 2.0,
                )),
                _ => None,
            })
            .unwrap();
        let pointer = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &mut active,
            vec![egui::Event::PointerMoved(pos), pointer(true)],
        );
        assert_eq!(
            frame(&mut active, vec![pointer(false)]).1,
            Some(TabCommand::Close { tabs: vec![tab_id], activate: None })
        );
        assert_eq!(active, tab_id);
    }
}

#[test]
fn tab_is_clickable_and_connected_to_surface() {
    let ctx = egui::Context::default();
    let mut tab_rect = Rect::NOTHING;
    let mut clicked = false;
    let run = |events: Vec<egui::Event>, tab_rect: &mut Rect, clicked: &mut bool| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    let response = design_tab(ui, "Logical Model", true);
                    *tab_rect = response.rect;
                    *clicked = response.clicked();
                });
            },
        )
    };
    let output = run(vec![], &mut tab_rect, &mut clicked);
    let position = tab_rect.center();
    let pointer = |pressed| egui::Event::PointerButton {
        pos: position,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = run(
        vec![egui::Event::PointerMoved(position), pointer(true)],
        &mut tab_rect,
        &mut clicked,
    );
    let _ = run(vec![pointer(false)], &mut tab_rect, &mut clicked);
    assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::LineSegment { points, .. } if points[0] == tab_rect.left_bottom() + Vec2::new(1.0, 0.0) && points[1] == tab_rect.right_bottom() + Vec2::new(-1.0, 0.0))));
    let paths: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Path(path) if path.points.len() == 6 => Some(path),
            _ => None,
        })
        .collect();
    assert!(paths.iter().any(|fill| {
        fill.closed
            && paths
                .iter()
                .any(|border| !border.closed && border.points == fill.points)
    }));
    assert!(clicked);
}

#[test]
fn tab_strip_is_compact_and_switches_between_tabs() {
    let ctx = egui::Context::default();
    let mut active = super::super::DesignTab::Logical;
    let frame = |active: &mut super::super::DesignTab, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    let _ = tab_strip(
                        ui,
                        active,
                        &[true; 3],
                        &super::super::query::QueryState::default(),
                        &[],
                        &[],
                        &[],
                    );
                });
            },
        )
    };
    fn label(shape: &egui::Shape, title: &str) -> Option<Rect> {
        match shape {
            egui::Shape::Text(text) if text.galley.text() == title => {
                Some(Rect::from_min_size(text.pos, text.galley.size()))
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| label(s, title)),
            _ => None,
        }
    }
    let output = frame(&mut active, vec![]);
    let find = |name| {
        output
            .shapes
            .iter()
            .find_map(|s| label(&s.shape, name))
            .unwrap()
    };
    let logical = find("Logical Model");
    let columnar = find("Columnar");
    let grid = find("Logical grid");
    let gap = TAB_BUTTON_GAP * 2.0 + TAB_BUTTON * 2.0 + TAB_PADDING;
    assert!((columnar.left() - logical.right() - gap).abs() < 1.0);
    assert!((grid.left() - columnar.right() - gap).abs() < 1.0);
    let pos = grid.center();
    let pointer = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = frame(
        &mut active,
        vec![egui::Event::PointerMoved(pos), pointer(true)],
    );
    let _ = frame(&mut active, vec![pointer(false)]);
    assert!(active == super::super::DesignTab::Grid);
}

#[test]
fn query_tab_close_control_is_clickable() {
    let ctx = egui::Context::default();
    let mut queries = super::super::query::QueryState::default();
    let id = queries.open(crate::diagram::models::DatabaseSource::Sqlite {
        path: "test.db".into(),
    });
    let mut active = super::super::DesignTab::Query(id);
    let frame = |active: &mut super::super::DesignTab, events| {
        let mut closed = None;
        let output = crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    closed = tab_strip(ui, active, &[true; 3], &queries, &[], &[], &[])
                });
            },
        );
        (output, closed)
    };
    let (output, _) = frame(&mut active, vec![]);
    let label = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "Query 1" => {
                Some(Rect::from_min_size(t.pos, t.galley.size()))
            }
            _ => None,
        })
        .unwrap();
    let pos = Pos2::new(label.right() + 28.0, label.center().y);
    let pointer = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = frame(
        &mut active,
        vec![egui::Event::PointerMoved(pos), pointer(true)],
    );
    let (_, closed) = frame(&mut active, vec![pointer(false)]);
    assert_eq!(
        closed,
        Some(TabCommand::Close { tabs: vec![DesignTab::Query(id)], activate: None })
    );
    assert!(active == super::super::DesignTab::Query(id));
}

#[test]
fn hovered_or_pinned_tabs_show_pin_and_close_buttons() {
    let ctx = egui::Context::default();
    ctx.set_visuals(egui::Visuals::light());
    let rect = std::cell::Cell::new(Rect::NOTHING);
    let output = std::cell::Cell::new(None);
    let frame = |pinned: bool, events: Vec<egui::Event>| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput { events, ..Default::default() },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    let tab = tab(ui, "Query 1", false, pinned, TabKind::Query);
                    rect.set(tab.response.rect);
                    output.set(Some((tab.close, tab.pin)));
                });
            },
        )
    };
    let crosses = |output: &egui::FullOutput| {
        output.shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::LineSegment { points, .. }
            if ((points[1].x - points[0].x).abs() - 7.0).abs() < 0.01
                && ((points[1].y - points[0].y).abs() - 7.0).abs() < 0.01)).count()
    };
    let pin_heads = |output: &egui::FullOutput| {
        let quads: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Path(path) if path.closed && path.points.len() == 4 => Some(path),
            _ => None,
        }).collect();
        assert!(quads.iter().all(|path| path.stroke.color == egui::epaint::ColorMode::Solid(icon_color(false))), "icons are grey, not black");
        assert!(quads.iter().all(|path| {
            let edge = path.points[1] - path.points[0];
            (edge.x.abs() - edge.y.abs()).abs() < 0.01
        }), "pins are tilted 45 degrees");
        (quads.len(), quads.iter().filter(|path| path.fill != egui::Color32::TRANSPARENT).count())
    };
    let idle = frame(false, vec![]);
    assert_eq!((crosses(&idle), pin_heads(&idle)), (0, (0, 0)));
    let pinned = frame(true, vec![]);
    assert_eq!((crosses(&pinned), pin_heads(&pinned)), (0, (2, 2)), "pinned tabs keep a filled pin");
    let hovered = frame(false, vec![egui::Event::PointerMoved(rect.get().center())]);
    assert_eq!((crosses(&hovered), pin_heads(&hovered)), (2, (2, 0)), "unpinned pins are hollow");
    let pos = pin_button_center(rect.get());
    let pointer = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(false, vec![egui::Event::PointerMoved(pos), pointer(true)]);
    frame(false, vec![pointer(false)]);
    assert_eq!(output.get(), Some((false, true)));
}

#[test]
fn pinned_tabs_lead_and_close_commands_skip_them() {
    use DesignTab::*;
    let order = ordered_tabs(vec![Logical, Columnar, Grid, Query(1), Query(2)], &[Query(2), Grid]);
    assert_eq!(order, vec![Query(2), Grid, Logical, Columnar, Query(1)]);
    let pinned = [Query(2), Grid];
    let targets = close_targets(&order, &pinned, 3);
    assert_eq!(targets.others, vec![Logical, Query(1)]);
    assert_eq!(targets.right, vec![Query(1)]);
    assert_eq!(targets.unpinned, vec![Logical, Columnar, Query(1)]);
    let targets = close_targets(&order, &pinned, 0);
    assert_eq!(targets.others, vec![Logical, Columnar, Query(1)]);
    assert_eq!(targets.right, vec![Logical, Columnar, Query(1)]);
}

#[test]
fn tab_commands_close_tabs_and_track_pins() {
    let mut editor = Editor::new(Err("no settings".into()));
    editor.apply_tab_command(TabCommand::TogglePin(DesignTab::Grid));
    editor.apply_tab_command(TabCommand::TogglePin(DesignTab::Columnar));
    assert_eq!(editor.pinned_tabs, vec![DesignTab::Grid, DesignTab::Columnar]);
    editor.apply_tab_command(TabCommand::TogglePin(DesignTab::Columnar));
    assert_eq!(editor.pinned_tabs, vec![DesignTab::Grid]);
    editor.active_tab = DesignTab::Logical;
    editor.apply_tab_command(TabCommand::Close {
        tabs: vec![DesignTab::Logical, DesignTab::Columnar],
        activate: Some(DesignTab::Grid),
    });
    assert_eq!(editor.open_design_tabs, [false, false, true]);
    assert_eq!(editor.active_tab, DesignTab::Grid);
    editor.apply_tab_command(TabCommand::Close { tabs: vec![DesignTab::Grid], activate: None });
    assert!(editor.pinned_tabs.is_empty(), "closed tabs lose their pin");
    assert_eq!(editor.active_tab, DesignTab::None);
}
