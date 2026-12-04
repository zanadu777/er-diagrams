use super::*;
use crate::storage::KeyStyle;

pub(super) fn draw_marker(
    painter: &egui::Painter,
    origin: Pos2,
    scale: f32,
    style: KeyStyle,
    primary: bool,
    foreign: bool,
) {
    if style == KeyStyle::Text {
        let marker = match (primary, foreign) {
            (true, true) => "PK/FK",
            (true, false) => "PK",
            (false, true) => "FK",
            _ => "",
        };
        painter.text(
            origin,
            egui::Align2::LEFT_CENTER,
            marker,
            egui::FontId::proportional(10.0 * scale),
            Color32::from_rgb(175, 130, 45),
        );
        return;
    }
    if primary {
        draw_key(
            painter,
            origin,
            scale,
            true,
            Color32::from_rgb(195, 145, 30),
        );
    }
    if foreign {
        draw_key(
            painter,
            origin + Vec2::new(if primary { 15.0 } else { 0.0 }, 0.0) * scale,
            scale,
            false,
            Color32::from_rgb(45, 120, 200),
        );
    }
}

fn draw_key(painter: &egui::Painter, origin: Pos2, scale: f32, vertical: bool, color: Color32) {
    let point = |along: f32, across: f32| {
        origin
            + if vertical {
                Vec2::new(5.0 + across, -5.0 + along)
            } else {
                Vec2::new(4.0 + along, across)
            } * scale
    };
    let stroke = Stroke::new(1.7_f32 * scale, color);
    painter.circle_stroke(point(0.0, 0.0), 3.2 * scale, stroke);
    painter.line_segment([point(3.2, 0.0), point(12.0, 0.0)], stroke);
    for along in [8.0, 11.5] {
        painter.line_segment([point(along, 0.0), point(along, 3.0)], stroke);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_style_preserves_existing_markers() {
        let ctx = egui::Context::default();
        for (primary, foreign, expected) in [
            (true, false, "PK"),
            (false, true, "FK"),
            (true, true, "PK/FK"),
        ] {
            let output = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    draw_marker(
                        ui.painter(),
                        Pos2::new(100.0, 100.0),
                        1.0,
                        KeyStyle::Text,
                        primary,
                        foreign,
                    );
                });
            });
            assert!(output.shapes.iter().any(|shape| matches!(
                &shape.shape,
                egui::Shape::Text(text) if text.galley.job.text == expected
            )));
        }
    }

    #[test]
    fn icons_have_correct_color_orientation_and_fit_marker_space_at_all_scales() {
        let ctx = egui::Context::default();
        for scale in [0.125, 1.0, 8.0] {
            for (primary, foreign) in [(false, false), (true, false), (false, true), (true, true)] {
                let origin = Pos2::new(100.0, 150.0);
                let output = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        draw_marker(
                            ui.painter(),
                            origin,
                            scale,
                            KeyStyle::Icon,
                            primary,
                            foreign,
                        );
                    });
                });
                let circles: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Circle(circle) => Some(circle),
                        _ => None,
                    })
                    .collect();
                assert_eq!(circles.len(), usize::from(primary) + usize::from(foreign));
                let lines: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::LineSegment { points, stroke } => Some((points, stroke)),
                        _ => None,
                    })
                    .collect();
                assert_eq!(lines.len(), circles.len() * 3);
                for (points, stroke) in lines {
                    if stroke.color == Color32::from_rgb(195, 145, 30) {
                        assert!(primary);
                        // The long segment is the vertical primary-key shaft.
                        if points[0].distance(points[1]) > 5.0 * scale {
                            assert_eq!(points[0].x, points[1].x);
                        }
                    } else {
                        assert_eq!(stroke.color, Color32::from_rgb(45, 120, 200));
                        assert!(foreign);
                        if points[0].distance(points[1]) > 5.0 * scale {
                            assert_eq!(points[0].y, points[1].y);
                        }
                    }
                    for point in points {
                        assert!(point.x >= origin.x && point.x < origin.x + 37.0 * scale);
                        assert!((point.y - origin.y).abs() < ROW_HEIGHT / 2.0 * scale);
                    }
                }
            }
        }
    }
}
