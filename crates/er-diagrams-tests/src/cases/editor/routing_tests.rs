use super::*;

#[test]
fn composite_hit_testing_only_targets_visible_connectors() {
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    let id = diagram.id();
    let mut key = diagram.tables[0].columns[0].clone();
    key.id = id;
    key.name = "tenant_id".into();
    diagram.tables[0].columns.push(key);
    diagram.link_tables(child, parent).unwrap();
    let hidden = diagram.relationships[0].id;
    let visible = diagram.relationships[1].id;
    let mut cache = RouteCache::default();
    wait_for_routes(&mut cache, &diagram, &egui::Context::default());
    cache.paths.insert(hidden, vec![Pos2::new(0.0, 10.0), Pos2::new(100.0, 10.0)]);
    cache.paths.insert(visible, vec![Pos2::new(0.0, 30.0), Pos2::new(100.0, 30.0)]);
    assert_eq!(super::super::canvas::relationship_at(&diagram, &cache, Pos2::new(50.0, 10.0), 2.0), None);
    assert_eq!(super::super::canvas::relationship_at(&diagram, &cache, Pos2::new(50.0, 30.0), 2.0), Some(visible));
    for link in &mut diagram.relationships {
        link.foreign_key.as_mut().unwrap().show_multiple_connectors = true;
    }
    assert_eq!(super::super::canvas::relationship_at(&diagram, &cache, Pos2::new(50.0, 10.0), 2.0), Some(hidden));
    for link in &mut diagram.relationships {
        link.foreign_key.as_mut().unwrap().show_multiple_connectors = false;
    }
    assert_eq!(super::super::canvas::relationship_at_filtered(&diagram, &cache, Pos2::new(50.0, 10.0), 2.0, &HashSet::from([visible])), Some(hidden));
}

#[test]
fn selected_endpoints_translate_the_visible_path_until_drag_finishes() {
    for style in [
        crate::diagram::ConnectionStyle::Orthogonal,
        crate::diagram::ConnectionStyle::Straight,
        crate::diagram::ConnectionStyle::Curved,
    ] {
        let mut diagram = Diagram::new();
        let a = diagram.add_table();
        let b = diagram.add_table();
        let obstacle = diagram.add_table();
        diagram.tables[0].x = 100.0;
        diagram.tables[0].y = 100.0;
        diagram.tables[1].x = 900.0;
        diagram.tables[1].y = 100.0;
        diagram.tables[2].x = 500.0;
        diagram.tables[2].y = 400.0;
        diagram.link_tables(a, b).unwrap();
        diagram.link_tables(a, a).unwrap();
        diagram.link_tables(b, obstacle).unwrap();
        diagram.connection_style = style;
        let ctx = egui::Context::default();
        let mut cache = RouteCache::default();
        wait_for_routes(&mut cache, &diagram, &ctx);
        let before: Vec<_> = diagram.relationships[..2].iter()
            .map(|link| cache.path(&diagram, link).unwrap())
            .collect();
        let selected = HashSet::from([a, b]);
        cache.begin_selection_drag(&diagram, &selected);
        assert_eq!(cache.drag_routes.len(), 2);
        for delta in [Vec2::new(0.0, 300.0), Vec2::new(40.0, 0.0)] {
            super::super::canvas::move_selection(&mut diagram, &selected, delta);
            cache.update(&diagram, &ctx);
            let actual = Vec2::new(diagram.tables[0].x - 100.0, diagram.tables[0].y - 100.0);
            for (link, initial) in diagram.relationships[..2].iter().zip(&before) {
                let expected: Vec<_> = initial.iter().map(|point| *point + actual).collect();
                assert_eq!(cache.path(&diagram, link).unwrap(), expected);
            }
        }
        cache.finish_selection_drag(&diagram);
        assert!(cache.drag_routes.is_empty());
        wait_for_routes(&mut cache, &diagram, &ctx);
        for link in &diagram.relationships[..2] {
            let path = cache.path(&diagram, link).unwrap();
            let (from, to) = super::super::canvas::relationship_points(&diagram, link, Pos2::ZERO).unwrap();
            assert_eq!(path.first(), Some(&from));
            assert_eq!(path.last(), Some(&to));
            assert!(path_clear(&diagram, &path));
        }
    }
}

