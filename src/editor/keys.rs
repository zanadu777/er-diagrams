use super::*;
use crate::storage::KeyStyle;

pub fn draw_marker(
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

pub fn draw_key(painter: &egui::Painter, origin: Pos2, scale: f32, vertical: bool, color: Color32) {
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
