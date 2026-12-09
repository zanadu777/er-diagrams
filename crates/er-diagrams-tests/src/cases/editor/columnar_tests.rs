use super::*;

#[test]
fn numeric_inspector_depth_always_matches_column_for_directed_graphs() {
    let pairs: Vec<_> = (0..4)
        .flat_map(|parent| {
            (0..4)
                .filter(move |&child| child != parent)
                .map(move |child| (parent, child))
        })
        .collect();
    for mask in 0..(1usize << pairs.len()) {
        let mut diagram = Diagram::new();
        let ids: Vec<_> = (0..4).map(|_| diagram.add_table()).collect();
        for (bit, &(parent, child)) in pairs.iter().enumerate() {
            if mask & (1 << bit) != 0 {
                diagram.link_tables(ids[child], ids[parent]).unwrap();
            }
        }
        let depths = diagram.dependency_depths();
        arrange(&mut diagram);
        for table in &diagram.tables {
            if let crate::diagram::DependencyDepth::Level(depth) = depths[&table.id] {
                assert_eq!(
                    table.x,
                    INSET + depth as f32 * PITCH,
                    "graph mask {mask}, table {}",
                    table.id
                );
            }
        }
    }
}

#[test]
fn make_room_resolves_gaps_on_both_sides_and_across_selected_lanes() {
    let mut diagram = Diagram::new();
    let ids: Vec<_> = (0..6).map(|_| diagram.add_table()).collect();
    for (table, (x, y)) in diagram.tables.iter_mut().zip([
        (INSET, 80.0),
        (INSET, 100.0),
        (INSET, 120.0),
        (INSET + PITCH, 0.0),
        (INSET + PITCH, 10.0),
        (INSET + 2.0 * PITCH, 30.0),
    ]) {
        table.x = x;
        table.y = y;
    }
    let untouched = diagram.tables[5].y;
    let selected = HashSet::from([ids[1], ids[4]]);
    make_room(&mut diagram, &selected);
    assert_eq!(diagram.tables[5].y, untouched);
    for lane in [INSET, INSET + PITCH] {
        let mut rects: Vec<_> = diagram
            .tables
            .iter()
            .filter(|t| t.x == lane)
            .map(canvas::table_rect)
            .collect();
        rects.sort_by(|a, b| a.top().total_cmp(&b.top()));
        assert!(rects[0].top() >= 0.0);
        for pair in rects.windows(2) {
            assert!(pair[1].top() - pair[0].bottom() >= 2.0 * HEADER_HEIGHT);
        }
    }
    assert_eq!(diagram.tables[0].y, 0.0);
    assert!(diagram.tables[1].y >= canvas::table_rect(&diagram.tables[0]).bottom() + DROP_GAP);
}

#[test]
fn make_room_moves_neighbors_up_and_down_around_drop() {
    let mut diagram = Diagram::new();
    let ids: Vec<_> = (0..3).map(|_| diagram.add_table()).collect();
    for (table, y) in diagram.tables.iter_mut().zip([350.0, 400.0, 450.0]) {
        table.x = INSET;
        table.y = y;
    }
    make_room(&mut diagram, &HashSet::from([ids[1]]));
    let above = canvas::table_rect(&diagram.tables[0]);
    let dropped = canvas::table_rect(&diagram.tables[1]);
    let below = canvas::table_rect(&diagram.tables[2]);
    assert_eq!(dropped.top(), 400.0);
    assert_eq!(above.bottom() + DROP_GAP, dropped.top());
    assert_eq!(dropped.bottom() + DROP_GAP, below.top());
    assert!(above.top() < 350.0);
    assert!(below.top() > 450.0);
}

