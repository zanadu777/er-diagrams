use super::*;

pub(super) fn pan_cursor(ctx: &egui::Context, position: Pos2) {
    // Windows maps the native grab cursor to a four-way arrow.
    ctx.set_cursor_icon(egui::CursorIcon::None);
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::unique("pan_cursor"),
    ));
    let origin = position - Vec2::new(12.0, 17.0);
    let point = |x, y| origin + Vec2::new(x, y);
    let fingers = [
        (point(5.5, 6.5), point(6.5, 19.0)),
        (point(10.5, 3.5), point(10.5, 18.0)),
        (point(15.5, 4.5), point(15.0, 18.0)),
        (point(20.0, 8.0), point(19.0, 20.0)),
        (point(1.5, 16.0), point(8.0, 24.0)),
    ];
    let dark = Color32::from_gray(35);
    let light = Color32::WHITE;
    for (start, end) in fingers {
        painter.line_segment([start, end], Stroke::new(6.0_f32, dark));
        painter.circle_filled(start, 3.0, dark);
        painter.circle_filled(end, 3.0, dark);
    }
    painter.rect_filled(
        Rect::from_min_max(point(8.0, 23.0), point(19.0, 32.0)),
        2.0,
        dark,
    );
    painter.add(egui::Shape::ellipse_filled(
        point(12.5, 22.0),
        Vec2::new(10.0, 8.0),
        dark,
    ));
    for (start, end) in fingers {
        painter.line_segment([start, end], Stroke::new(4.0_f32, light));
        painter.circle_filled(start, 2.0, light);
        painter.circle_filled(end, 2.0, light);
    }
    painter.rect_filled(
        Rect::from_min_max(point(9.5, 23.0), point(17.5, 30.5)),
        1.0,
        light,
    );
    painter.add(egui::Shape::ellipse_filled(
        point(12.5, 22.0),
        Vec2::new(8.5, 6.5),
        light,
    ));
}
