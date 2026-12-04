use super::*;
use crate::diagram::Notation;

pub(super) fn connection_style_selector(
    ui: &mut egui::Ui,
    style: &mut crate::diagram::ConnectionStyle,
) -> egui::Response {
    use crate::diagram::ConnectionStyle;
    egui::ComboBox::from_id_salt("connection_style")
        .selected_text(match style {
            ConnectionStyle::Orthogonal => "Orthogonal",
            ConnectionStyle::Straight => "Straight",
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(style, ConnectionStyle::Orthogonal, "Orthogonal");
            ui.selectable_value(style, ConnectionStyle::Straight, "Straight");
        })
        .response
        .on_hover_text("Straight connections may cross tables; self-links remain orthogonal.")
}

pub(super) struct LinkStyle {
    pub(super) identifying: bool,
    pub(super) optional_parent: bool,
    pub(super) many_children: bool,
}

pub(super) fn link_style(diagram: &Diagram, link: &Relationship) -> Option<LinkStyle> {
    let table = diagram.tables.iter().find(|t| t.id == link.from_table)?;
    let column = table.columns.iter().find(|c| c.id == link.from_column)?;
    Some(LinkStyle {
        identifying: column.primary_key,
        optional_parent: column.nullable && !column.primary_key,
        // Only a single-column primary key proves uniqueness in the current model.
        many_children: !column.primary_key
            || table.columns.iter().filter(|c| c.primary_key).count() != 1,
    })
}

pub(super) fn dependent_tables(diagram: &Diagram) -> HashSet<u64> {
    diagram
        .relationships
        .iter()
        .filter(|link| link_style(diagram, link).is_some_and(|style| style.identifying))
        .map(|link| link.from_table)
        .collect()
}

#[cfg(test)]
fn draw_link(
    painter: &egui::Painter,
    diagram: &Diagram,
    link: &Relationship,
    from: Pos2,
    to: Pos2,
    scale: f32,
) {
    let middle = if link.from_table == link.to_table {
        from.x + 35.0 * scale
    } else {
        (from.x + to.x) / 2.0
    };
    let points = [from, Pos2::new(middle, from.y), Pos2::new(middle, to.y), to];
    draw_route(painter, diagram, link, &points, scale);
}

pub(super) fn draw_route(
    painter: &egui::Painter,
    diagram: &Diagram,
    link: &Relationship,
    points: &[Pos2],
    scale: f32,
) {
    let Some(style) = link_style(diagram, link) else {
        return;
    };
    let Some(&from) = points.first() else {
        return;
    };
    let Some(&to) = points.last() else {
        return;
    };
    let stroke = Stroke::new(1.5_f32 * scale, Color32::from_gray(85));
    if style.identifying {
        painter.add(egui::Shape::line(points.to_vec(), stroke));
    } else {
        for pair in points.windows(2) {
            dashed_line(painter, pair[0], pair[1], scale, stroke);
        }
    }
    let from_direction = points.iter().skip(1).map(|p| *p - from)
        .find(|delta| delta.length_sq() > 0.0).unwrap_or(Vec2::X).normalized();
    let to_direction = points.iter().rev().skip(1).map(|p| *p - to)
        .find(|delta| delta.length_sq() > 0.0).unwrap_or(-Vec2::X).normalized();
    match diagram.notation {
        Notation::CrowsFoot => {
            crow_end(
                painter,
                from,
                from_direction,
                style.many_children,
                true,
                scale,
                stroke,
            );
            crow_end(
                painter,
                to,
                to_direction,
                false,
                style.optional_parent,
                scale,
                stroke,
            );
        }
        Notation::Idef1x => {
            painter.circle_filled(
                from + from_direction * 4.0 * scale,
                3.5 * scale,
                stroke.color,
            );
            if !style.many_children {
                painter.text(
                    from + (from_direction * 15.0 + Vec2::new(0.0, -9.0)) * scale,
                    egui::Align2::CENTER_BOTTOM,
                    "Z",
                    egui::FontId::proportional(11.0 * scale),
                    stroke.color,
                );
            }
            if style.optional_parent {
                let center = to + to_direction * 5.0 * scale;
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        center + Vec2::new(-4.0, 0.0) * scale,
                        center + Vec2::new(0.0, -4.0) * scale,
                        center + Vec2::new(4.0, 0.0) * scale,
                        center + Vec2::new(0.0, 4.0) * scale,
                    ],
                    Color32::from_rgb(250, 251, 252),
                    stroke,
                ));
            }
        }
    }
}

