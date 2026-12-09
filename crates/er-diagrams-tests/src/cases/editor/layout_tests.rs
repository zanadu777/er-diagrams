use super::*;

fn fixture() -> (Diagram, HashSet<u64>) {
    let mut diagram = Diagram::new();
    let ids: Vec<_> = (0..4).map(|_| diagram.add_table()).collect();
    for (table, (x, y)) in diagram.tables.iter_mut().zip([
        (100.0, 100.0),
        (250.0, 250.0),
        (700.0, 700.0),
        (900.0, 900.0),
    ]) {
        table.x = x;
        table.y = y;
    }
    let extra = diagram.tables[1].columns[0].clone();
    diagram.tables[1].columns.extend([extra.clone(), extra]);
    (diagram, ids[..3].iter().copied().collect())
}

fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.001, "{actual} != {expected}");
}

#[test]
fn dependency_levels_use_deepest_parent_and_collapse_cycles() {
    assert_eq!(dependency_depths(0, &[]), Vec::<usize>::new());
    assert_eq!(dependency_depths(2, &[(0, 1)]), vec![0, 1]);
    assert_eq!(
        dependency_depths(6, &[(2, 3), (0, 3), (1, 2), (0, 1), (0, 1), (4, 4)]),
        vec![0, 1, 2, 3, 0, 0]
    );
    assert_eq!(
        dependency_depths(6, &[(0, 1), (1, 2), (2, 1), (2, 3), (3, 4), (5, 5)]),
        vec![0, 1, 1, 2, 3, 0]
    );
    assert_eq!(
        dependency_depths(3, &[(0, 1), (1, 2), (2, 0)]),
        vec![0, 0, 0]
    );
}

#[test]
fn parent_child_stack_uses_selected_relationships_and_exact_gaps() {
    let mut diagram = Diagram::new();
    let ids: Vec<_> = (0..6).map(|_| diagram.add_table()).collect();
    for &(child, parent) in &[(1, 0), (2, 0), (3, 1), (3, 0), (0, 5)] {
        diagram.link_tables(ids[child], ids[parent]).unwrap();
    }
    let selected = ids[..5].iter().copied().collect();
    let before = diagram.clone();
    let bounds = canvas::selection_bounds(&diagram, &selected).unwrap();
    stack_parent_child(&mut diagram, &selected);
    for (index, depth) in [0, 1, 1, 2, 0].into_iter().enumerate() {
        close(
            diagram.tables[index].x,
            bounds.left() + depth as f32 * (TABLE_WIDTH + 2.0 * ROW_HEIGHT),
        );
    }
    for column in [[0, 4], [1, 2]] {
        close(diagram.tables[column[0]].y, bounds.top());
        close(
            diagram.tables[column[1]].y - canvas::table_rect(&diagram.tables[column[0]]).bottom(),
            2.0 * ROW_HEIGHT,
        );
    }
    assert_eq!(
        (diagram.tables[5].x, diagram.tables[5].y),
        (before.tables[5].x, before.tables[5].y),
    );
    assert_eq!(
        serde_json::to_string(&diagram.relationships).unwrap(),
        serde_json::to_string(&before.relationships).unwrap(),
    );
    diagram.validate().unwrap();
    let once = serde_json::to_string(&diagram).unwrap();
    stack_parent_child(&mut diagram, &selected);
    assert_eq!(serde_json::to_string(&diagram).unwrap(), once);
}

#[test]
fn parent_child_stack_requires_two_existing_selected_tables() {
    let (mut diagram, _) = fixture();
    let before = serde_json::to_string(&diagram).unwrap();
    for selection in [
        HashSet::new(),
        HashSet::from([diagram.tables[0].id, u64::MAX]),
    ] {
        stack_parent_child(&mut diagram, &selection);
        assert_eq!(serde_json::to_string(&diagram).unwrap(), before);
    }
}

