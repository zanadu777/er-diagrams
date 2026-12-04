use super::*;
use std::collections::HashMap;

const TABLE_LANE: f32 = TABLE_WIDTH + 40.0;
const CONNECTION_LANE: f32 = TABLE_WIDTH;
const PITCH: f32 = TABLE_LANE + CONNECTION_LANE;
const INSET: f32 = 20.0;
const DROP_GAP: f32 = 2.0 * HEADER_HEIGHT;

pub(super) fn snap_x(x: f32) -> f32 {
    ((x - INSET) / PITCH).round().max(0.0) * PITCH + INSET
}

pub(super) fn make_room(diagram: &mut Diagram, selected: &HashSet<u64>) {
    let lanes: HashSet<_> = diagram
        .tables
        .iter()
        .filter(|table| selected.contains(&table.id))
        .map(|table| (snap_x(table.x) / PITCH) as usize)
        .collect();
    for lane in lanes {
        let mut order: Vec<_> = diagram
            .tables
            .iter()
            .enumerate()
            .filter(|(_, table)| (snap_x(table.x) / PITCH) as usize == lane)
            .map(|(index, _)| index)
            .collect();
        order.sort_by(|&a, &b| {
            canvas::table_rect(&diagram.tables[a])
                .center()
                .y
                .total_cmp(&canvas::table_rect(&diagram.tables[b]).center().y)
                .then_with(|| {
                    selected
                        .contains(&diagram.tables[b].id)
                        .cmp(&selected.contains(&diagram.tables[a].id))
                })
                .then_with(|| diagram.tables[a].id.cmp(&diagram.tables[b].id))
        });
        let Some(anchor) = order
            .iter()
            .position(|&index| selected.contains(&diagram.tables[index].id))
        else {
            continue;
        };
        for position in (0..anchor).rev() {
            let next_top = diagram.tables[order[position + 1]].y;
            let table = &mut diagram.tables[order[position]];
            let height = canvas::table_rect(table).height();
            table.y = table.y.min(next_top - DROP_GAP - height).max(0.0);
        }
        for position in 1..order.len() {
            let previous_bottom = canvas::table_rect(&diagram.tables[order[position - 1]]).bottom();
            let table = &mut diagram.tables[order[position]];
            table.y = table.y.max(previous_bottom + DROP_GAP);
        }
    }
}

pub(super) fn arrange(diagram: &mut Diagram) {
    let indices: HashMap<_, _> = diagram
        .tables
        .iter()
        .enumerate()
        .map(|(index, table)| (table.id, index))
        .collect();
    let mut edges: Vec<_> = diagram
        .relationships
        .iter()
        .filter_map(|link| {
            if link.from_table == link.to_table {
                return None;
            }
            Some((
                *indices.get(&link.to_table)?,
                *indices.get(&link.from_table)?,
            ))
        })
        .collect();
    edges.sort_unstable();
    edges.dedup();
    let depths = layout::dependency_depths(diagram.tables.len(), &edges);
    let mut connected = vec![false; diagram.tables.len()];
    for &(parent, child) in &edges {
        connected[parent] = true;
        connected[child] = true;
    }
    let mut order: Vec<_> = (0..diagram.tables.len()).collect();
    order.sort_by(|&a, &b| {
        diagram.tables[a]
            .y
            .total_cmp(&diagram.tables[b].y)
            .then_with(|| {
                diagram.tables[a]
                    .name
                    .to_lowercase()
                    .cmp(&diagram.tables[b].name.to_lowercase())
            })
            .then_with(|| diagram.tables[a].id.cmp(&diagram.tables[b].id))
    });
    let mut bottom = HashMap::<usize, f32>::new();
    for index in order {
        let depth = depths[index] + usize::from(connected[index]);
        let table = &mut diagram.tables[index];
        table.x = INSET + depth as f32 * PITCH;
        table.y = *bottom.get(&depth).unwrap_or(&INSET);
        bottom.insert(depth, canvas::table_rect(table).bottom() + ROW_HEIGHT * 2.0);
    }
}

