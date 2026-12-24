use super::*;
use std::{
    cmp::Ordering,
    collections::{BinaryHeap, HashMap},
    sync::mpsc,
};

pub const CLEARANCE: f32 = 24.0;
pub const OBSTACLE_PADDING: f32 = 12.0;
pub const BEND_COST: f32 = 120.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Geometry {
    pub tables: HashMap<u64, TableGeometry>,
    pub links: HashMap<u64, (u64, u64, u64, u64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableGeometry {
    pub rect: Rect,
    pub columns: Vec<(u64, bool)>,
}

impl Geometry {
    pub fn matches(&self, diagram: &Diagram) -> bool {
        self.tables.len() == diagram.tables.len() && self.links.len() == diagram.relationships.len()
            && diagram.tables.iter().all(|table| self.tables.get(&table.id).is_some_and(|saved|
                saved.rect == canvas::table_rect(table)
                    && saved.columns.iter().copied().eq(table.columns.iter().map(|column| (column.id, column.primary_key)))))
            && diagram.relationships.iter().all(|link| self.links.get(&link.id)
                == Some(&(link.from_table, link.from_column, link.to_table, link.to_column)))
    }

    pub fn new(diagram: &Diagram) -> Self {
        Self {
            tables: diagram
                .tables
                .iter()
                .map(|table| {
                    (
                        table.id,
                        TableGeometry {
                            rect: canvas::table_rect(table),
                            columns: table
                                .columns
                                .iter()
                                .map(|column| (column.id, column.primary_key))
                                .collect(),
                        },
                    )
                })
                .collect(),
            links: diagram
                .relationships
                .iter()
                .map(|link| {
                    (
                        link.id,
                        (
                            link.from_table,
                            link.from_column,
                            link.to_table,
                            link.to_column,
                        ),
                    )
                })
                .collect(),
        }
    }

    pub fn preserves_path(&self, previous: &Self, id: u64, path: &[Pos2]) -> bool {
        let Some(link) = self.links.get(&id) else {
            return false;
        };
        if previous.links.get(&id) != Some(link)
            || [link.0, link.2]
                .iter()
                .any(|id| self.tables.get(id) != previous.tables.get(id))
        {
            return false;
        }
        !self.tables.iter().any(|(id, table)| {
            previous.tables.get(id).map(|old| old.rect) != Some(table.rect)
                && path.windows(2).any(|segment| {
                    crosses(segment[0], segment[1], table.rect.expand(OBSTACLE_PADDING))
                })
        })
    }
}

pub type Paths = HashMap<u64, Vec<Pos2>>;

pub struct DragRoute {
    pub from_table: u64,
    pub origin: Pos2,
    pub path: Vec<Pos2>,
}

#[derive(Default)]
pub struct RouteCache {
    pub geometry: Option<Geometry>,
    pub paths: Paths,
    pub previous_paths: Paths,
    pub worker: Option<mpsc::Receiver<(Geometry, Paths)>>,
    pub validate_paths: bool,
    pub drag_routes: HashMap<u64, DragRoute>,
}

impl RouteCache {
    pub fn has_geometry(&self) -> bool {
        self.geometry.is_some()
    }

    pub fn restore(saved: Option<crate::diagram::SavedRoutes>) -> Self {
        let Some(saved) = saved else { return Self::default(); };
        let valid_rect = |rect: &[f32; 4]| rect.iter().all(|v| v.is_finite())
            && rect[0] <= rect[2] && rect[1] <= rect[3];
        if saved.tables.values().any(|table| !valid_rect(&table.rect)) {
            return Self::default();
        }
        let geometry = Geometry {
            tables: saved.tables.into_iter().map(|(id, table)| {
                (id, TableGeometry {
                    rect: Rect::from_min_max(Pos2::new(table.rect[0], table.rect[1]), Pos2::new(table.rect[2], table.rect[3])),
                    columns: table.columns,
                })
            }).collect(),
            links: saved.links.into_iter().map(|(id, [a, b, c, d])| (id, (a, b, c, d))).collect(),
        };
        let paths = saved.paths.into_iter().filter_map(|(id, points)| {
            if points.len() < 2 || points.iter().any(|p| !p[0].is_finite() || !p[1].is_finite())
                || points.windows(2).any(|p| p[0][0] != p[1][0] && p[0][1] != p[1][1]) {
                return None;
            }
            Some((id, points.into_iter().map(|p| Pos2::new(p[0], p[1])).collect()))
        }).collect();
        Self { geometry: Some(geometry), paths, previous_paths: Paths::new(), worker: None, validate_paths: true, drag_routes: HashMap::new() }
    }

    pub fn begin_selection_drag(&mut self, diagram: &Diagram, selected: &HashSet<u64>) {
        if !self.drag_routes.is_empty() {
            return;
        }
        for link in &diagram.relationships {
            if !selected.contains(&link.from_table) || !selected.contains(&link.to_table) {
                continue;
            }
            let Some(table) = diagram.tables.iter().find(|table| table.id == link.from_table) else { continue };
            let Some(path) = self.path(diagram, link).or_else(|| fallback(diagram, link)) else { continue };
            self.drag_routes.insert(link.id, DragRoute {
                from_table: link.from_table,
                origin: Pos2::new(table.x, table.y),
                path,
            });
        }
    }

    pub fn finish_selection_drag(&mut self, diagram: &Diagram) {
        for (id, route) in std::mem::take(&mut self.drag_routes) {
            if let Some(table) = diagram.tables.iter().find(|table| table.id == route.from_table) {
                let delta = Pos2::new(table.x, table.y) - route.origin;
                if delta != Vec2::ZERO {
                    self.paths.remove(&id);
                    self.previous_paths.insert(id, route.path.into_iter().map(|point| point + delta).collect());
                }
            }
        }
    }

    pub fn snapshot(&mut self, diagram: &Diagram) -> Option<crate::diagram::SavedRoutes> {
        let current = self.reconcile(diagram);
        let mut paths = std::collections::BTreeMap::new();
        for link in &diagram.relationships {
            if !self.paths.contains_key(&link.id) {
                if let Some(path) = route(diagram, link) {
                    self.paths.insert(link.id, path);
                    self.previous_paths.remove(&link.id);
                }
            }
            if let Some(path) = self.paths.get(&link.id) {
                paths.insert(link.id, path.iter().map(|p| [p.x, p.y]).collect());
            }
        }
        Some(crate::diagram::SavedRoutes {
            tables: current.tables.into_iter().map(|(id, table)| {
                (id, crate::diagram::SavedRouteTable {
                    rect: [table.rect.min.x, table.rect.min.y, table.rect.max.x, table.rect.max.y],
                    columns: table.columns,
                })
            }).collect(),
            links: current.links.into_iter().map(|(id, (a, b, c, d))| (id, [a, b, c, d])).collect(),
            paths,
        })
    }

    pub fn update(&mut self, diagram: &Diagram, ctx: &egui::Context) {
        if self.worker.is_none() && !self.validate_paths
            && self.geometry.as_ref().is_some_and(|geometry| geometry.matches(diagram))
            && diagram.relationships.iter().all(|link| self.paths.contains_key(&link.id)
                || self.drag_routes.contains_key(&link.id)) {
            return;
        }
        let current = self.reconcile(diagram);
        if let Some(worker) = &self.worker {
            match worker.try_recv() {
                Ok((geometry, paths)) => {
                    self.worker = None;
                    for (id, path) in paths {
                        if !self.drag_routes.contains_key(&id) && current.preserves_path(&geometry, id, &path) {
                            self.paths.entry(id).or_insert(path);
                            self.previous_paths.remove(&id);
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => self.worker = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.worker.is_some() {
            return;
        }
        let pending: Vec<_> = diagram
            .relationships
            .iter()
            .filter(|link| !self.paths.contains_key(&link.id) && !self.drag_routes.contains_key(&link.id))
            .cloned()
            .collect();
        if pending.is_empty() {
            return;
        }
        let snapshot = diagram.clone();
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let paths = pending
                .iter()
                .filter_map(|link| route(&snapshot, link).map(|path| (link.id, path)))
                .collect();
            let _ = sender.send((current, paths));
            ctx.request_repaint();
        });
        self.worker = Some(receiver);
    }

    pub fn reconcile(&mut self, diagram: &Diagram) -> Geometry {
        let current = Geometry::new(diagram);
        if let Some(previous) = &self.geometry {
            if previous != &current {
                self.previous_paths.retain(|id, _| current.links.get(id).is_some()
                    && current.links.get(id) == previous.links.get(id));
                self.paths.retain(|id, path| {
                    if current.preserves_path(previous, *id, path) {
                        true
                    } else {
                        if current.links.get(id).is_some() && current.links.get(id) == previous.links.get(id) {
                            self.previous_paths.insert(*id, path.clone());
                        }
                        false
                    }
                });
            }
        }
        if self.validate_paths {
            let links: HashMap<_, _> = diagram.relationships.iter().map(|link| (link.id, link)).collect();
            self.paths.retain(|id, path| {
                links.get(id).is_some_and(|link| valid_endpoints(diagram, link, path))
            });
            self.validate_paths = false;
        }
        self.geometry = Some(current.clone());
        current
    }

    pub fn path(&self, diagram: &Diagram, link: &Relationship) -> Option<Vec<Pos2>> {
        if let Some(route) = self.drag_routes.get(&link.id) {
            let table = diagram.tables.iter().find(|table| table.id == route.from_table)?;
            let delta = Pos2::new(table.x, table.y) - route.origin;
            return Some(route.path.iter().map(|point| *point + delta).collect());
        }
        if link.from_table != link.to_table && diagram.connection_style != crate::diagram::ConnectionStyle::Orthogonal {
            let (from, to) = canvas::relationship_points(diagram, link, Pos2::ZERO)?;
            let direct = match diagram.connection_style {
                crate::diagram::ConnectionStyle::Straight => vec![from, to],
                crate::diagram::ConnectionStyle::Curved => curved_path(from, to),
                crate::diagram::ConnectionStyle::Orthogonal => unreachable!(),
            };
            if path_clear(diagram, &direct) {
                return Some(direct);
            }
            let routed = self.paths.get(&link.id).or_else(|| self.previous_paths.get(&link.id))?;
            if diagram.connection_style == crate::diagram::ConnectionStyle::Curved {
                let rounded = rounded_path(diagram, routed);
                if path_clear(diagram, &rounded) {
                    return Some(rounded);
                }
            }
            return Some(routed.clone());
        }
        self.paths.get(&link.id).or_else(|| self.previous_paths.get(&link.id)).cloned()
    }

    pub fn has_pending_paths(&self, diagram: &Diagram) -> bool {
        diagram.relationships.iter().any(|link| {
            !self.drag_routes.contains_key(&link.id) && !self.paths.contains_key(&link.id)
                && (diagram.connection_style == crate::diagram::ConnectionStyle::Orthogonal
                    || link.from_table == link.to_table
                    || self.path(diagram, link).is_none())
        })
    }
}

pub fn segment_intersects_rect(a: Pos2, b: Pos2, rect: Rect) -> bool {
    // Ignore contact with the outline, including the connector's own ports.
    let rect = rect.shrink(0.01);
    let mut low = 0.0_f32;
    let mut high = 1.0_f32;
    for (start, delta, min, max) in [
        (a.x, b.x - a.x, rect.left(), rect.right()),
        (a.y, b.y - a.y, rect.top(), rect.bottom()),
    ] {
        if delta == 0.0 {
            if start < min || start > max {
                return false;
            }
        } else {
            let first = (min - start) / delta;
            let second = (max - start) / delta;
            low = low.max(first.min(second));
            high = high.min(first.max(second));
            if low > high {
                return false;
            }
        }
    }
    true
}

pub fn path_clear(diagram: &Diagram, path: &[Pos2]) -> bool {
    let Some(bounds) = path.iter().copied().map(|p| Rect::from_min_max(p, p))
        .reduce(Rect::union) else { return true; };
    diagram.tables.iter().all(|table| {
        let rect = canvas::table_rect(table);
        !bounds.intersects(rect)
            || path.windows(2).all(|pair| !segment_intersects_rect(pair[0], pair[1], rect))
    })
}

pub fn rounded_path(diagram: &Diagram, path: &[Pos2]) -> Vec<Pos2> {
    if path.len() < 3 || path.windows(2).any(|p| p[0].x != p[1].x && p[0].y != p[1].y) {
        return path.to_vec();
    }
    let mut result = vec![path[0]];
    for points in path.windows(3) {
        let [before, corner, after] = [points[0], points[1], points[2]];
        let incoming = corner - before;
        let outgoing = after - corner;
        let mut radius = 96.0_f32.min(incoming.length() / 2.0).min(outgoing.length() / 2.0);
        let mut curve = Vec::new();
        while radius >= 0.5 {
            let start = corner - incoming.normalized() * radius;
            let end = corner + outgoing.normalized() * radius;
            curve.clear();
            curve.push(start);
            for i in 1..=16 {
                let t = i as f32 / 16.0;
                let u = 1.0 - t;
                curve.push(Pos2::ZERO + start.to_vec2() * (u * u)
                    + corner.to_vec2() * (2.0 * u * t) + end.to_vec2() * (t * t));
            }
            if path_clear(diagram, &curve) {
                break;
            }
            radius *= 0.5;
        }
        if radius >= 0.5 {
            result.extend(curve);
        } else {
            result.push(corner);
        }
    }
    result.push(*path.last().unwrap());
    result
}

pub fn curved_path(from: Pos2, to: Pos2) -> Vec<Pos2> {
    let direction = if to.x >= from.x { 1.0 } else { -1.0 };
    let handle = ((from.x - to.x).abs() * 0.5).clamp(35.0, 300.0);
    let first = from + Vec2::new(direction * handle, 0.0);
    let second = to - Vec2::new(direction * handle, 0.0);
    const SEGMENTS: usize = 64;
    (0..=SEGMENTS).map(|i| {
        let t = i as f32 / SEGMENTS as f32;
        let u = 1.0 - t;
        Pos2::ZERO + from.to_vec2() * (u * u * u)
            + first.to_vec2() * (3.0 * u * u * t)
            + second.to_vec2() * (3.0 * u * t * t)
            + to.to_vec2() * (t * t * t)
    }).collect()
}

pub fn valid_endpoints(diagram: &Diagram, link: &Relationship, path: &[Pos2]) -> bool {
    let Some((from, to)) = canvas::relationship_points(diagram, link, Pos2::ZERO) else { return false; };
    let Some(source) = diagram.tables.iter().find(|table| table.id == link.from_table) else { return false; };
    let Some(target) = diagram.tables.iter().find(|table| table.id == link.to_table) else { return false; };
    let endpoint = |point: Pos2, table: &Table, y: f32| {
        point.y == y && (point.x == table.x || point.x == table.x + TABLE_WIDTH)
    };
    path.first().is_some_and(|p| endpoint(*p, source, from.y))
        && path.last().is_some_and(|p| endpoint(*p, target, to.y))
}

pub fn route(diagram: &Diagram, link: &Relationship) -> Option<Vec<Pos2>> {
    let (from, to) = canvas::relationship_points(diagram, link, Pos2::ZERO)?;
    let source = diagram.tables.iter().find(|t| t.id == link.from_table)?;
    let target = diagram.tables.iter().find(|t| t.id == link.to_table)?;
    let obstacles: Vec<_> = diagram
        .tables
        .iter()
        .map(|t| canvas::table_rect(t).expand(OBSTACLE_PADDING))
        .collect();
    let mut best: Option<(f32, Vec<Pos2>)> = None;
    for source_right in [true, false] {
        for target_right in [false, true] {
            let start = Pos2::new(
                source.x + if source_right { TABLE_WIDTH } else { 0.0 },
                from.y,
            );
            let end = Pos2::new(
                target.x + if target_right { TABLE_WIDTH } else { 0.0 },
                to.y,
            );
            let exit = start + Vec2::new(if source_right { CLEARANCE } else { -CLEARANCE }, 0.0);
            let entry = end + Vec2::new(if target_right { CLEARANCE } else { -CLEARANCE }, 0.0);
            if exit.x < 0.0 || entry.x < 0.0 {
                continue;
            }
            if diagram.tables.iter().any(|table| {
                (table.id != source.id && crosses(start, exit, canvas::table_rect(table)))
                    || (table.id != target.id && crosses(entry, end, canvas::table_rect(table)))
            }) {
                continue;
            }
            if let Some(mut path) = find_path(exit, entry, &obstacles) {
                path.insert(0, start);
                path.push(end);
                let path = simplify_path(path);
                let length: f32 = path.windows(2).map(|p| p[0].distance(p[1])).sum();
                let cost = length + path.len().saturating_sub(2) as f32 * BEND_COST;
                if best.as_ref().is_none_or(|(best_cost, _)| cost < *best_cost) {
                    best = Some((cost, path));
                }
            }
        }
    }
    if let Some((_, path)) = best {
        return Some(path);
    }
    fallback(diagram, link)
}

pub fn fallback(diagram: &Diagram, link: &Relationship) -> Option<Vec<Pos2>> {
    let (from, to) = canvas::relationship_points(diagram, link, Pos2::ZERO)?;
    // Overlapping entities or pending routing may leave no unobstructed exit.
    let middle = if link.from_table == link.to_table {
        from.x + 35.0
    } else {
        (from.x + to.x) / 2.0
    };
    Some(vec![
        from,
        Pos2::new(middle, from.y),
        Pos2::new(middle, to.y),
        to,
    ])
}

pub fn crosses(a: Pos2, b: Pos2, rect: Rect) -> bool {
    if a.y == b.y {
        a.y > rect.top()
            && a.y < rect.bottom()
            && a.x.min(b.x) < rect.right()
            && a.x.max(b.x) > rect.left()
    } else {
        a.x > rect.left()
            && a.x < rect.right()
            && a.y.min(b.y) < rect.bottom()
            && a.y.max(b.y) > rect.top()
    }
}

#[derive(Clone, Copy)]
pub struct Visit {
    pub cost: f32,
    pub node: usize,
}
impl PartialEq for Visit {
    fn eq(&self, other: &Self) -> bool {
        self.cost == other.cost && self.node == other.node
    }
}
impl Eq for Visit {}
impl PartialOrd for Visit {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Visit {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| self.node.cmp(&other.node))
    }
}

pub fn find_path(start: Pos2, end: Pos2, obstacles: &[Rect]) -> Option<Vec<Pos2>> {
    let mut xs = vec![start.x, end.x];
    let mut ys = vec![start.y, end.y];
    for rect in obstacles {
        xs.extend([rect.left(), rect.right()]);
        ys.extend([rect.top(), rect.bottom()]);
    }
    xs.retain(|x| *x >= 0.0);
    ys.retain(|y| *y >= 0.0);
    xs.sort_by(f32::total_cmp);
    xs.dedup();
    ys.sort_by(f32::total_cmp);
    ys.dedup();
    let width = xs.len();
    let point = |node: usize| Pos2::new(xs[node % width], ys[node / width]);
    let index = |p: Pos2| {
        ys.iter().position(|y| *y == p.y).unwrap() * width
            + xs.iter().position(|x| *x == p.x).unwrap()
    };
    let start_node = index(start);
    let end_node = index(end);
    // Each grid point has separate horizontal/vertical arrival states, so a
    // slightly longer straight approach can beat a shorter zigzag.
    let mut costs = vec![f32::INFINITY; width * ys.len() * 2];
    let mut previous = vec![None; costs.len()];
    let mut queue = BinaryHeap::new();
    let start_state = start_node * 2;
    costs[start_state] = 0.0;
    queue.push(Visit {
        cost: 0.0,
        node: start_state,
    });
    let mut best_end = None;
    let mut best_cost = f32::INFINITY;
    while let Some(Visit { cost, node: state }) = queue.pop() {
        if cost > costs[state] || cost >= best_cost {
            continue;
        }
        let node = state / 2;
        let direction = state % 2;
        if node == end_node {
            // Both table ports have horizontal entry/exit stubs.
            let total = cost + if direction == 1 { BEND_COST } else { 0.0 };
            if total < best_cost {
                best_cost = total;
                best_end = Some(state);
            }
            continue;
        }
        let x = node % width;
        let y = node / width;
        let neighbors = [
            (x > 0).then(|| node - 1),
            (x + 1 < width).then(|| node + 1),
            (y > 0).then(|| node - width),
            (y + 1 < ys.len()).then(|| node + width),
        ];
        for next in neighbors.into_iter().flatten() {
            let a = point(node);
            let b = point(next);
            if obstacles.iter().any(|rect| crosses(a, b, *rect)) {
                continue;
            }
            let next_direction = usize::from(a.x == b.x);
            let next_state = next * 2 + next_direction;
            let next_cost = cost
                + a.distance(b)
                + if direction != next_direction {
                    BEND_COST
                } else {
                    0.0
                };
            if next_cost < costs[next_state] {
                costs[next_state] = next_cost;
                previous[next_state] = Some(state);
                queue.push(Visit {
                    cost: next_cost,
                    node: next_state,
                });
            }
        }
    }
    let mut cursor = best_end?;
    let mut path = vec![end];
    while cursor != start_state {
        cursor = previous[cursor]?;
        path.push(point(cursor / 2));
    }
    path.reverse();
    Some(simplify_path(path))
}

pub fn simplify_path(path: Vec<Pos2>) -> Vec<Pos2> {
    let mut result: Vec<Pos2> = Vec::new();
    for point in path {
        if result.last() == Some(&point) {
            continue;
        }
        while result.len() >= 2 {
            let a = result[result.len() - 2];
            let b = result[result.len() - 1];
            if ((a.x == b.x && b.x == point.x) || (a.y == b.y && b.y == point.y))
                && (b - a).dot(point - b) >= 0.0
            {
                result.pop();
            } else {
                break;
            }
        }
        result.push(point);
    }
    result
}
