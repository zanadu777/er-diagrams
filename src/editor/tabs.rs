use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};

pub(super) fn design_tab(ui: &mut egui::Ui, title: &str, active: bool) -> egui::Response {
    tab(ui, title, active, false).0
}

fn tab(ui: &mut egui::Ui, title: &str, active: bool, close: bool) -> (egui::Response, bool) {
    let text_style = egui::TextStyle::Button.resolve(ui.style());
    let text = ui.painter().layout_no_wrap(
        title.to_owned(),
        text_style,
        ui.visuals().strong_text_color(),
    );
    let size = Vec2::new(
        text.size().x + 20.0 + if close { 20.0 } else { 0.0 },
        text.size().y + 8.0,
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let frame = ui.visuals().panel_fill;
    let fill = if active {
        frame
    } else if response.hovered() {
        ui.visuals().widgets.hovered.bg_fill
    } else {
        if ui.visuals().dark_mode {
            Color32::from_rgb(46, 60, 72)
        } else {
            Color32::from_rgb(220, 234, 245)
        }
    };
    let border = Stroke::new(1.0_f32, ui.visuals().widgets.noninteractive.bg_stroke.color);
    let top = rect.top() + 0.5;
    let outline = vec![
        Pos2::new(rect.left() + 0.5, rect.bottom()),
        Pos2::new(rect.left() + 0.5, top + 5.0),
        Pos2::new(rect.left() + 5.0, top),
        Pos2::new(rect.right() - 5.0, top),
        Pos2::new(rect.right() - 0.5, top + 5.0),
        Pos2::new(rect.right() - 0.5, rect.bottom()),
    ];
    ui.painter().add(egui::Shape::convex_polygon(
        outline.clone(),
        fill,
        Stroke::NONE,
    ));
    if active || response.hovered() {
        ui.painter().add(egui::Shape::line(outline, border));
    }
    if active {
        ui.painter().line_segment(
            [
                rect.left_bottom() + Vec2::new(1.0, 0.0),
                rect.right_bottom() - Vec2::new(1.0, 0.0),
            ],
            Stroke::new(2.0_f32, frame),
        );
    }
    ui.painter().galley(
        rect.center() - text.size() / 2.0 - Vec2::new(if close { 10.0 } else { 0.0 }, 0.0),
        text,
        ui.visuals().strong_text_color(),
    );
    let mut closed = false;
    if close {
        let close_rect = Rect::from_center_size(
            Pos2::new(rect.right() - 13.0, rect.center().y),
            Vec2::splat(16.0),
        );
        let close_response = ui
            .interact(close_rect, response.id.with("close"), Sense::click())
            .on_hover_text("Close query");
        if close_response.hovered() {
            ui.painter()
                .rect_filled(close_rect, 3.0, ui.visuals().widgets.hovered.bg_fill);
        }
        let stroke = Stroke::new(1.3, ui.visuals().strong_text_color());
        let center = close_rect.center();
        ui.painter().line_segment(
            [center + Vec2::new(-3.5, -3.5), center + Vec2::new(3.5, 3.5)],
            stroke,
        );
        ui.painter().line_segment(
            [center + Vec2::new(-3.5, 3.5), center + Vec2::new(3.5, -3.5)],
            stroke,
        );
        closed = close_response.clicked();
    }
    (response, closed)
}

pub(super) fn tab_strip(
    ui: &mut egui::Ui,
    active: &mut super::DesignTab,
    queries: &super::query::QueryState,
) -> Option<u64> {
    let active_id = egui::Id::unique("last_visible_design_tab");
    let changed = ui.ctx().data_mut(|data| {
        let changed = data.get_temp::<super::DesignTab>(active_id) != Some(*active);
        data.insert_temp(active_id, *active);
        changed
    });
    let height = ui.text_style_height(&egui::TextStyle::Button) + 10.0;
    let (strip, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let fill = if ui.visuals().dark_mode {
        Color32::from_rgb(46, 60, 72)
    } else {
        Color32::from_rgb(220, 234, 245)
    };
    ui.painter().rect_filled(strip, 0.0, fill);
    ui.painter().line_segment(
        [strip.left_bottom(), strip.right_bottom()],
        Stroke::new(1.0_f32, ui.visuals().widgets.noninteractive.bg_stroke.color),
    );
    let tab_rect = Rect::from_min_max(strip.min + Vec2::new(2.0, 2.0), strip.max);
    let mut close_query = None;
    ui.scope_builder(egui::UiBuilder::new().max_rect(tab_rect), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.spacing_mut().scroll = egui::style::ScrollStyle::floating();
        egui::ScrollArea::horizontal()
            .id_salt("design_tab_scroll")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if design_tab(ui, "Logical design", *active == super::DesignTab::Logical)
                        .clicked()
                    {
                        *active = super::DesignTab::Logical;
                    }
                    if design_tab(ui, "Columnar", *active == super::DesignTab::Columnar).clicked() {
                        *active = super::DesignTab::Columnar;
                    }
                    if design_tab(ui, "Logical grid", *active == super::DesignTab::Grid).clicked() {
                        *active = super::DesignTab::Grid;
                    }
                    for (id, name) in queries.tabs() {
                        let selected = *active == super::DesignTab::Query(id);
                        let (response, close) = tab(ui, &name, selected, true);
                        if changed && selected {
                            response.scroll_to_me(Some(egui::Align::RIGHT));
                        }
                        if close {
                            close_query = Some(id);
                        } else if response.clicked() {
                            *active = super::DesignTab::Query(id);
                        }
                    }
                });
            });
    });
    close_query
}

#[cfg(test)]
mod tests {
    use super::*;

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
                        let response = design_tab(ui, "Logical design", true);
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
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::LineSegment { points, .. } if points[0] == tab_rect.left_bottom() + Vec2::new(1.0, 0.0) && points[1] == tab_rect.right_bottom() - Vec2::new(1.0, 0.0))));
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
                        let _ = tab_strip(ui, active, &super::super::query::QueryState::default());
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
        let logical = find("Logical design");
        let columnar = find("Columnar");
        let grid = find("Logical grid");
        assert!((columnar.left() - logical.right() - 20.0).abs() < 1.0);
        assert!((grid.left() - columnar.right() - 20.0).abs() < 1.0);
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
                    egui::CentralPanel::default()
                        .show(root, |ui| closed = tab_strip(ui, active, &queries));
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
        let pos = Pos2::new(label.right() + 10.0, label.center().y);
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
        assert_eq!(closed, Some(id));
        assert!(active == super::super::DesignTab::Query(id));
    }
}