#[test]
fn dropping_on_another_table_displaces_it_and_undoes_in_one_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let target = editor.diagram.add_table();
    let moving = editor.diagram.add_table();
    editor
        .diagram
        .columnar_positions
        .insert(target, [INSET, 160.0]);
    editor
        .diagram
        .columnar_positions
        .insert(moving, [INSET + PITCH, 100.0]);
    editor.active_tab = DesignTab::Columnar;
    editor.reset_history();
    let before = editor.diagram.columnar_positions.clone();
    let logical: Vec<_> = editor.diagram.tables.iter().map(|t| [t.x, t.y]).collect();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        let _ = crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
                events,
                ..Default::default()
            },
            |root| {
                let ctx_owned = root.ctx().clone();
                let ctx = &ctx_owned;
                editor.capture_history(ctx);
                egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
                editor.capture_history(ctx);
                editor.history_shortcuts(ctx);
            },
        );
    };
    let start = Pos2::new(INSET + PITCH + 50.0 + 8.0, 128.0);
    let end = start - Vec2::new(PITCH, 0.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![]);
    frame(
        &mut editor,
        vec![egui::Event::PointerMoved(start), button(start, true)],
    );
    frame(&mut editor, vec![egui::Event::PointerMoved(end)]);
    frame(&mut editor, vec![button(end, false)]);
    frame(&mut editor, vec![]);
    assert_eq!(editor.diagram.columnar_positions[&moving], [INSET, 100.0]);
    let placed = editor.diagram.columnar_positions.clone();
    let height = canvas::table_rect(&editor.diagram.tables[1]).height();
    assert_eq!(placed[&target][1], 100.0 + height + DROP_GAP);
    assert_eq!(
        editor
            .diagram
            .tables
            .iter()
            .map(|t| [t.x, t.y])
            .collect::<Vec<_>>(),
        logical
    );
    let shortcut = |key| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    };
    frame(&mut editor, vec![shortcut(egui::Key::Z)]);
    assert_eq!(editor.diagram.columnar_positions, before);
    frame(&mut editor, vec![shortcut(egui::Key::Y)]);
    assert_eq!(editor.diagram.columnar_positions, placed);
}

#[test]
fn arrangement_uses_full_dependency_depth_and_groups_cycles() {
    let mut diagram = Diagram::new();
    let ids: Vec<_> = (0..10).map(|_| diagram.add_table()).collect();
    for (child, parent) in [
        (2, 1),
        (3, 2),
        (3, 1),
        (4, 5),
        (5, 4),
        (6, 5),
        (7, 6),
        (8, 8),
    ] {
        diagram.link_tables(ids[child], ids[parent]).unwrap();
    }
    let mut duplicate = diagram.relationships[0].clone();
    duplicate.id = diagram.id();
    diagram.relationships.push(duplicate);
    arrange(&mut diagram);
    let expected = [0, 1, 2, 3, 1, 1, 2, 3, 0, 0];
    for (table, depth) in diagram.tables.iter().zip(expected) {
        assert_eq!(table.x, INSET + depth as f32 * PITCH);
    }
    for (i, a) in diagram.tables.iter().enumerate() {
        for b in &diagram.tables[i + 1..] {
            if a.x == b.x {
                let a = canvas::table_rect(a);
                let b = canvas::table_rect(b);
                assert!(
                    a.bottom() + 2.0 * ROW_HEIGHT <= b.top()
                        || b.bottom() + 2.0 * ROW_HEIGHT <= a.top()
                );
            }
        }
    }
}