#[test]
fn pending_selected_routes_are_not_recomputed_until_release() {
    let mut diagram = Diagram::new();
    let a = diagram.add_table();
    let b = diagram.add_table();
    diagram.tables[0].x = 100.0;
    diagram.tables[1].x = 800.0;
    diagram.link_tables(a, b).unwrap();
    let selected = HashSet::from([a, b]);
    let ctx = egui::Context::default();
    let mut cache = RouteCache::default();
    cache.begin_selection_drag(&diagram, &selected);
    let before = cache.path(&diagram, &diagram.relationships[0]).unwrap();
    super::super::canvas::move_selection(&mut diagram, &selected, Vec2::new(30.0, 50.0));
    cache.update(&diagram, &ctx);
    assert!(cache.worker.is_none());
    assert!(!cache.has_pending_paths(&diagram));
    assert_eq!(
        cache.path(&diagram, &diagram.relationships[0]).unwrap(),
        before.iter().map(|point| *point + Vec2::new(30.0, 50.0)).collect::<Vec<_>>()
    );
    cache.finish_selection_drag(&diagram);
    wait_for_routes(&mut cache, &diagram, &ctx);
}


#[test]
fn obstructed_straight_and_curved_connections_detour_and_survive_reload() {
    for style in [
        crate::diagram::ConnectionStyle::Straight,
        crate::diagram::ConnectionStyle::Curved,
    ] {
        let mut diagram = Diagram::new();
        let source = diagram.add_table();
        let target = diagram.add_table();
        diagram.add_table();
        diagram.tables[0].x = 100.0;
        diagram.tables[0].y = 100.0;
        diagram.tables[1].x = 1000.0;
        diagram.tables[1].y = 100.0;
        diagram.tables[2].x = 550.0;
        diagram.tables[2].y = 100.0;
        diagram.link_tables(source, target).unwrap();
        diagram.connection_style = style;
        let ctx = egui::Context::default();
        let mut cache = RouteCache::default();
        let link = &diagram.relationships[0];
        assert!(cache.path(&diagram, link).is_none());
        assert!(cache.has_pending_paths(&diagram));
        wait_for_routes(&mut cache, &diagram, &ctx);
        let path = cache.path(&diagram, link).unwrap();
        assert!(path_clear(&diagram, &path), "{path:?}");
        assert!(path.len() > 2);
        if style == crate::diagram::ConnectionStyle::Curved {
            assert!(
                path.windows(2)
                    .any(|p| p[0].x != p[1].x && p[0].y != p[1].y)
            );
        }
        let saved = cache.snapshot(&diagram).unwrap();
        let mut restored = RouteCache::restore(Some(saved));
        restored.update(&diagram, &ctx);
        assert_eq!(restored.path(&diagram, link), Some(path));
    }
}

#[test]
fn curved_detour_smooths_the_saved_model_route_without_crossing_tables() {
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    let upper_obstacle = diagram.add_table();
    let lower_obstacle = diagram.add_table();
    let nearby = diagram.add_table();
    for (id, x, y, columns) in [
        (parent, 500.0, 196.0, 4),
        (child, 1211.3335, 432.6667, 4),
        (upper_obstacle, 867.3334, 174.6667, 5),
        (lower_obstacle, 778.0, 521.3334, 8),
        (nearby, 449.3333, 480.6667, 5),
    ] {
        let index = diagram.tables.iter().position(|table| table.id == id).unwrap();
        diagram.tables[index].x = x;
        diagram.tables[index].y = y;
        for _ in 1..columns {
            let id = diagram.id();
            let mut column = diagram.tables[index].columns[0].clone();
            column.id = id;
            diagram.tables[index].columns.push(column);
        }
    }
    let from_column = diagram.tables[1].columns[2].id;
    let to_column = diagram.tables[0].columns[2].id;
    let id = diagram.id();
    diagram.relationships.push(Relationship {
        id, from_table: child, from_column, to_table: parent, to_column, foreign_key: None,
    });
    diagram.connection_style = crate::diagram::ConnectionStyle::Curved;
    let link = &diagram.relationships[0];
    let (from, to) = canvas::relationship_points(&diagram, link, Pos2::ZERO).unwrap();
    assert!(!path_clear(&diagram, &curved_path(from, to)));
    let routed = vec![
        from,
        Pos2::new(1010.0, from.y),
        Pos2::new(1010.0, 420.6667),
        Pos2::new(744.0, 420.6667),
        Pos2::new(744.0, to.y),
        to,
    ];
    assert!(path_clear(&diagram, &routed));
    let mut cache = RouteCache::default();
    cache.paths.insert(id, routed);
    let path = cache.path(&diagram, link).unwrap();
    assert!(path_clear(&diagram, &path));
    assert_eq!(path.first(), Some(&from));
    assert_eq!(path.last(), Some(&to));
    assert!(path.iter().any(|point| point.x < 995.0 && point.x > 950.0
        && point.y > 425.0 && point.y < 480.0), "{path:?}");
}

