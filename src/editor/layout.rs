use super::{canvas, *};
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Anchor {
    Start,
    Center,
    End,
}

#[derive(Clone, Copy, Debug)]
enum Action {
    Align(Axis, Anchor),
    Distribute(Axis, Anchor),
}

impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Align(Axis::Horizontal, Anchor::Start) => "Align left",
            Self::Align(Axis::Horizontal, Anchor::Center) => "Align horizontal centers",
            Self::Align(Axis::Horizontal, Anchor::End) => "Align right",
            Self::Align(Axis::Vertical, Anchor::Start) => "Align top",
            Self::Align(Axis::Vertical, Anchor::Center) => "Align vertical centers",
            Self::Align(Axis::Vertical, Anchor::End) => "Align bottom",
            Self::Distribute(Axis::Vertical, Anchor::Start) => "Distribute top edges",
            Self::Distribute(Axis::Vertical, Anchor::Center) => "Distribute vertical centers",
            Self::Distribute(Axis::Vertical, Anchor::End) => "Distribute bottom edges",
            Self::Distribute(Axis::Horizontal, Anchor::Start) => "Distribute left edges",
            Self::Distribute(Axis::Horizontal, Anchor::Center) => "Distribute horizontal centers",
            Self::Distribute(Axis::Horizontal, Anchor::End) => "Distribute right edges",
        }
    }

    fn minimum_selection(self) -> usize {
        match self {
            Self::Distribute(..) => 3,
            _ => 2,
        }
    }

    fn apply(self, diagram: &mut Diagram, selected: &HashSet<u64>) {
        if diagram
            .tables
            .iter()
            .filter(|table| selected.contains(&table.id))
            .count()
            < self.minimum_selection()
        {
            return;
        }
        match self {
            Self::Align(axis, anchor) => align(diagram, selected, axis, anchor),
            Self::Distribute(axis, anchor) => distribute(diagram, selected, axis, anchor),
        }
    }
}

const ALIGN_ACTIONS: [Action; 6] = [
    Action::Align(Axis::Horizontal, Anchor::Start),
    Action::Align(Axis::Horizontal, Anchor::Center),
    Action::Align(Axis::Horizontal, Anchor::End),
    Action::Align(Axis::Vertical, Anchor::Start),
    Action::Align(Axis::Vertical, Anchor::Center),
    Action::Align(Axis::Vertical, Anchor::End),
];

const DISTRIBUTE_ACTIONS: [Action; 6] = [
    Action::Distribute(Axis::Vertical, Anchor::Start),
    Action::Distribute(Axis::Vertical, Anchor::Center),
    Action::Distribute(Axis::Vertical, Anchor::End),
    Action::Distribute(Axis::Horizontal, Anchor::Start),
    Action::Distribute(Axis::Horizontal, Anchor::Center),
    Action::Distribute(Axis::Horizontal, Anchor::End),
];

fn coordinate(rect: Rect, axis: Axis, anchor: Anchor) -> f32 {
    match (axis, anchor) {
        (Axis::Horizontal, Anchor::Start) => rect.left(),
        (Axis::Horizontal, Anchor::Center) => rect.center().x,
        (Axis::Horizontal, Anchor::End) => rect.right(),
        (Axis::Vertical, Anchor::Start) => rect.top(),
        (Axis::Vertical, Anchor::Center) => rect.center().y,
        (Axis::Vertical, Anchor::End) => rect.bottom(),
    }
}

fn translate(table: &mut Table, axis: Axis, delta: f32) {
    match axis {
        Axis::Horizontal => table.x += delta,
        Axis::Vertical => table.y += delta,
    }
}

fn align(diagram: &mut Diagram, selected: &HashSet<u64>, axis: Axis, anchor: Anchor) {
    let Some(bounds) = canvas::selection_bounds(diagram, selected) else {
        return;
    };
    let target = coordinate(bounds, axis, anchor);
    for table in &mut diagram.tables {
        if selected.contains(&table.id) {
            let delta = target - coordinate(canvas::table_rect(table), axis, anchor);
            translate(table, axis, delta);
        }
    }
}

fn distribute(diagram: &mut Diagram, selected: &HashSet<u64>, axis: Axis, anchor: Anchor) {
    let mut items: Vec<_> = diagram
        .tables
        .iter()
        .enumerate()
        .filter(|(_, table)| selected.contains(&table.id))
        .map(|(index, table)| (index, coordinate(canvas::table_rect(table), axis, anchor)))
        .collect();
    items.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    let start = items[0].1;
    let step = (items[items.len() - 1].1 - start) / (items.len() - 1) as f32;
    for (position, &(index, current)) in items.iter().enumerate() {
        translate(
            &mut diagram.tables[index],
            axis,
            start + step * position as f32 - current,
        );
    }
    // Keep every selected table on the canvas if uneven heights cross its origin.
    let bounds = canvas::selection_bounds(diagram, selected).unwrap();
    let minimum = coordinate(bounds, axis, Anchor::Start);
    if minimum < 0.0 {
        for table in &mut diagram.tables {
            if selected.contains(&table.id) {
                translate(table, axis, -minimum);
            }
        }
    }
}

