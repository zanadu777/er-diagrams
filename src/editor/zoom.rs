use super::canvas::{selection_bounds, table_rect};
use super::*;

const MIN_ZOOM: f32 = 0.001;
const MAX_ZOOM: f32 = 8.0;
const FIT_PADDING: f32 = 40.0;
const PRESETS: [(&str, f32); 10] = [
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

pub(super) struct ZoomState {
    pub(super) scale: f32,
    pub(super) viewport: Vec2,
    pub(super) offset: Vec2,
    pub(super) requested_offset: Option<Vec2>,
    pub(super) viewport_rect: Rect,
    pub(super) canvas_size: Vec2,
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
    pub(super) fn expand_canvas(&mut self, diagram: &Diagram, routes: &routing::RouteCache) {
        if let Some(bounds) = diagram_bounds(diagram, routes) {
            self.canvas_size = self
                .canvas_size
                .max(bounds.max.to_vec2() + Vec2::splat(300.0));
        }
        let offset = self.requested_offset.unwrap_or(self.offset);
        self.canvas_size = self.canvas_size.max((offset + self.viewport) / self.scale);
    }

    fn set_scale(&mut self, scale: f32) {
        let center = (self.offset + self.viewport / 2.0) / self.scale;
        self.set_view(scale, center);
    }

    fn set_view(&mut self, scale: f32, center: Vec2) {
        self.scale = scale.clamp(MIN_ZOOM, MAX_ZOOM);
        self.requested_offset = Some(
            (center * self.scale - self.viewport / 2.0)
                .max(Vec2::ZERO)
                .min((self.canvas_size * self.scale - self.viewport).max(Vec2::ZERO)),
        );
    }

    pub(super) fn zoom_at(&mut self, scale: f32, pointer: Vec2) {
        let current_offset = self.requested_offset.unwrap_or(self.offset);
        let anchor = (current_offset + pointer) / self.scale;
        self.scale = scale.clamp(MIN_ZOOM, MAX_ZOOM);
        self.requested_offset = Some(
            (anchor * self.scale - pointer)
                .max(Vec2::ZERO)
                .min((self.canvas_size * self.scale - self.viewport).max(Vec2::ZERO)),
        );
    }

    pub(super) fn pan(&mut self, delta: Vec2) {
        self.requested_offset = Some(
            (self.requested_offset.unwrap_or(self.offset) - delta)
                .max(Vec2::ZERO)
                .min((self.canvas_size * self.scale - self.viewport).max(Vec2::ZERO)),
        );
    }

    fn fit(&mut self, bounds: Rect) {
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
    pub(super) fn zoom_control(&mut self, ui: &mut egui::Ui) {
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

fn diagram_bounds(diagram: &Diagram, routes: &routing::RouteCache) -> Option<Rect> {
    let mut bounds = diagram
        .tables
        .iter()
        .map(table_rect)
        .reduce(|a, b| a.union(b))?;
    for relationship in &diagram.relationships {
        if let Some(path) = routes.path(diagram, relationship) {
            for point in path {
                bounds.extend_with(point - Vec2::splat(20.0));
                bounds.extend_with(point + Vec2::splat(20.0));
            }
        }
    }
    Some(bounds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_beyond_initial_canvas_expands_and_fit_reaches_the_tables() {
        let mut diagram = Diagram::new();
        let id = diagram.add_table();
        super::super::canvas::move_selection(
            &mut diagram,
            &HashSet::from([id]),
            Vec2::new(5000.0, 4000.0),
        );
        assert!(diagram.tables[0].x > CANVAS_SIZE.x);
        assert!(diagram.tables[0].y > CANVAS_SIZE.y);
        let mut zoom = ZoomState {
            viewport: Vec2::new(800.0, 600.0),
            ..Default::default()
        };
        let routes = routing::RouteCache::default();
        zoom.expand_canvas(&diagram, &routes);
        let bounds = diagram_bounds(&diagram, &routes).unwrap();
        assert!(zoom.canvas_size.x > bounds.right());
        assert!(zoom.canvas_size.y > bounds.bottom());
        zoom.fit(bounds);
        let offset = zoom.requested_offset.unwrap();
        let min = bounds.min.to_vec2() * zoom.scale - offset;
        let max = bounds.max.to_vec2() * zoom.scale - offset;
        assert!(min.x >= 0.0 && min.y >= 0.0);
        assert!(max.x <= zoom.viewport.x && max.y <= zoom.viewport.y);
    }

    #[test]
    fn fit_and_presets_center_and_clamp() {
        let mut zoom = ZoomState {
            viewport: Vec2::new(800.0, 600.0),
            ..Default::default()
        };
        let bounds = Rect::from_min_max(Pos2::new(400.0, 300.0), Pos2::new(800.0, 500.0));
        zoom.fit(bounds);
        assert_eq!(zoom.scale, 1.8);
        assert_eq!(zoom.requested_offset, Some(Vec2::new(680.0, 420.0)));
        zoom.offset = zoom.requested_offset.unwrap();
        zoom.set_scale(1.0);
        assert_eq!(zoom.requested_offset, Some(Vec2::new(200.0, 100.0)));
        zoom.fit(Rect::from_min_size(Pos2::ZERO, Vec2::new(1.0, 1.0)));
        assert_eq!(zoom.scale, MAX_ZOOM);
    }

    #[test]
    fn pointer_zoom_and_pan_clamp_to_canvas_boundaries() {
        let mut zoom = ZoomState {
            viewport: Vec2::new(800.0, 600.0),
            offset: Vec2::new(200.0, 100.0),
            ..Default::default()
        };
        let pointer = Vec2::new(300.0, 200.0);
        let anchor = (zoom.offset + pointer) / zoom.scale;
        zoom.zoom_at(2.0, pointer);
        assert_eq!(
            (zoom.requested_offset.unwrap() + pointer) / zoom.scale,
            anchor
        );
        zoom.zoom_at(1.0, pointer);
        assert_eq!(zoom.requested_offset, Some(zoom.offset));
        zoom.pan(Vec2::splat(5000.0));
        assert_eq!(zoom.requested_offset, Some(Vec2::ZERO));
        zoom.pan(Vec2::splat(-5000.0));
        assert_eq!(zoom.requested_offset, Some(CANVAS_SIZE - zoom.viewport));
        zoom.zoom_at(0.0, pointer);
        assert_eq!(zoom.scale, MIN_ZOOM);
        assert_eq!(zoom.requested_offset, Some(Vec2::ZERO));
        zoom.zoom_at(f32::INFINITY, pointer);
        assert_eq!(zoom.scale, MAX_ZOOM);
    }

    #[test]
    fn fit_scrolls_to_tables_far_from_origin() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        let id = editor.diagram.add_table();
        editor.diagram.tables[0].x = 1600.0;
        editor.diagram.tables[0].y = 1200.0;
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor| {
            let _ = crate::editor::test_frame(&ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0))),
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
                },
            );
        };
        frame(&mut editor);
        let bounds = selection_bounds(&editor.diagram, &HashSet::from([id])).unwrap();
        editor.zoom.fit(bounds);
        frame(&mut editor);
        frame(&mut editor);
        let min = bounds.min.to_vec2() * editor.zoom.scale - editor.zoom.offset;
        let max = bounds.max.to_vec2() * editor.zoom.scale - editor.zoom.offset;
        assert!(min.x >= 0.0 && min.y >= 0.0, "minimum: {min:?}");
        assert!(
            max.x <= editor.zoom.viewport.x && max.y <= editor.zoom.viewport.y,
            "maximum {max:?}, viewport {:?}",
            editor.zoom.viewport
        );
    }

    #[test]
    fn fit_all_includes_self_link_route() {
        let mut diagram = Diagram::new();
        let table = diagram.add_table();
        diagram.link_tables(table, table).unwrap();
        let bounds = diagram_bounds(&diagram, &routing::RouteCache::default()).unwrap();
        assert!(bounds.right() >= table_rect(&diagram.tables[0]).right() + 35.0);
    }

    #[test]
    fn fit_can_zoom_below_the_smallest_preset_when_needed() {
        let mut zoom = ZoomState {
            viewport: Vec2::new(200.0, 200.0),
            ..Default::default()
        };
        zoom.fit(Rect::from_min_size(Pos2::ZERO, CANVAS_SIZE));
        assert!(zoom.scale < 0.125);
        assert!(CANVAS_SIZE.x * zoom.scale <= zoom.viewport.x);
    }
}
