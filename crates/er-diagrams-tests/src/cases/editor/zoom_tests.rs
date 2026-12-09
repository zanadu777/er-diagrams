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
        let _ = crate::editor::test_frame(
            &ctx,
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
