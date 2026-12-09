use super::canvas::{selection_bounds, table_rect};
use super::*;

pub const MIN_ZOOM: f32 = 0.001;
pub const MAX_ZOOM: f32 = 8.0;
pub const FIT_PADDING: f32 = 40.0;
pub const PRESETS: [(&str, f32); 10] = [
    ("800%", 8.0),
    ("400%", 4.0),
    ("200%", 2.0),
    ("150%", 1.5),
    ("100%", 1.0),
    ("66.67%", 2.0 / 3.0),
    ("50%", 0.5),
    ("33.33%", 1.0 / 3.0),
    ("25%", 0.25),
    ("12.5%", 0.125),
];

pub struct ZoomState {
    pub scale: f32,
    pub viewport: Vec2,
    pub offset: Vec2,
    pub requested_offset: Option<Vec2>,
    pub viewport_rect: Rect,
    pub canvas_size: Vec2,
}

impl Default for ZoomState {
    fn default() -> Self {
        Self {
            scale: 1.0,
            viewport: Vec2::ZERO,
            offset: Vec2::ZERO,
            requested_offset: None,
            viewport_rect: Rect::NOTHING,
            canvas_size: CANVAS_SIZE,
        }
    }
}

impl ZoomState {
    pub fn expand_canvas(&mut self, diagram: &Diagram, routes: &routing::RouteCache) {
        if let Some(bounds) = diagram_bounds(diagram, routes) {
            self.canvas_size = self
                .canvas_size
                .max(bounds.max.to_vec2() + Vec2::splat(300.0));
        }
        let offset = self.requested_offset.unwrap_or(self.offset);
        self.canvas_size = self.canvas_size.max((offset + self.viewport) / self.scale);
    }

    pub fn set_scale(&mut self, scale: f32) {
        let center = (self.offset + self.viewport / 2.0) / self.scale;
        self.set_view(scale, center);
    }

    pub fn set_view(&mut self, scale: f32, center: Vec2) {
        self.scale = scale.clamp(MIN_ZOOM, MAX_ZOOM);
        self.requested_offset = Some(
            (center * self.scale - self.viewport / 2.0)
                .max(Vec2::ZERO)
                .min((self.canvas_size * self.scale - self.viewport).max(Vec2::ZERO)),
        );
    }

    pub fn zoom_at(&mut self, scale: f32, pointer: Vec2) {
        let current_offset = self.requested_offset.unwrap_or(self.offset);
        let anchor = (current_offset + pointer) / self.scale;
        self.scale = scale.clamp(MIN_ZOOM, MAX_ZOOM);
        self.requested_offset = Some(
            (anchor * self.scale - pointer)
                .max(Vec2::ZERO)
                .min((self.canvas_size * self.scale - self.viewport).max(Vec2::ZERO)),
        );
    }

    pub fn pan(&mut self, delta: Vec2) {
        self.requested_offset = Some(
            (self.requested_offset.unwrap_or(self.offset) - delta)
                .max(Vec2::ZERO)
                .min((self.canvas_size * self.scale - self.viewport).max(Vec2::ZERO)),
        );
    }

    pub fn fit(&mut self, bounds: Rect) {
        if self.viewport.x <= 0.0 || self.viewport.y <= 0.0 {
            return;
        }
        let available = (self.viewport - Vec2::splat(FIT_PADDING * 2.0)).max(Vec2::splat(1.0));
        let size = bounds.size().max(Vec2::splat(1.0));
        let scale = (available.x / size.x).min(available.y / size.y);
        self.set_view(scale, bounds.center().to_vec2());
    }
}

impl Editor {
    pub fn fit_all(&mut self) {
        if let Some(bounds) = diagram_bounds(&self.diagram, &self.route_cache) {
            self.zoom.fit(bounds);
        }
    }

    pub fn zoom_control(&mut self, ui: &mut egui::Ui) {
        let original_positions = self.begin_columnar();
        self.route_cache.update(&self.diagram, ui.ctx());
        self.zoom.expand_canvas(&self.diagram, &self.route_cache);
        let all_bounds = diagram_bounds(&self.diagram, &self.route_cache);
        let selected_bounds = selection_bounds(&self.diagram, &self.selected_tables);
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("canvas_zoom_selector")
                .selected_text(format!("{:.2}%", self.zoom.scale * 100.0))
                .width(78.0)
                .show_ui(ui, |ui| {
                    for (label, scale) in PRESETS {
                        if ui
                            .selectable_label((self.zoom.scale - scale).abs() < 0.0001, label)
                            .clicked()
                        {
                            self.zoom.set_scale(scale);
                        }
                    }
                    ui.separator();
                    if ui
                        .add_enabled(all_bounds.is_some(), egui::Button::new("Fit all"))
                        .clicked()
                    {
                        if let Some(bounds) = all_bounds {
                            self.zoom.fit(bounds);
                        }
                    }
                    if ui
                        .add_enabled(
                            selected_bounds.is_some(),
                            egui::Button::new("Fit selection"),
                        )
                        .clicked()
                    {
                        if let Some(bounds) = selected_bounds {
                            self.zoom.fit(bounds);
                        }
                    }
                });
        });
        self.end_columnar(original_positions);
    }
}

pub fn diagram_bounds(diagram: &Diagram, routes: &routing::RouteCache) -> Option<Rect> {
    let mut bounds = diagram
        .tables
        .iter()
        .map(table_rect)
        .reduce(|a, b| a.union(b))?;
    for relationship in &diagram.relationships {
        if let Some(path) = routes.path(diagram, relationship)
            .or_else(|| routing::fallback(diagram, relationship)) {
            for point in path {
                bounds.extend_with(point - Vec2::splat(20.0));
                bounds.extend_with(point + Vec2::splat(20.0));
            }
        }
    }
    Some(bounds)
}
