use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, Vec2};

pub(super) fn design_tab(ui: &mut egui::Ui, title: &str, active: bool) -> egui::Response {
    let text_style = egui::TextStyle::Button.resolve(ui.style());
    let text = ui.painter().layout_no_wrap(
        title.to_owned(),
        text_style,
        ui.visuals().strong_text_color(),
    );
    let size = Vec2::new(text.size().x + 32.0, text.size().y + 16.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let frame = ui.visuals().panel_fill;
    let fill = if active {
        frame
    } else if response.hovered() {
        ui.visuals().widgets.hovered.bg_fill
    } else {
        ui.visuals().widgets.inactive.bg_fill
    };
    let radius = CornerRadius {
        nw: 5,
        ne: 5,
        sw: 0,
        se: 0,
    };
    ui.painter().rect_filled(rect, radius, fill);
    let border = Stroke::new(1.0_f32, ui.visuals().widgets.noninteractive.bg_stroke.color);
    let top = rect.top() + 0.5;
    ui.painter().add(egui::Shape::line(
        vec![
            Pos2::new(rect.left() + 0.5, rect.bottom()),
            Pos2::new(rect.left() + 0.5, top + 5.0),
            Pos2::new(rect.left() + 5.0, top),
            Pos2::new(rect.right() - 5.0, top),
            Pos2::new(rect.right() - 0.5, top + 5.0),
            Pos2::new(rect.right() - 0.5, rect.bottom()),
        ],
        border,
    ));
    if active {
        ui.painter().line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(2.0_f32, frame),
        );
    }
    ui.painter().galley(
        rect.center() - text.size() / 2.0,
        text,
        ui.visuals().strong_text_color(),
    );
    response
}

pub(super) fn tab_strip(ui: &mut egui::Ui, active: &mut super::DesignTab) {
    let height = ui.text_style_height(&egui::TextStyle::Button) + 22.0;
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
    let tab_rect = Rect::from_min_max(strip.min + Vec2::new(8.0, 6.0), strip.max);
    ui.scope_builder(egui::UiBuilder::new().max_rect(tab_rect), |ui| {
        ui.horizontal(|ui| {
            if design_tab(ui, "Logical design", *active == super::DesignTab::Logical).clicked() {
                *active = super::DesignTab::Logical;
            }
            if design_tab(ui, "Columnar", *active == super::DesignTab::Columnar).clicked() {
                *active = super::DesignTab::Columnar;
            }
        });
    });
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
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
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
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::LineSegment { points, .. } if points[0] == tab_rect.left_bottom() && points[1] == tab_rect.right_bottom())));
        assert!(clicked);
    }
}