fn dashed_line(painter: &egui::Painter, from: Pos2, to: Pos2, scale: f32, stroke: Stroke) {
    let length = from.distance(to);
    if length == 0.0 {
        return;
    }
    let direction = (to - from) / length;
    let Some((start, end)) =
        visible_segment_offsets(from, to, painter.clip_rect().expand(stroke.width))
    else {
        return;
    };
    let step = 12.0 * scale;
    let mut offset = (start / step).floor() * step;
    while offset < end {
        painter.line_segment(
            [
                from + direction * offset,
                from + direction * (offset + 7.0 * scale).min(length),
            ],
            stroke,
        );
        offset += step;
    }
}

pub(super) fn visible_segment_offsets(from: Pos2, to: Pos2, clip: Rect) -> Option<(f32, f32)> {
    let length = from.distance(to);
    if length == 0.0 {
        return None;
    }
    let direction = (to - from) / length;
    let mut low = 0.0_f32;
    let mut high = length;
    for (origin, delta, min, max) in [
        (from.x, direction.x, clip.left(), clip.right()),
        (from.y, direction.y, clip.top(), clip.bottom()),
    ] {
        if delta == 0.0 {
            if origin < min || origin > max {
                return None;
            }
        } else {
            let a = (min - origin) / delta;
            let b = (max - origin) / delta;
            low = low.max(a.min(b));
            high = high.min(a.max(b));
        }
    }
    (low < high).then_some((low, high))
}