fn stack(diagram: &mut Diagram, selected: &HashSet<u64>, axis: Axis) {
    let mut items: Vec<_> = diagram
        .tables
        .iter()
        .enumerate()
        .filter(|(_, table)| selected.contains(&table.id))
        .map(|(index, table)| (index, canvas::table_rect(table)))
        .collect();
    if items.len() < 2 {
        return;
    }
    let cross_axis = match axis {
        Axis::Horizontal => Axis::Vertical,
        Axis::Vertical => Axis::Horizontal,
    };
    items.sort_by(|a, b| {
        coordinate(a.1, axis, Anchor::Start)
            .total_cmp(&coordinate(b.1, axis, Anchor::Start))
            .then_with(|| {
                coordinate(a.1, cross_axis, Anchor::Start).total_cmp(&coordinate(
                    b.1,
                    cross_axis,
                    Anchor::Start,
                ))
            })
            .then(a.0.cmp(&b.0))
    });
    let bounds = items
        .iter()
        .map(|(_, rect)| *rect)
        .reduce(Rect::union)
        .unwrap();
    let mut position = coordinate(bounds, axis, Anchor::Start).max(0.0);
    let cross_position = coordinate(bounds, cross_axis, Anchor::Start).max(0.0);
    for (index, rect) in items {
        let table = &mut diagram.tables[index];
        match axis {
            Axis::Horizontal => {
                table.x = position;
                table.y = cross_position;
                position += rect.width() + 2.0 * ROW_HEIGHT;
            }
            Axis::Vertical => {
                table.x = cross_position;
                table.y = position;
                position += rect.height() + 2.0 * ROW_HEIGHT;
            }
        }
    }
}

pub(super) fn dependency_depths(count: usize, edges: &[(usize, usize)]) -> Vec<usize> {
    let (component, components) = crate::diagram::models::strong_components(count, edges);
    let mut outgoing = vec![Vec::new(); components];
    let mut incoming = vec![0; components];
    for &(parent, child) in edges {
        let (parent, child) = (component[parent], component[child]);
        if parent != child {
            outgoing[parent].push(child);
            incoming[child] += 1;
        }
    }
    let mut pending: VecDeque<_> = (0..components).filter(|&id| incoming[id] == 0).collect();
    let mut depths = vec![0; components];
    while let Some(parent) = pending.pop_front() {
        for &child in &outgoing[parent] {
            depths[child] = depths[child].max(depths[parent] + 1);
            incoming[child] -= 1;
            if incoming[child] == 0 {
                pending.push_back(child);
            }
        }
    }
    component.into_iter().map(|id| depths[id]).collect()
}

fn stack_parent_child(diagram: &mut Diagram, selected: &HashSet<u64>) {
    let mut items: Vec<_> = diagram
        .tables
        .iter()
        .enumerate()
        .filter(|(_, table)| selected.contains(&table.id))
        .map(|(index, table)| (index, table.id, canvas::table_rect(table)))
        .collect();
    if items.len() < 2 {
        return;
    }
    items.sort_by(|a, b| {
        a.2.top()
            .total_cmp(&b.2.top())
            .then_with(|| a.2.left().total_cmp(&b.2.left()))
            .then(a.1.cmp(&b.1))
    });
    let indices: HashMap<_, _> = items
        .iter()
        .enumerate()
        .map(|(i, item)| (item.1, i))
        .collect();
    let edges: Vec<_> = diagram
        .relationships
        .iter()
        .filter_map(|link| {
            Some((
                *indices.get(&link.to_table)?,
                *indices.get(&link.from_table)?,
            ))
        })
        .collect();
    let depths = dependency_depths(items.len(), &edges);
    let bounds = items.iter().map(|item| item.2).reduce(Rect::union).unwrap();
    let gap = 2.0 * ROW_HEIGHT;
    let mut x = bounds.left().max(0.0);
    for depth in 0..=depths.iter().copied().max().unwrap() {
        let mut y = bounds.top().max(0.0);
        let mut width = 0.0_f32;
        for (i, &(index, _, rect)) in items.iter().enumerate() {
            if depths[i] == depth {
                diagram.tables[index].x = x;
                diagram.tables[index].y = y;
                y += rect.height() + gap;
                width = width.max(rect.width());
            }
        }
        x += width + gap;
    }
}