#[test]
fn curved_detour_reduces_only_the_radius_that_would_cross_a_table() {
    let mut diagram = Diagram::new();
    diagram.add_table();
    diagram.tables[0].x = 10.0;
    diagram.tables[0].y = 210.0;
    let routed = vec![
        Pos2::new(100.0, 200.0),
        Pos2::new(240.0, 200.0),
        Pos2::new(240.0, 400.0),
        Pos2::new(500.0, 400.0),
    ];
    assert!(path_clear(&diagram, &routed));
    let path = rounded_path(&diagram, &routed);
    assert!(path_clear(&diagram, &path));
    assert_eq!(path.first(), routed.first());
    assert_eq!(path.last(), routed.last());
    assert!(path.iter().any(|point| point.x > 250.0 && point.y < 390.0), "{path:?}");
}

#[test]
fn diagonal_intersections_and_port_contacts_are_distinguished() {
    let rect = Rect::from_min_max(Pos2::new(100.0, 100.0), Pos2::new(200.0, 200.0));
    assert!(segment_intersects_rect(
        Pos2::new(50.0, 50.0),
        Pos2::new(250.0, 250.0),
        rect
    ));
    assert!(!segment_intersects_rect(
        Pos2::new(50.0, 100.0),
        Pos2::new(250.0, 100.0),
        rect
    ));
    assert!(!segment_intersects_rect(
        Pos2::new(100.0, 150.0),
        Pos2::new(50.0, 150.0),
        rect
    ));
    assert!(segment_intersects_rect(
        Pos2::new(100.0, 150.0),
        Pos2::new(150.0, 150.0),
        rect
    ));
}

#[test]
fn grouped_layout_detours_around_all_tables_in_both_views() {
    for columnar in [false, true] {
        for style in [
            crate::diagram::ConnectionStyle::Straight,
            crate::diagram::ConnectionStyle::Curved,
        ] {
            let mut diagram = Diagram::new();
            let ids: Vec<_> = (0..6).map(|_| diagram.add_table()).collect();
            for child in 1..6 {
                diagram.link_tables(ids[child], ids[child - 1]).unwrap();
            }
            super::super::auto_layout::arrange_groups(
                &mut diagram,
                &HashSet::new(),
                columnar,
                2,
                super::super::auto_layout::GroupArrangement::Grid,
            );
            diagram.connection_style = style;
            let ctx = egui::Context::default();
            let mut cache = RouteCache::default();
            wait_for_routes(&mut cache, &diagram, &ctx);
            for link in &diagram.relationships {
                let path = cache.path(&diagram, link).unwrap();
                assert!(
                    path_clear(&diagram, &path),
                    "route crosses a table: {path:?}"
                );
            }
        }
    }
}

#[test]
fn curved_paths_follow_endpoints_and_keep_self_links_orthogonal() {
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    diagram.tables[0].x = 800.0;
    diagram.tables[0].y = 300.0;
    diagram.tables[1].x = 100.0;
    diagram.tables[1].y = 100.0;
    diagram.link_tables(child, parent).unwrap();
    diagram.link_tables(parent, parent).unwrap();
    let ctx = egui::Context::default();
    let mut cache = RouteCache::default();
    wait_for_routes(&mut cache, &diagram, &ctx);
    let orthogonal = cache.path(&diagram, &diagram.relationships[0]).unwrap();
    let self_path = cache.path(&diagram, &diagram.relationships[1]).unwrap();
    diagram.connection_style = crate::diagram::ConnectionStyle::Curved;
    let link = &diagram.relationships[0];
    let (from, to) = canvas::relationship_points(&diagram, link, Pos2::ZERO).unwrap();
    let curve = cache.path(&diagram, link).unwrap();
    assert_eq!(curve.first(), Some(&from));
    assert_eq!(curve.last(), Some(&to));
    assert_eq!(curve.len(), 65);
    assert!(curve.iter().any(|point| {
        let t = (point.x - from.x) / (to.x - from.x);
        (point.y - (from.y + (to.y - from.y) * t)).abs() > 5.0
    }));
    assert!(curve[1].x > from.x && (curve[1].y - from.y).abs() < 1.0);
    assert!(curve[curve.len() - 2].x < to.x && (curve[curve.len() - 2].y - to.y).abs() < 1.0);
    assert_eq!(
        cache.path(&diagram, &diagram.relationships[1]).unwrap(),
        self_path
    );
    diagram.tables[0].y += 50.0;
    assert_ne!(
        cache.path(&diagram, &diagram.relationships[0]).unwrap(),
        curve
    );
    diagram.tables[0].y -= 50.0;
    diagram.connection_style = crate::diagram::ConnectionStyle::Orthogonal;
    assert_eq!(
        cache.path(&diagram, &diagram.relationships[0]).unwrap(),
        orthogonal
    );
}

