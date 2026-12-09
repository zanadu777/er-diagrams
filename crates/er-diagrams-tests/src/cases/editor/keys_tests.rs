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