#[test]
fn stacks_use_exact_edge_gaps_and_preserve_order_and_other_tables() {
    for axis in [Axis::Horizontal, Axis::Vertical] {
        let (mut diagram, selected) = fixture();
        diagram.tables.swap(0, 2);
        let before = diagram.clone();
        stack(&mut diagram, &selected, axis);
        let mut rects: Vec<_> = diagram
            .tables
            .iter()
            .filter(|table| selected.contains(&table.id))
            .map(canvas::table_rect)
            .collect();
        rects.sort_by(|a, b| {
            coordinate(*a, axis, Anchor::Start).total_cmp(&coordinate(*b, axis, Anchor::Start))
        });
        for pair in rects.windows(2) {
            close(
                coordinate(pair[1], axis, Anchor::Start) - coordinate(pair[0], axis, Anchor::End),
                2.0 * ROW_HEIGHT,
            );
        }
        for table in &diagram.tables {
            let original = before.tables.iter().find(|t| t.id == table.id).unwrap();
            if selected.contains(&table.id) {
                match axis {
                    Axis::Horizontal => close(table.y, 100.0),
                    Axis::Vertical => close(table.x, 100.0),
                }
                for other in diagram.tables.iter().filter(|t| selected.contains(&t.id)) {
                    let original_other = before.tables.iter().find(|t| t.id == other.id).unwrap();
                    assert_eq!(
                        coordinate(canvas::table_rect(table), axis, Anchor::Start)
                            .total_cmp(&coordinate(canvas::table_rect(other), axis, Anchor::Start)),
                        coordinate(canvas::table_rect(original), axis, Anchor::Start).total_cmp(
                            &coordinate(canvas::table_rect(original_other), axis, Anchor::Start)
                        ),
                    );
                }
            } else {
                assert_eq!((table.x, table.y), (original.x, original.y));
            }
        }
        let once = serde_json::to_string(&diagram).unwrap();
        stack(&mut diagram, &selected, axis);
        assert_eq!(serde_json::to_string(&diagram).unwrap(), once);
    }
}

#[test]
fn stacks_handle_ties_and_require_two_existing_tables() {
    let (mut diagram, selected) = fixture();
    for table in &mut diagram.tables[..3] {
        table.x = 100.0;
        table.y = 100.0;
    }
    stack(&mut diagram, &selected, Axis::Vertical);
    for pair in diagram.tables[..3].windows(2) {
        close(
            pair[1].y - canvas::table_rect(&pair[0]).bottom(),
            2.0 * ROW_HEIGHT,
        );
    }
    let before = serde_json::to_string(&diagram).unwrap();
    for selection in [
        HashSet::new(),
        HashSet::from([diagram.tables[0].id, u64::MAX]),
    ] {
        for axis in [Axis::Horizontal, Axis::Vertical] {
            stack(&mut diagram, &selection, axis);
            assert_eq!(serde_json::to_string(&diagram).unwrap(), before);
        }
    }
}

#[test]
fn alignment_uses_selection_bounds_for_each_axis_and_anchor() {
    for action in ALIGN_ACTIONS {
        let (mut diagram, selected) = fixture();
        let bounds = canvas::selection_bounds(&diagram, &selected).unwrap();
        let original_other = (diagram.tables[3].x, diagram.tables[3].y);
        let before: Vec<_> = diagram.tables.iter().map(canvas::table_rect).collect();
        action.apply(&mut diagram, &selected);
        for (index, table) in diagram.tables[..3].iter().enumerate() {
            let rect = canvas::table_rect(table);
            match action {
                Action::Align(axis, anchor) => {
                    close(
                        coordinate(rect, axis, anchor),
                        coordinate(bounds, axis, anchor),
                    );
                    let other = if axis == Axis::Horizontal {
                        Axis::Vertical
                    } else {
                        Axis::Horizontal
                    };
                    close(
                        coordinate(rect, other, Anchor::Start),
                        coordinate(before[index], other, Anchor::Start),
                    );
                }
                _ => unreachable!(),
            }
        }
        assert_eq!((diagram.tables[3].x, diagram.tables[3].y), original_other);
    }
}

