use eframe::egui::{self, Stroke, Vec2};

pub fn trash_button(ui: &mut egui::Ui, description: &str) -> egui::Response {
    let response = ui.add(
        egui::Button::new("")
            .min_size(Vec2::splat(20.0))
            .sense(egui::Sense::click()),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(
        egui::Role::Button, ui.is_enabled(), description,
    ));
    if ui.is_rect_visible(response.rect) {
        let visuals = ui.style().interact(&response);
        let stroke = Stroke::new(1.2, visuals.fg_stroke.color);
        let center = response.rect.center();
        let point = |x, y| center + Vec2::new(x, y);
        ui.painter().line_segment([point(-5.0, -3.0), point(5.0, -3.0)], stroke);
        ui.painter().line_segment([point(-2.0, -5.0), point(2.0, -5.0)], stroke);
        ui.painter().add(egui::Shape::line(vec![
            point(-4.0, -3.0), point(-3.0, 5.0), point(3.0, 5.0), point(4.0, -3.0),
        ], stroke));
        for x in [-1.5, 1.5] {
            ui.painter().line_segment([point(x, -1.0), point(x, 3.0)], stroke);
        }
    }
    response.on_hover_text(description)
}