pub(super) fn stripes(painter: &egui::Painter, canvas: Rect, scale: f32) {
    let visible = canvas.intersect(painter.clip_rect());
    let first = ((visible.left() - canvas.left()) / (PITCH * scale))
        .floor()
        .max(0.0) as usize;
    let last = ((visible.right() - canvas.left()) / (PITCH * scale))
        .ceil()
        .max(0.0) as usize;
    for lane in first..last {
        let left = canvas.left() + lane as f32 * PITCH * scale;
        let table = Rect::from_min_max(
            Pos2::new(left, canvas.top()),
            Pos2::new(left + TABLE_LANE * scale, canvas.bottom()),
        );
        painter.rect_filled(table, 0.0, Color32::from_rgb(227, 238, 248));
        let connection = Rect::from_min_max(
            Pos2::new(table.right(), canvas.top()),
            Pos2::new(left + PITCH * scale, canvas.bottom()),
        );
        painter.rect_filled(connection, 0.0, Color32::from_rgb(246, 246, 240));
    }
}

impl Editor {
    pub(super) fn begin_columnar(&mut self) -> Option<HashMap<u64, [f32; 2]>> {
        if self.active_tab != DesignTab::Columnar {
            return None;
        }
        let original = self
            .diagram
            .tables
            .iter()
            .map(|table| (table.id, [table.x, table.y]))
            .collect();
        let mut occupied: HashMap<usize, f32> = HashMap::new();
        for table in &mut self.diagram.tables {
            if let Some(position) = self.diagram.columnar_positions.get(&table.id) {
                table.x = snap_x(position[0]);
                table.y = position[1];
                let lane = (table.x / PITCH) as usize;
                let bottom = canvas::table_rect(table).bottom() + ROW_HEIGHT * 2.0;
                occupied
                    .entry(lane)
                    .and_modify(|end| *end = end.max(bottom))
                    .or_insert(bottom);
            }
        }
        for table in &mut self.diagram.tables {
            if !self.diagram.columnar_positions.contains_key(&table.id) {
                table.x = snap_x(table.x);
                let lane = (table.x / PITCH) as usize;
                table.y = table.y.max(*occupied.get(&lane).unwrap_or(&20.0));
                occupied.insert(lane, canvas::table_rect(table).bottom() + ROW_HEIGHT * 2.0);
                self.diagram
                    .columnar_positions
                    .insert(table.id, [table.x, table.y]);
            }
        }
        Some(original)
    }

    pub(super) fn end_columnar(&mut self, original: Option<HashMap<u64, [f32; 2]>>) {
        let Some(original) = original else { return };
        for table in &mut self.diagram.tables {
            self.diagram
                .columnar_positions
                .insert(table.id, [snap_x(table.x), table.y.max(0.0)]);
            if let Some(position) = original.get(&table.id) {
                [table.x, table.y] = *position;
            }
        }
        self.diagram
            .columnar_positions
            .retain(|id, _| original.contains_key(id));
    }

    pub(super) fn move_columnar(&mut self, delta: Vec2) {
        self.columnar_drag_remainder += delta.x;
        let lanes = (self.columnar_drag_remainder / PITCH).round();
        let left = self
            .diagram
            .tables
            .iter()
            .filter(|table| self.selected_tables.contains(&table.id))
            .map(|table| table.x)
            .reduce(f32::min)
            .unwrap_or(INSET);
        let horizontal = (lanes * PITCH).max(INSET - left);
        self.columnar_drag_remainder -= horizontal;
        canvas::move_selection(
            &mut self.diagram,
            &self.selected_tables,
            Vec2::new(horizontal, delta.y),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_inspector_depth_always_matches_column_for_directed_graphs() {
        let pairs: Vec<_> = (0..4)
            .flat_map(|parent| (0..4).filter(move |&child| child != parent).map(move |child| (parent, child)))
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
                    assert_eq!(table.x, INSET + depth as f32 * PITCH, "graph mask {mask}, table {}", table.id);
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
            let _ = crate::editor::test_frame(&ctx,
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
            crate::editor::test_frame(&ctx,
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
            let _ = crate::editor::test_frame(&ctx,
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
}