#[test]
fn straight_paths_follow_endpoints_without_using_stale_cached_routes() {
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    diagram.tables[0].x = 500.0;
    diagram.tables[0].y = 250.0;
    diagram.tables[1].x = 50.0;
    diagram.tables[1].y = 50.0;
    diagram.link_tables(child, parent).unwrap();
    diagram.link_tables(parent, parent).unwrap();
    let ctx = egui::Context::default();
    let mut cache = RouteCache::default();
    wait_for_routes(&mut cache, &diagram, &ctx);
    let link = &diagram.relationships[0];
    let orthogonal = cache.path(&diagram, link).unwrap();
    diagram.connection_style = crate::diagram::ConnectionStyle::Straight;
    let straight = cache.path(&diagram, link).unwrap();
    let (from, to) = canvas::relationship_points(&diagram, link, Pos2::ZERO).unwrap();
    assert_eq!(straight, vec![from, to]);
    assert_ne!(from.x, to.x);
    assert_ne!(from.y, to.y);
    assert!(
        cache
            .path(&diagram, &diagram.relationships[1])
            .unwrap()
            .len()
            > 2
    );
    diagram.tables[0].y += 100.0;
    assert_ne!(cache.path(&diagram, link).unwrap(), straight);
    diagram.tables[0].y -= 100.0;
    diagram.connection_style = crate::diagram::ConnectionStyle::Orthogonal;
    assert_eq!(cache.path(&diagram, link).unwrap(), orthogonal);
}

#[test]
fn prefers_a_simple_detour_over_a_shorter_zigzag() {
    let obstacles = [
        Rect::from_min_max(Pos2::new(300.0, 90.0), Pos2::new(400.0, 200.0)),
        Rect::from_min_max(Pos2::new(600.0, 0.0), Pos2::new(700.0, 110.0)),
    ];
    let path = find_path(Pos2::new(100.0, 100.0), Pos2::new(900.0, 100.0), &obstacles).unwrap();
    let bends = path.len().saturating_sub(2)
        + usize::from(path[0].x == path[1].x)
        + usize::from(path[path.len() - 2].x == path[path.len() - 1].x);
    assert!(
        bends <= 4,
        "Expected at most four bends including horizontal port stubs: {path:?}"
    );
    assert!(path.iter().any(|point| point.y >= 200.0), "{path:?}");
    for segment in path.windows(2) {
        assert!(segment[0].x == segment[1].x || segment[0].y == segment[1].y);
        assert!(
            obstacles
                .iter()
                .all(|rect| !crosses(segment[0], segment[1], *rect))
        );
    }
}

#[test]
fn full_route_removes_redundant_stub_points() {
    let mut diagram = Diagram::new();
    let source = diagram.add_table();
    let target = diagram.add_table();
    diagram.tables[0].x = 100.0;
    diagram.tables[1].x = 900.0;
    diagram.tables[0].y = 100.0;
    diagram.tables[1].y = 100.0;
    diagram.link_tables(source, target).unwrap();
    // Use the same key row at both ends.
    diagram.relationships[0].from_column = diagram.tables[0].columns[0].id;
    let path = route(&diagram, &diagram.relationships[0]).unwrap();
    assert_eq!(path.len(), 2, "{path:?}");
}

fn wait_for_routes(cache: &mut RouteCache, diagram: &Diagram, ctx: &egui::Context) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        assert!(
            std::time::Instant::now() < deadline,
            "routing did not finish"
        );
        cache.update(diagram, ctx);
        if cache.worker.is_none()
            && diagram
                .relationships
                .iter()
                .all(|link| cache.paths.contains_key(&link.id))
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn saved_routes_preserve_detours_and_invalidate_changed_geometry() {
    let (mut diagram, mut cache, ctx) = local_fixture();
    diagram.tables[4].y = 100.0;
    wait_for_routes(&mut cache, &diagram, &ctx);
    diagram.tables[4].y = 400.0;
    cache.update(&diagram, &ctx);
    let original = cache.paths.clone();
    let saved = cache.snapshot(&diagram).unwrap();
    let json = serde_json::to_string(&saved).unwrap();
    let mut restored = RouteCache::restore(Some(serde_json::from_str(&json).unwrap()));
    restored.update(&diagram, &ctx);
    assert_eq!(restored.paths, original);
    assert!(restored.worker.is_none());
    diagram.tables[0].y += 100.0;
    restored.update(&diagram, &ctx);
    assert!(!restored.paths.contains_key(&diagram.relationships[0].id));
    assert_eq!(
        restored.paths[&diagram.relationships[1].id],
        original[&diagram.relationships[1].id]
    );
}

