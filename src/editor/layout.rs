use super::{canvas, *};
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Start,
    Center,
    End,
}

#[derive(Clone, Copy, Debug)]
pub enum Action {
    Align(Axis, Anchor),
    Distribute(Axis, Anchor),
}

impl Action {
    pub fn label(self) -> &'static str {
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

    pub fn minimum_selection(self) -> usize {
        match self {
            Self::Distribute(..) => 3,
            _ => 2,
        }
    }

    pub fn apply(self, diagram: &mut Diagram, selected: &HashSet<u64>) {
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

pub const ALIGN_ACTIONS: [Action; 6] = [
    Action::Align(Axis::Horizontal, Anchor::Start),
    Action::Align(Axis::Horizontal, Anchor::Center),
    Action::Align(Axis::Horizontal, Anchor::End),
    Action::Align(Axis::Vertical, Anchor::Start),
    Action::Align(Axis::Vertical, Anchor::Center),
    Action::Align(Axis::Vertical, Anchor::End),
];

pub const DISTRIBUTE_ACTIONS: [Action; 6] = [
    Action::Distribute(Axis::Vertical, Anchor::Start),
    Action::Distribute(Axis::Vertical, Anchor::Center),
    Action::Distribute(Axis::Vertical, Anchor::End),
    Action::Distribute(Axis::Horizontal, Anchor::Start),
    Action::Distribute(Axis::Horizontal, Anchor::Center),
    Action::Distribute(Axis::Horizontal, Anchor::End),
];

pub fn coordinate(rect: Rect, axis: Axis, anchor: Anchor) -> f32 {
    match (axis, anchor) {
        (Axis::Horizontal, Anchor::Start) => rect.left(),
        (Axis::Horizontal, Anchor::Center) => rect.center().x,
        (Axis::Horizontal, Anchor::End) => rect.right(),
        (Axis::Vertical, Anchor::Start) => rect.top(),
        (Axis::Vertical, Anchor::Center) => rect.center().y,
        (Axis::Vertical, Anchor::End) => rect.bottom(),
    }
}

pub fn translate(table: &mut Table, axis: Axis, delta: f32) {
    match axis {
        Axis::Horizontal => table.x += delta,
        Axis::Vertical => table.y += delta,
    }
}

pub fn align(diagram: &mut Diagram, selected: &HashSet<u64>, axis: Axis, anchor: Anchor) {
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

pub fn distribute(diagram: &mut Diagram, selected: &HashSet<u64>, axis: Axis, anchor: Anchor) {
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

pub fn stack(diagram: &mut Diagram, selected: &HashSet<u64>, axis: Axis) {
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

pub fn dependency_depths(count: usize, edges: &[(usize, usize)]) -> Vec<usize> {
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

pub fn stack_parent_child(diagram: &mut Diagram, selected: &HashSet<u64>) {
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

pub fn toolbar(ui: &mut egui::Ui, diagram: &mut Diagram, selected: &HashSet<u64>, columnar: bool) {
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
        ui.menu_button("Grouped layouts", |ui| {
            ui.label("Arrange related tables in bounded groups.");
            let id = ui.make_persistent_id("group_size");
            let mut size = ui.ctx().data_mut(|data| data.get_temp::<usize>(id).unwrap_or(15));
            ui.horizontal(|ui| {
                ui.label("Maximum tables per group");
                ui.add(egui::DragValue::new(&mut size).range(1..=100));
            });
            ui.ctx().data_mut(|data| data.insert_temp(id, size));
            for (label, arrangement) in [
                ("Grid", super::auto_layout::GroupArrangement::Grid),
                ("Row", super::auto_layout::GroupArrangement::Row),
                ("Column", super::auto_layout::GroupArrangement::Column),
            ] {
                if ui.add_enabled(
                    if columnar || selected.is_empty() { diagram.tables.len() >= 2 } else { count >= 2 },
                    egui::Button::new(label),
                ).clicked() {
                    super::auto_layout::arrange_groups(diagram, selected, columnar, size, arrangement);
                    ui.close();
                }
            }
            ui.label("All relationship lines remain visible.");
        });
    });
}

pub fn action_button(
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

pub fn draw_icon(ui: &egui::Ui, rect: Rect, action: Action, enabled: bool) {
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
