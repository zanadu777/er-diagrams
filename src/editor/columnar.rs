use super::*;
use std::collections::HashMap;

pub const TABLE_LANE: f32 = TABLE_WIDTH + 40.0;
pub const CONNECTION_LANE: f32 = TABLE_WIDTH;
pub const PITCH: f32 = TABLE_LANE + CONNECTION_LANE;
pub const INSET: f32 = 20.0;
pub const DROP_GAP: f32 = 2.0 * HEADER_HEIGHT;

pub fn snap_x(x: f32) -> f32 {
    ((x - INSET) / PITCH).round().max(0.0) * PITCH + INSET
}

pub fn make_room(diagram: &mut Diagram, selected: &HashSet<u64>) {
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

pub fn arrange(diagram: &mut Diagram) {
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

pub fn stripes(painter: &egui::Painter, canvas: Rect, scale: f32, physical: bool) {
    let (lane_fill, gap_fill) = if physical {
        (Color32::from_rgb(222, 238, 222), canvas::PHYSICAL_BACKGROUND)
    } else {
        (Color32::from_rgb(222, 237, 250), canvas::LOGICAL_BACKGROUND)
    };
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
        painter.rect_filled(table, 0.0, lane_fill);
        let connection = Rect::from_min_max(
            Pos2::new(table.right(), canvas.top()),
            Pos2::new(left + PITCH * scale, canvas.bottom()),
        );
        painter.rect_filled(connection, 0.0, gap_fill);
    }
}

impl Editor {
    pub fn begin_columnar(&mut self) -> Option<HashMap<u64, [f32; 2]>> {
        if self.active_tab != DesignTab::Columnar {
            return None;
        }
        std::mem::swap(&mut self.route_cache, &mut self.columnar_route_cache);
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

    pub fn end_columnar(&mut self, original: Option<HashMap<u64, [f32; 2]>>) {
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
        std::mem::swap(&mut self.route_cache, &mut self.columnar_route_cache);
    }

    pub fn move_columnar(&mut self, delta: Vec2) {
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