#[test]
fn saving_pending_route_persists_final_path() {
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    diagram.link_tables(child, parent).unwrap();
    let link = &diagram.relationships[0];
    let mut cache = RouteCache {
        geometry: Some(Geometry::new(&diagram)),
        ..Default::default()
    };
    assert!(cache.path(&diagram, link).is_none());
    let saved = cache.snapshot(&diagram).unwrap();
    let visible = cache.path(&diagram, link).unwrap();
    assert_eq!(visible, route(&diagram, link).unwrap());
    let mut restored = RouteCache::restore(Some(saved));
    restored.update(&diagram, &egui::Context::default());
    assert_eq!(restored.path(&diagram, link).unwrap(), visible);
    assert!(restored.worker.is_none());
}

#[test]
fn diagram_save_restores_distinct_routes_for_both_views() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("diagram.json");
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let parent = editor.diagram.add_table();
    let child = editor.diagram.add_table();
    editor.diagram.tables[0].x = 100.0;
    editor.diagram.tables[1].x = 900.0;
    editor
        .diagram
        .columnar_positions
        .insert(parent, [20.0, 100.0]);
    editor
        .diagram
        .columnar_positions
        .insert(child, [460.0, 400.0]);
    editor.diagram.link_tables(child, parent).unwrap();
    let ctx = egui::Context::default();
    wait_for_routes(&mut editor.route_cache, &editor.diagram, &ctx);
    let logical = editor.route_cache.paths.clone();
    editor.active_tab = DesignTab::Columnar;
    let original = editor.begin_columnar();
    wait_for_routes(&mut editor.route_cache, &editor.diagram, &ctx);
    let columnar = editor.route_cache.paths.clone();
    editor.end_columnar(original);
    assert_ne!(logical, columnar);
    editor.save_diagram(&path).unwrap();
    let mut reopened = Editor::new(Ok(dir.path().join("new-settings.json")));
    reopened.open_diagram(&path).unwrap();
    reopened.route_cache.update(&reopened.diagram, &ctx);
    assert_eq!(reopened.route_cache.paths, logical);
    assert!(reopened.route_cache.worker.is_none());
    reopened.active_tab = DesignTab::Columnar;
    let original = reopened.begin_columnar();
    reopened.route_cache.update(&reopened.diagram, &ctx);
    assert_eq!(reopened.route_cache.paths, columnar);
    assert!(reopened.route_cache.worker.is_none());
    reopened.end_columnar(original);
    assert_eq!(reopened.route_cache.paths, logical);
}

#[test]
fn opening_legacy_diagram_never_replaces_a_visible_provisional_path() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legacy.json");
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    diagram.tables[0].x = 100.0;
    diagram.tables[0].y = 120.0;
    diagram.tables[1].x = 700.0;
    diagram.tables[1].y = 400.0;
    diagram.link_tables(child, parent).unwrap();
    crate::storage::save_diagram(&path, &diagram).unwrap();
    for tab in [DesignTab::Logical, DesignTab::Columnar] {
        let mut editor = Editor::new(Ok(dir.path().join("new-settings.json")));
        editor.open_diagram(&path).unwrap();
        editor.active_tab = tab;
        let ctx = egui::Context::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut displayed = None;
        loop {
            let _ = crate::editor::test_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        editor.zoom_control(ui);
                        editor.canvas(ui);
                    });
                },
            );
            let original = editor.begin_columnar();
            let current = editor
                .route_cache
                .path(&editor.diagram, &editor.diagram.relationships[0]);
            let running = editor.route_cache.is_routing();
            editor.end_columnar(original);
            if let Some(path) = current {
                if let Some(previous) = &displayed {
                    assert_eq!(previous, &path);
                }
                displayed = Some(path);
            } else {
                assert!(displayed.is_none(), "a displayed connector disappeared");
            }
            if !running {
                assert!(displayed.is_some());
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}

#[test]
fn cache_tracks_geometry_and_ignores_outdated_worker_results() {
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    diagram.tables[0].x = 50.0;
    diagram.tables[1].x = 450.0;
    diagram.link_tables(child, parent).unwrap();
    let ctx = egui::Context::default();
    let mut cache = RouteCache::default();
    cache.update(&diagram, &ctx);
    wait_for_routes(&mut cache, &diagram, &ctx);
    let original = cache.path(&diagram, &diagram.relationships[0]).unwrap();
    assert_eq!(
        original,
        route(&diagram, &diagram.relationships[0]).unwrap()
    );
    let geometry = cache.geometry.clone();
    diagram.tables[0].name = "renamed".into();
    diagram.tables[0].columns[0].nullable = true;
    cache.update(&diagram, &ctx);
    assert_eq!(cache.geometry, geometry);
    assert!(cache.worker.is_none());

    let old_geometry = Geometry::new(&diagram);
    let (sender, receiver) = mpsc::channel();
    cache.worker = Some(receiver);
    diagram.tables[0].y += 200.0;
    cache.update(&diagram, &ctx);
    assert!(!cache.paths.contains_key(&diagram.relationships[0].id));
    assert_eq!(
        cache.path(&diagram, &diagram.relationships[0]),
        Some(original.clone())
    );
    sender
        .send((
            old_geometry,
            HashMap::from([(diagram.relationships[0].id, original)]),
        ))
        .unwrap();
    cache.update(&diagram, &ctx);
    wait_for_routes(&mut cache, &diagram, &ctx);
    assert_eq!(
        cache.path(&diagram, &diagram.relationships[0]).unwrap(),
        route(&diagram, &diagram.relationships[0]).unwrap()
    );
    diagram.tables[0].columns[0].primary_key = false;
    assert_ne!(cache.geometry.as_ref(), Some(&Geometry::new(&diagram)));
    diagram.relationships.clear();
    cache.update(&diagram, &ctx);
    assert!(cache.paths.is_empty());
    assert_eq!(cache.geometry, Some(Geometry::new(&diagram)));
}