#[test]
fn toolbar_auto_arrange_targets_entire_columnar_design_only() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let ids: Vec<_> = (0..3).map(|_| editor.diagram.add_table()).collect();
    editor.diagram.link_tables(ids[1], ids[0]).unwrap();
    editor.diagram.link_tables(ids[2], ids[1]).unwrap();
    let logical: Vec<_> = editor.diagram.tables.iter().map(|t| [t.x, t.y]).collect();
    editor.selected_tables.insert(ids[1]);
    editor.active_tab = DesignTab::Columnar;
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 800.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    let original = editor.begin_columnar();
                    layout::toolbar(ui, &mut editor.diagram, &editor.selected_tables, true);
                    editor.end_columnar(original);
                });
            },
        )
    };
    let output = frame(&mut editor, vec![]);
    let pos = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Auto arrange" => {
                Some(text.pos + text.galley.size() / 2.0)
            }
            _ => None,
        })
        .expect("auto arrange button");
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = frame(
        &mut editor,
        vec![egui::Event::PointerMoved(pos), button(true)],
    );
    let _ = frame(&mut editor, vec![button(false)]);
    for (i, id) in ids.iter().enumerate() {
        assert_eq!(
            editor.diagram.columnar_positions[id][0],
            INSET + (i + 1) as f32 * PITCH
        );
    }
    assert_eq!(
        editor
            .diagram
            .tables
            .iter()
            .map(|t| [t.x, t.y])
            .collect::<Vec<_>>(),
        logical
    );
}

#[test]
fn pointer_drag_persists_without_wheel_input_and_leaves_logical_layout_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let id = editor.diagram.add_table();
    let logical = [editor.diagram.tables[0].x, editor.diagram.tables[0].y];
    editor.active_tab = DesignTab::Columnar;
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        let _ = crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
            },
        );
    };
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![]);
    let before = editor.diagram.columnar_positions[&id];
    let start = Pos2::new(before[0] + 50.0, before[1] + 20.0) + Vec2::splat(8.0);
    frame(
        &mut editor,
        vec![egui::Event::PointerMoved(start), button(start, true)],
    );
    let halfway = start + Vec2::new(PITCH * 0.3, 20.0);
    frame(&mut editor, vec![egui::Event::PointerMoved(halfway)]);
    assert_eq!(
        editor.diagram.columnar_positions[&id],
        [before[0], before[1] + 20.0]
    );
    let end = start + Vec2::new(PITCH * 0.6, 40.0);
    frame(&mut editor, vec![egui::Event::PointerMoved(end)]);
    frame(&mut editor, vec![button(end, false)]);
    frame(&mut editor, vec![]);
    assert_eq!(
        editor.diagram.columnar_positions[&id],
        [before[0] + PITCH, before[1] + 40.0]
    );
    assert_eq!(
        [editor.diagram.tables[0].x, editor.diagram.tables[0].y],
        logical
    );
    editor.active_tab = DesignTab::Logical;
    frame(&mut editor, vec![]);
    assert_eq!(
        [editor.diagram.tables[0].x, editor.diagram.tables[0].y],
        logical
    );
    editor.active_tab = DesignTab::Columnar;
    frame(&mut editor, vec![]);
    assert_eq!(
        editor.diagram.columnar_positions[&id],
        [before[0] + PITCH, before[1] + 40.0]
    );
}

#[test]
fn columnar_layout_is_separate_snapped_and_persistent() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let id = editor.diagram.add_table();
    let logical = [editor.diagram.tables[0].x, editor.diagram.tables[0].y];
    editor.active_tab = DesignTab::Columnar;
    let original = editor.begin_columnar();
    editor.selected_tables.insert(id);
    editor.move_columnar(Vec2::new(PITCH * 0.3, 10.0));
    assert_eq!(editor.diagram.tables[0].x, INSET);
    editor.move_columnar(Vec2::new(PITCH * 0.3, 10.0));
    assert_eq!(editor.diagram.tables[0].x, INSET + PITCH);
    editor.end_columnar(original);
    assert_eq!(
        [editor.diagram.tables[0].x, editor.diagram.tables[0].y],
        logical
    );
    let saved = serde_json::to_string(&editor.diagram).unwrap();
    let loaded: Diagram = serde_json::from_str(&saved).unwrap();
    loaded.validate().unwrap();
    assert_eq!(
        loaded.columnar_positions[&id],
        [INSET + PITCH, logical[1] + 20.0]
    );
    assert_eq!(snap_x(-1000.0), INSET);
}
