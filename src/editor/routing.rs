use super::*;
use std::{
    cmp::Ordering,
    collections::{BinaryHeap, HashMap},
    sync::mpsc,
};

const CLEARANCE: f32 = 24.0;
const OBSTACLE_PADDING: f32 = 12.0;
const BEND_COST: f32 = 120.0;

#[derive(Clone, Debug, PartialEq)]
struct Geometry {
    tables: HashMap<u64, TableGeometry>,
    links: HashMap<u64, (u64, u64, u64, u64)>,
}

#[derive(Clone, Debug, PartialEq)]
struct TableGeometry {
    rect: Rect,
    columns: Vec<(u64, bool)>,
}

impl Geometry {
    fn new(diagram: &Diagram) -> Self {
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

    fn preserves_path(&self, previous: &Self, id: u64, path: &[Pos2]) -> bool {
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

type Paths = HashMap<u64, Vec<Pos2>>;

#[derive(Default)]
pub(super) struct RouteCache {
    geometry: Option<Geometry>,
    paths: Paths,
    worker: Option<mpsc::Receiver<(Geometry, Paths)>>,
}

impl RouteCache {
    pub(super) fn update(&mut self, diagram: &Diagram, ctx: &egui::Context) {
        let current = Geometry::new(diagram);
        if let Some(previous) = &self.geometry {
            if previous != &current {
                self.paths
                    .retain(|id, path| current.preserves_path(previous, *id, path));
            }
        }
        self.geometry = Some(current.clone());
        if let Some(worker) = &self.worker {
            match worker.try_recv() {
                Ok((geometry, paths)) => {
                    self.worker = None;
                    for (id, path) in paths {
                        if current.preserves_path(&geometry, id, &path) {
                            self.paths.entry(id).or_insert(path);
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
            .filter(|link| !self.paths.contains_key(&link.id))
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

    pub(super) fn path(&self, diagram: &Diagram, link: &Relationship) -> Option<Vec<Pos2>> {
        if diagram.connection_style == crate::diagram::ConnectionStyle::Straight
            && link.from_table != link.to_table
        {
            let (from, to) = canvas::relationship_points(diagram, link, Pos2::ZERO)?;
            return Some(vec![from, to]);
        }
        self.paths
            .get(&link.id)
            .cloned()
            .or_else(|| fallback(diagram, link))
    }
}

pub(super) fn route(diagram: &Diagram, link: &Relationship) -> Option<Vec<Pos2>> {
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

fn fallback(diagram: &Diagram, link: &Relationship) -> Option<Vec<Pos2>> {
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

fn crosses(a: Pos2, b: Pos2, rect: Rect) -> bool {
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
struct Visit {
    cost: f32,
    node: usize,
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

fn find_path(start: Pos2, end: Pos2, obstacles: &[Rect]) -> Option<Vec<Pos2>> {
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

fn simplify_path(path: Vec<Pos2>) -> Vec<Pos2> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(cache.path(&diagram, &diagram.relationships[1]).unwrap().len() > 2);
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
        let provisional = cache.path(&diagram, &diagram.relationships[0]).unwrap();
        assert_ne!(provisional.last(), original.last());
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
            let _ = crate::editor::test_frame(&ctx,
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
}