fn local_fixture() -> (Diagram, RouteCache, egui::Context) {
    let mut diagram = Diagram::new();
    let ids: Vec<_> = (0..5).map(|_| diagram.add_table()).collect();
    for (table, (x, y)) in diagram.tables.iter_mut().zip([
        (100.0, 100.0),
        (900.0, 100.0),
        (100.0, 700.0),
        (900.0, 700.0),
        (450.0, 400.0),
    ]) {
        table.x = x;
        table.y = y;
    }
    diagram.link_tables(ids[0], ids[1]).unwrap();
    diagram.link_tables(ids[2], ids[3]).unwrap();
    let ctx = egui::Context::default();
    let mut cache = RouteCache::default();
    wait_for_routes(&mut cache, &diagram, &ctx);
    (diagram, cache, ctx)
}

#[test]
fn moving_endpoint_preserves_unrelated_paths_during_and_after_routing() {
    let (mut diagram, mut cache, ctx) = local_fixture();
    let affected = diagram.relationships[0].id;
    let unaffected = diagram.relationships[1].id;
    let original = cache.paths[&unaffected].clone();
    diagram.tables[0].y += 100.0;
    cache.update(&diagram, &ctx);
    assert!(!cache.paths.contains_key(&affected));
    assert_eq!(cache.paths[&unaffected], original);
    wait_for_routes(&mut cache, &diagram, &ctx);
    assert_eq!(cache.paths[&unaffected], original);
    assert_eq!(
        cache.paths[&affected],
        route(&diagram, &diagram.relationships[0]).unwrap()
    );
}

#[test]
fn previous_route_remains_visible_until_current_replacement_arrives() {
    let (mut diagram, mut cache, ctx) = local_fixture();
    let link = diagram.relationships[0].clone();
    let original = cache.path(&diagram, &link).unwrap();
    let (sender, receiver) = mpsc::channel();
    cache.worker = Some(receiver);
    diagram.tables[0].y += 50.0;
    cache.update(&diagram, &ctx);
    assert_eq!(cache.path(&diagram, &link), Some(original.clone()));
    let intermediate_geometry = Geometry::new(&diagram);
    let intermediate_path = route(&diagram, &link).unwrap();
    diagram.tables[0].y += 50.0;
    cache.update(&diagram, &ctx);
    assert_eq!(cache.path(&diagram, &link), Some(original.clone()));
    sender
        .send((
            intermediate_geometry,
            HashMap::from([(link.id, intermediate_path)]),
        ))
        .unwrap();
    cache.update(&diagram, &ctx);
    assert_eq!(cache.path(&diagram, &link), Some(original));
    wait_for_routes(&mut cache, &diagram, &ctx);
    assert_eq!(cache.path(&diagram, &link), route(&diagram, &link));
    assert!(!cache.previous_paths.contains_key(&link.id));
}

#[test]
fn stale_routes_are_not_saved_or_reused_for_changed_relationships() {
    let (mut diagram, mut cache, ctx) = local_fixture();
    let link = diagram.relationships[0].clone();
    let old = cache.path(&diagram, &link).unwrap();
    let (_sender, receiver) = mpsc::channel();
    cache.worker = Some(receiver);
    diagram.tables[0].y += 100.0;
    cache.update(&diagram, &ctx);
    assert_eq!(cache.path(&diagram, &link), Some(old.clone()));
    let saved = cache.snapshot(&diagram).unwrap();
    let mut restored = RouteCache::restore(Some(saved));
    restored.update(&diagram, &ctx);
    assert_eq!(restored.path(&diagram, &link), route(&diagram, &link));
    assert_ne!(restored.path(&diagram, &link), Some(old));

    diagram.tables[0].y += 10.0;
    cache.update(&diagram, &ctx);
    assert!(cache.previous_paths.contains_key(&link.id));
    diagram.relationships[0].to_table = diagram.tables[4].id;
    diagram.relationships[0].to_column = diagram.tables[4].columns[0].id;
    cache.update(&diagram, &ctx);
    assert!(cache.path(&diagram, &diagram.relationships[0]).is_none());
    assert!(!cache.previous_paths.contains_key(&link.id));
    diagram.relationships.remove(0);
    cache.update(&diagram, &ctx);
    assert!(!cache.previous_paths.contains_key(&link.id));
}