#[test]
fn distribution_spaces_each_kind_of_anchor_and_preserves_endpoints() {
    for action in DISTRIBUTE_ACTIONS {
        let (mut diagram, selected) = fixture();
        let Action::Distribute(axis, anchor) = action else {
            unreachable!()
        };
        let before: Vec<_> = diagram.tables.iter().map(canvas::table_rect).collect();
        let start = coordinate(before[0], axis, anchor);
        let end = coordinate(before[2], axis, anchor);
        action.apply(&mut diagram, &selected);
        for (index, table) in diagram.tables[..3].iter().enumerate() {
            let rect = canvas::table_rect(table);
            close(
                coordinate(rect, axis, anchor),
                start + (end - start) * index as f32 / 2.0,
            );
            let other = if axis == Axis::Horizontal {
                Axis::Vertical
            } else {
                Axis::Horizontal
            };
            close(
                coordinate(rect, other, Anchor::Start),
                coordinate(before[index], other, Anchor::Start),
            );
        }
        assert_eq!((diagram.tables[3].x, diagram.tables[3].y), (900.0, 900.0));
    }
}

#[test]
fn distribution_keeps_tables_on_canvas_and_handles_ties() {
    let (mut diagram, selected) = fixture();
    diagram.tables[0].y = 0.0;
    diagram.tables[1].y = 0.0;
    diagram.tables[2].y = 400.0;
    let extra = diagram.tables[1].columns[0].clone();
    diagram.tables[1].columns.extend(vec![extra; 10]);
    Action::Distribute(Axis::Vertical, Anchor::End).apply(&mut diagram, &selected);
    let mut bottoms: Vec<_> = diagram.tables[..3]
        .iter()
        .map(|table| canvas::table_rect(table).bottom())
        .collect();
    bottoms.sort_by(f32::total_cmp);
    close(bottoms[1] - bottoms[0], bottoms[2] - bottoms[1]);
    close(diagram.tables[1].y, 0.0);
    assert!(diagram.tables[..3].iter().all(|table| table.y >= 0.0));
    let before: Vec<_> = diagram.tables.iter().map(|table| table.y).collect();
    Action::Distribute(Axis::Vertical, Anchor::End).apply(&mut diagram, &selected);
    for (table, y) in diagram.tables.iter().zip(before) {
        close(table.y, y);
    }
}

#[test]
fn actions_require_enough_existing_selected_tables() {
    let (mut diagram, _) = fixture();
    let before: Vec<_> = diagram
        .tables
        .iter()
        .map(|table| (table.x, table.y))
        .collect();
    let selected = HashSet::from([diagram.tables[0].id, u64::MAX]);
    for action in ALIGN_ACTIONS {
        action.apply(&mut diagram, &selected);
    }
    let selected = HashSet::from([diagram.tables[0].id, diagram.tables[1].id, u64::MAX]);
    for action in DISTRIBUTE_ACTIONS {
        action.apply(&mut diagram, &selected);
    }
    assert_eq!(
        diagram
            .tables
            .iter()
            .map(|table| (table.x, table.y))
            .collect::<Vec<_>>(),
        before
    );
}

#[test]
fn action_button_applies_changes_only_when_enabled() {
    let (mut diagram, mut selected) = fixture();
    let ctx = egui::Context::default();
    let action = Action::Align(Axis::Vertical, Anchor::Start);
    let mut button_rect = Rect::NOTHING;
    let mut frame = |diagram: &mut Diagram, selected: &HashSet<u64>, events| {
        let _ = crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(500.0, 300.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    button_rect = action_button(ui, diagram, selected, selected.len(), action).rect;
                });
            },
        );
        button_rect.center()
    };
    let pos = frame(&mut diagram, &selected, vec![]);
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(
        &mut diagram,
        &selected,
        vec![egui::Event::PointerMoved(pos), button(true)],
    );
    frame(&mut diagram, &selected, vec![button(false)]);
    assert!(diagram.tables[..3].iter().all(|table| table.y == 100.0));

    selected = HashSet::from([diagram.tables[0].id]);
    diagram.tables[0].y = 50.0;
    frame(&mut diagram, &selected, vec![button(true)]);
    frame(&mut diagram, &selected, vec![button(false)]);
    assert_eq!(diagram.tables[0].y, 50.0);
}