pub(super) fn toolbar(ui: &mut egui::Ui, diagram: &mut Diagram, selected: &HashSet<u64>, columnar: bool) {
    let count = diagram
        .tables
        .iter()
        .filter(|table| selected.contains(&table.id))
        .count();
    for (label, actions) in [
        ("Align objects:", ALIGN_ACTIONS.as_slice()),
        ("Distribute objects:", DISTRIBUTE_ACTIONS.as_slice()),
    ] {
        ui.horizontal_wrapped(|ui| {
            ui.label(label);
            for &action in actions {
                action_button(ui, diagram, selected, count, action);
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        ui.label("Stack objects:");
        for (label, axis) in [
            ("Stack vertically", Axis::Vertical),
            ("Stack horizontally", Axis::Horizontal),
        ] {
            if ui
                .add_enabled(count >= 2, egui::Button::new(label))
                .on_hover_text("Arrange selected tables with a gap of two column-row heights.")
                .clicked()
            {
                stack(diagram, selected, axis);
            }
        }
        if ui
            .add_enabled(count >= 2, egui::Button::new("Stack parent/child"))
            .on_hover_text("Arrange selected tables in dependency columns, parents before children. Circular dependencies share a column.")
            .clicked()
        {
            stack_parent_child(diagram, selected);
        }
        if ui
            .add_enabled(
                if columnar { !diagram.tables.is_empty() } else if selected.is_empty() { diagram.tables.len() >= 2 } else { count >= 2 },
                egui::Button::new("Auto arrange"),
            )
            .on_hover_text(if columnar {
                "Arrange the whole Columnar design by dependency depth. Cycles share a column; their dependents follow."
            } else {
                "Arrange the selection, or the whole diagram if nothing is selected. Reduce crossings in dependency layers and separate disconnected groups."
            })
            .clicked()
        {
            if columnar {
                super::columnar::arrange(diagram);
            } else {
                super::auto_layout::arrange(diagram, selected);
            }
        }
    });
}

fn action_button(
    ui: &mut egui::Ui,
    diagram: &mut Diagram,
    selected: &HashSet<u64>,
    count: usize,
    action: Action,
) -> egui::Response {
    let response = ui
        .add_enabled(
            count >= action.minimum_selection(),
            egui::Button::new("").min_size(Vec2::splat(25.0)),
        )
        .on_hover_text(action.label());
    draw_icon(ui, response.rect, action, response.enabled());
    if response.clicked() {
        action.apply(diagram, selected);
    }
    response
}

fn draw_icon(ui: &egui::Ui, rect: Rect, action: Action, enabled: bool) {
    let painter = ui.painter_at(rect);
    let color = if enabled {
        ui.visuals().widgets.inactive.fg_stroke.color
    } else {
        ui.visuals().weak_text_color()
    };
    let center = rect.center();
    let (axis, anchor, distribute) = match action {
        Action::Align(axis, anchor) => (axis, anchor, false),
        Action::Distribute(axis, anchor) => (axis, anchor, true),
    };
    let point = |along: f32, across: f32| match axis {
        Axis::Horizontal => center + Vec2::new(along, across),
        Axis::Vertical => center + Vec2::new(across, along),
    };
    if distribute {
        for along in [-7.0, 0.0, 7.0] {
            let size = match axis {
                Axis::Horizontal => Vec2::new(3.0, 11.0),
                Axis::Vertical => Vec2::new(11.0, 3.0),
            };
            let offset = match anchor {
                Anchor::Start => 1.5,
                Anchor::Center => 0.0,
                Anchor::End => -1.5,
            };
            painter.rect_filled(
                Rect::from_center_size(point(along + offset, 0.0), size),
                0.0,
                color,
            );
            painter.line_segment(
                [point(along, -8.0), point(along, 8.0)],
                Stroke::new(1.0_f32, color),
            );
        }
    } else {
        let line = match anchor {
            Anchor::Start => -8.0,
            Anchor::Center => 0.0,
            Anchor::End => 8.0,
        };
        painter.line_segment(
            [point(line, -9.0), point(line, 9.0)],
            Stroke::new(1.0_f32, color),
        );
        for (across, length) in [(-4.0, 11.0), (4.0, 7.0)] {
            let along = match anchor {
                Anchor::Start => line + length / 2.0,
                Anchor::Center => line,
                Anchor::End => line - length / 2.0,
            };
            let size = match axis {
                Axis::Horizontal => Vec2::new(length, 4.0),
                Axis::Vertical => Vec2::new(4.0, length),
            };
            painter.rect_filled(
                Rect::from_center_size(point(along, across), size),
                0.0,
                color,
            );
        }
    }
}

#[cfg(test)]
mod tests {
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
                diagram.tables[column[1]].y
                    - canvas::table_rect(&diagram.tables[column[0]]).bottom(),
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
                    coordinate(pair[1], axis, Anchor::Start)
                        - coordinate(pair[0], axis, Anchor::End),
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
                        let original_other =
                            before.tables.iter().find(|t| t.id == other.id).unwrap();
                        assert_eq!(
                            coordinate(canvas::table_rect(table), axis, Anchor::Start).total_cmp(
                                &coordinate(canvas::table_rect(other), axis, Anchor::Start)
                            ),
                            coordinate(canvas::table_rect(original), axis, Anchor::Start)
                                .total_cmp(&coordinate(
                                    canvas::table_rect(original_other),
                                    axis,
                                    Anchor::Start
                                )),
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
            let _ = crate::editor::test_frame(&ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(500.0, 300.0))),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        button_rect =
                            action_button(ui, diagram, selected, selected.len(), action).rect;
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
}