#[test]
fn only_routes_intersected_by_a_moved_or_added_obstacle_are_invalidated() {
    for add in [false, true] {
        let (mut diagram, mut cache, ctx) = local_fixture();
        let affected = diagram.relationships[0].id;
        let unaffected = diagram.relationships[1].id;
        let original = cache.paths[&unaffected].clone();
        let segment = cache.paths[&affected]
            .windows(2)
            .find(|pair| pair[0].distance(pair[1]) > TABLE_WIDTH * 2.0)
            .unwrap();
        let middle = segment[0] + (segment[1] - segment[0]) * 0.5;
        if add {
            diagram.add_table();
        }
        let obstacle = diagram.tables.last_mut().unwrap();
        obstacle.x = middle.x - TABLE_WIDTH / 2.0;
        obstacle.y = middle.y - HEADER_HEIGHT;
        cache.update(&diagram, &ctx);
        assert!(!cache.paths.contains_key(&affected));
        assert_eq!(cache.paths[&unaffected], original);
        wait_for_routes(&mut cache, &diagram, &ctx);
        assert_eq!(cache.paths[&unaffected], original);
        for segment in cache.paths[&affected].windows(2) {
            assert!(!crosses(
                segment[0],
                segment[1],
                canvas::table_rect(diagram.tables.last().unwrap())
            ));
        }
    }
}

#[test]
fn removing_or_moving_away_an_obstacle_preserves_existing_detours() {
    let (mut diagram, mut cache, ctx) = local_fixture();
    diagram.tables[4].y = 100.0;
    wait_for_routes(&mut cache, &diagram, &ctx);
    let original = cache.paths.clone();
    diagram.tables[4].y = 400.0;
    cache.update(&diagram, &ctx);
    assert_eq!(cache.paths, original);
    assert!(cache.worker.is_none());
    diagram.tables.pop();
    cache.update(&diagram, &ctx);
    assert_eq!(cache.paths, original);
    assert!(cache.worker.is_none());
}

#[test]
fn distant_moves_and_new_relationships_do_not_clear_existing_paths() {
    let (mut diagram, mut cache, ctx) = local_fixture();
    let original = cache.paths.clone();
    diagram.tables[4].x += 200.0;
    cache.update(&diagram, &ctx);
    assert_eq!(cache.paths, original);
    assert!(cache.worker.is_none());
    diagram
        .link_tables(diagram.tables[4].id, diagram.tables[1].id)
        .unwrap();
    cache.update(&diagram, &ctx);
    for (id, path) in &original {
        assert_eq!(&cache.paths[id], path);
    }
    wait_for_routes(&mut cache, &diagram, &ctx);
    for (id, path) in &original {
        assert_eq!(&cache.paths[id], path);
    }
}

#[test]
fn stale_results_cannot_restore_a_route_crossed_by_a_new_obstacle() {
    let (mut diagram, mut cache, ctx) = local_fixture();
    let geometry = Geometry::new(&diagram);
    let paths = cache.paths.clone();
    let affected = diagram.relationships[0].id;
    let unaffected = diagram.relationships[1].id;
    let segment = paths[&affected]
        .windows(2)
        .find(|pair| pair[0].distance(pair[1]) > TABLE_WIDTH * 2.0)
        .unwrap();
    let middle = segment[0] + (segment[1] - segment[0]) * 0.5;
    diagram.tables[4].x = middle.x - TABLE_WIDTH / 2.0;
    diagram.tables[4].y = middle.y - HEADER_HEIGHT;
    let (sender, receiver) = mpsc::channel();
    cache.worker = Some(receiver);
    sender.send((geometry, paths.clone())).unwrap();
    cache.update(&diagram, &ctx);
    assert!(!cache.paths.contains_key(&affected));
    assert_eq!(cache.paths[&unaffected], paths[&unaffected]);
    wait_for_routes(&mut cache, &diagram, &ctx);
    assert_ne!(cache.paths[&affected], paths[&affected]);
}