fn crow_end(
    painter: &egui::Painter,
    tip: Pos2,
    direction: Vec2,
    many: bool,
    optional: bool,
    scale: f32,
    stroke: Stroke,
) {
    let perpendicular = Vec2::new(-direction.y, direction.x);
    let point = |x, y| tip + (direction * x + perpendicular * y) * scale;
    if many {
        for y in [-5.0, 0.0, 5.0] {
            painter.line_segment([point(0.0, y), point(10.0, 0.0)], stroke);
        }
    } else {
        painter.line_segment([point(5.0, -5.0), point(5.0, 5.0)], stroke);
    }
    if optional {
        painter.circle(
            point(17.0, 0.0),
            4.0 * scale,
            Color32::from_rgb(250, 251, 252),
            stroke,
        );
    } else {
        painter.line_segment([point(13.0, -5.0), point(13.0, 5.0)], stroke);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_dropdown_selects_straight() {
        let ctx = egui::Context::default();
        let mut style = crate::diagram::ConnectionStyle::Orthogonal;
        let mut rect = Rect::NOTHING;
        let run = |style: &mut crate::diagram::ConnectionStyle, rect: &mut Rect, events| {
            crate::editor::test_frame(&ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        *rect = connection_style_selector(ui, style).rect;
                    });
                },
            )
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        let _ = run(&mut style, &mut rect, vec![]);
        let pos = rect.center();
        let _ = run(&mut style, &mut rect, vec![egui::Event::PointerMoved(pos), button(pos, true)]);
        let _ = run(&mut style, &mut rect, vec![button(pos, false)]);
        let output = run(&mut style, &mut rect, vec![]);
        let pos = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Straight" =>
                Some(text.pos + text.galley.size() / 2.0),
            _ => None,
        }).expect("Straight dropdown option");
        let _ = run(&mut style, &mut rect, vec![egui::Event::PointerMoved(pos), button(pos, true)]);
        let _ = run(&mut style, &mut rect, vec![button(pos, false)]);
        assert!(style == crate::diagram::ConnectionStyle::Straight);
    }

    #[test]
    fn diagonal_notation_markers_follow_line_direction() {
        let mut diagram = Diagram::new();
        let parent = diagram.add_table();
        let child = diagram.add_table();
        diagram.link_tables(child, parent).unwrap();
        let link = &diagram.relationships[0];
        let ctx = egui::Context::default();
        let from = Pos2::new(100.0, 100.0);
        let to = Pos2::new(200.0, 200.0);
        let output = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
            egui::CentralPanel::default().show(root, |ui| {
                draw_route(ui.painter(), &diagram, link, &[from, to], 1.0);
            });
        });
        let diagonal_marker = from + Vec2::splat(10.0 / 2.0_f32.sqrt());
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::LineSegment { points, .. }
                if points[1].distance(diagonal_marker) < 0.01)));
        diagram.connection_style = crate::diagram::ConnectionStyle::Straight;
        let mut json = serde_json::to_value(&diagram).unwrap();
        let restored: Diagram = serde_json::from_value(json.clone()).unwrap();
        assert!(restored.connection_style == crate::diagram::ConnectionStyle::Straight);
        json.as_object_mut().unwrap().remove("connection_style");
        let legacy: Diagram = serde_json::from_value(json).unwrap();
        assert!(legacy.connection_style == crate::diagram::ConnectionStyle::Orthogonal);
    }

    #[test]
    fn visible_offsets_clip_long_segments_and_preserve_direction() {
        let clip = Rect::from_min_max(Pos2::new(100.0, 100.0), Pos2::new(200.0, 200.0));
        assert_eq!(
            visible_segment_offsets(Pos2::new(0.0, 150.0), Pos2::new(10000.0, 150.0), clip),
            Some((100.0, 200.0))
        );
        assert_eq!(
            visible_segment_offsets(Pos2::new(1000.0, 150.0), Pos2::new(0.0, 150.0), clip),
            Some((800.0, 900.0))
        );
        assert_eq!(
            visible_segment_offsets(Pos2::new(50.0, 0.0), Pos2::new(50.0, 1000.0), clip),
            None
        );
        assert_eq!(
            visible_segment_offsets(Pos2::new(150.0, 0.0), Pos2::new(150.0, 1000.0), clip),
            Some((100.0, 200.0))
        );
    }

    #[test]
    fn keys_and_nullable_foreign_keys_determine_link_style_and_dependency() {
        let mut diagram = Diagram::new();
        let parent = diagram.add_table();
        let child = diagram.add_table();
        diagram.link_tables(child, parent).unwrap();
        let link = diagram.relationships[0].clone();
        let style = link_style(&diagram, &link).unwrap();
        assert!(!style.identifying && !style.optional_parent && style.many_children);
        assert!(dependent_tables(&diagram).is_empty());
        diagram.tables[1].columns[1].nullable = true;
        assert!(link_style(&diagram, &link).unwrap().optional_parent);
        diagram.tables[1].columns[1].primary_key = true;
        diagram.tables[1].columns[1].nullable = false;
        assert!(link_style(&diagram, &link).unwrap().many_children);
        assert_eq!(dependent_tables(&diagram), HashSet::from([child]));
        diagram.tables[1].columns[0].primary_key = false;
        let style = link_style(&diagram, &link).unwrap();
        assert!(style.identifying && !style.many_children);
    }

    #[test]
    fn both_notations_render_optional_self_links_at_multiple_scales() {
        let mut diagram = Diagram::new();
        let table = diagram.add_table();
        diagram.link_tables(table, table).unwrap();
        diagram.tables[0].columns[1].nullable = true;
        let ctx = egui::Context::default();
        for notation in [Notation::Idef1x, Notation::CrowsFoot] {
            diagram.notation = notation;
            for scale in [0.125, 1.0, 8.0] {
                let output = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        draw_link(
                            ui.painter(),
                            &diagram,
                            &diagram.relationships[0],
                            Pos2::new(100.0, 100.0),
                            Pos2::new(100.0, 160.0),
                            scale,
                        );
                    });
                });
                let circles = output
                    .shapes
                    .iter()
                    .filter(|s| matches!(s.shape, egui::Shape::Circle(_)))
                    .count();
                assert!(circles > 0);
                if notation == Notation::Idef1x {
                    assert!(output.shapes.iter().any(|s| matches!(&s.shape,
                                egui::Shape::Path(path) if path.closed)));
                }
            }
        }
    }

    #[test]
    fn notation_is_saved_and_legacy_files_default_to_crows_foot() {
        let mut diagram = Diagram::new();
        diagram.notation = Notation::Idef1x;
        let mut json = serde_json::to_value(&diagram).unwrap();
        let restored: Diagram = serde_json::from_value(json.clone()).unwrap();
        assert!(restored.notation == Notation::Idef1x);
        json.as_object_mut().unwrap().remove("notation");
        let legacy: Diagram = serde_json::from_value(json).unwrap();
        assert!(legacy.notation == Notation::CrowsFoot);
    }
}