#[test]
fn stale_batch_merges_unaffected_routes_but_rejects_changed_routes() {
    let (mut diagram, mut cache, ctx) = local_fixture();
    let geometry = Geometry::new(&diagram);
    let paths = cache.paths.clone();
    let unaffected = diagram.relationships[1].id;
    let (sender, receiver) = mpsc::channel();
    cache.paths.clear();
    cache.worker = Some(receiver);
    diagram.tables[0].y += 150.0;
    sender.send((geometry, paths.clone())).unwrap();
    cache.update(&diagram, &ctx);
    assert_eq!(cache.paths[&unaffected], paths[&unaffected]);
    assert!(!cache.paths.contains_key(&diagram.relationships[0].id));
    wait_for_routes(&mut cache, &diagram, &ctx);
    assert_eq!(cache.paths[&unaffected], paths[&unaffected]);
}

#[test]
fn resizing_endpoints_and_editing_or_deleting_links_invalidates_locally() {
    let (mut diagram, mut cache, ctx) = local_fixture();
    let unaffected = diagram.relationships[1].id;
    let original = cache.paths[&unaffected].clone();
    let column = diagram.tables[0].columns[0].clone();
    diagram.tables[0].columns.push(column);
    cache.update(&diagram, &ctx);
    assert!(!cache.paths.contains_key(&diagram.relationships[0].id));
    assert_eq!(cache.paths[&unaffected], original);
    wait_for_routes(&mut cache, &diagram, &ctx);
    diagram.relationships[0].to_table = diagram.tables[4].id;
    diagram.relationships[0].to_column = diagram.tables[4].columns[0].id;
    cache.update(&diagram, &ctx);
    assert!(!cache.paths.contains_key(&diagram.relationships[0].id));
    assert_eq!(cache.paths[&unaffected], original);
    wait_for_routes(&mut cache, &diagram, &ctx);
    let removed = diagram.relationships.remove(0);
    cache.update(&diagram, &ctx);
    assert!(!cache.paths.contains_key(&removed.id));
    assert_eq!(cache.paths[&unaffected], original);
    assert!(cache.worker.is_none());
}

#[test]
#[ignore]
fn benchmark_large_diagram_routes() {
    let mut diagram = Diagram::new();
    let root = diagram.add_table();
    for i in 1..71 {
        let child = diagram.add_table();
        let table = diagram.tables.last_mut().unwrap();
        table.x = 40.0 + (i % 7) as f32 * 300.0;
        table.y = 40.0 + (i / 7) as f32 * 150.0;
        diagram.link_tables(child, root).unwrap();
    }
    let start = std::time::Instant::now();
    for link in &diagram.relationships {
        assert!(route(&diagram, link).is_some());
    }
    eprintln!("71 tables, 70 routes: {:?}", start.elapsed());
    let ctx = egui::Context::default();
    let mut editor = Editor::new(Ok(tempfile::tempdir()
        .unwrap()
        .path()
        .join("settings.json")));
    editor.selected_tables = diagram.tables.iter().map(|table| table.id).collect();
    editor.diagram = diagram;
    editor.route_cache.update(&editor.diagram, &ctx);
    wait_for_routes(&mut editor.route_cache, &editor.diagram, &ctx);
    let start = std::time::Instant::now();
    for _ in 0..20 {
        let _ = crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    editor.zoom_control(ui);
                    editor.canvas(ui);
                });
            },
        );
    }
    eprintln!(
        "20 cached frames with all tables selected: {:?}",
        start.elapsed()
    );
}

#[test]
fn tightly_spaced_imported_rows_route_without_crossing_tables() {
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    diagram.tables[0].x = 40.0;
    diagram.tables[0].y = 40.0;
    for i in 0..5 {
        let child = diagram.add_table();
        let table = diagram.tables.last_mut().unwrap();
        table.x = 300.0 + i as f32 * 260.0;
        table.y = 40.0;
        diagram.link_tables(child, parent).unwrap();
    }
    for link in &diagram.relationships {
        let path = route(&diagram, link).unwrap();
        for segment in path.windows(2) {
            for table in &diagram.tables {
                assert!(
                    !crosses(segment[0], segment[1], canvas::table_rect(table)),
                    "segment {segment:?} crosses {}",
                    table.name
                );
            }
        }
    }
}

#[test]
fn routes_around_intervening_entities_and_self_links() {
    let mut diagram = Diagram::new();
    let source = diagram.add_table();
    let target = diagram.add_table();
    diagram.add_table();
    for (table, x) in diagram.tables.iter_mut().zip([100.0, 900.0, 450.0]) {
        table.x = x;
        table.y = 100.0;
    }
    diagram.link_tables(source, target).unwrap();
    diagram.link_tables(source, source).unwrap();
    for link in &diagram.relationships {
        let path = route(&diagram, link).unwrap();
        for segment in path.windows(2) {
            assert!(segment[0].x == segment[1].x || segment[0].y == segment[1].y);
            for table in &diagram.tables {
                assert!(
                    !crosses(segment[0], segment[1], canvas::table_rect(table)),
                    "segment {segment:?} crosses {}",
                    table.name
                );
            }
        }
    }
}
