use super::*;
use std::collections::HashMap;

fn ranks(layers: &[Vec<usize>], count: usize) -> Vec<f32> {
    let mut result = vec![0.0; count];
    for layer in layers {
        for (rank, &node) in layer.iter().enumerate() {
            result[node] = rank as f32;
        }
    }
    result
}

fn crossings(layers: &[Vec<usize>], depths: &[usize], edges: &[(usize, usize)]) -> usize {
    let positions = ranks(layers, depths.len());
    let mut result = 0;
    for (i, &(a, b)) in edges.iter().enumerate() {
        if depths[a] >= depths[b] {
            continue;
        }
        for &(c, d) in &edges[i + 1..] {
            let start = depths[a].max(depths[c]);
            let end = depths[b].min(depths[d]);
            if depths[c] >= depths[d] || start >= end {
                continue;
            }
            let at = |from: usize, to: usize, depth: usize| {
                positions[from]
                    + (positions[to] - positions[from]) * (depth - depths[from]) as f32
                        / (depths[to] - depths[from]) as f32
            };
            if (at(a, b, start) - at(c, d, start)) * (at(a, b, end) - at(c, d, end)) < 0.0 {
                result += 1;
            }
        }
    }
    result
}

fn order_layers(layers: &mut Vec<Vec<usize>>, depths: &[usize], edges: &[(usize, usize)]) {
    let mut parents = vec![Vec::new(); depths.len()];
    let mut children = parents.clone();
    for &(parent, child) in edges {
        if depths[parent] < depths[child] {
            parents[child].push(parent);
            children[parent].push(child);
        }
    }
    let mut best = layers.clone();
    let mut best_crossings = crossings(layers, depths, edges);
    for _ in 0..8 {
        for forward in [true, false] {
            let indices: Vec<_> = if forward {
                (0..layers.len()).collect()
            } else {
                (0..layers.len()).rev().collect()
            };
            for depth in indices {
                let positions = ranks(layers, depths.len());
                let neighbors = if forward { &parents } else { &children };
                let score = |node: usize| {
                    if neighbors[node].is_empty() {
                        positions[node]
                    } else {
                        neighbors[node].iter().map(|&id| positions[id]).sum::<f32>()
                            / neighbors[node].len() as f32
                    }
                };
                layers[depth].sort_by(|&a, &b| score(a).total_cmp(&score(b)));
            }
            let count = crossings(layers, depths, edges);
            if count < best_crossings {
                best_crossings = count;
                best = layers.clone();
            }
        }
    }
    *layers = best;
}

pub(super) fn arrange(diagram: &mut Diagram, selected: &HashSet<u64>) {
    let mut items: Vec<_> = diagram
        .tables
        .iter()
        .enumerate()
        .filter(|(_, table)| selected.is_empty() || selected.contains(&table.id))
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
    let mut edges: Vec<_> = diagram
        .relationships
        .iter()
        .filter_map(|link| {
            Some((
                *indices.get(&link.to_table)?,
                *indices.get(&link.from_table)?,
            ))
        })
        .collect();
    edges.sort_unstable();
    edges.dedup();
    let depths = layout::dependency_depths(items.len(), &edges);
    let mut neighbors = vec![Vec::new(); items.len()];
    for &(parent, child) in &edges {
        neighbors[parent].push(child);
        neighbors[child].push(parent);
    }
    let bounds = items.iter().map(|item| item.2).reduce(Rect::union).unwrap();
    let gap = ROW_HEIGHT * 2.0;
    let origin = Pos2::new(bounds.left().max(0.0), bounds.top().max(0.0));
    let mut positions = vec![origin; items.len()];
    let mut visited = vec![false; items.len()];
    let mut top = origin.y;
    for root in 0..items.len() {
        if visited[root] {
            continue;
        }
        let mut component = Vec::new();
        let mut pending = vec![root];
        visited[root] = true;
        while let Some(node) = pending.pop() {
            component.push(node);
            for &neighbor in &neighbors[node] {
                if !visited[neighbor] {
                    visited[neighbor] = true;
                    pending.push(neighbor);
                }
            }
        }
        component.sort_unstable();
        let mut layers =
            vec![Vec::new(); component.iter().map(|&id| depths[id]).max().unwrap() + 1];
        for &node in &component {
            layers[depths[node]].push(node);
        }
        let component_edges: Vec<_> = edges
            .iter()
            .copied()
            .filter(|(parent, _)| component.binary_search(parent).is_ok())
            .collect();
        order_layers(&mut layers, &depths, &component_edges);
        let heights: Vec<f32> = layers
            .iter()
            .map(|layer| {
                layer
                    .iter()
                    .map(|&node| items[node].2.height())
                    .sum::<f32>()
                    + gap * layer.len().saturating_sub(1) as f32
            })
            .collect();
        let height = heights.iter().copied().fold(0.0_f32, f32::max);
        let mut x = origin.x;
        for (layer, layer_height) in layers.iter().zip(heights) {
            let mut y = top + (height - layer_height) / 2.0;
            let mut width = 0.0_f32;
            for &node in layer {
                positions[node] = Pos2::new(x, y);
                y += items[node].2.height() + gap;
                width = width.max(items[node].2.width());
            }
            x += width + TABLE_WIDTH;
        }
        top += height + gap * 2.0;
    }
    // Keep the arranged group clear of stationary tables without moving them.
    let stationary: Vec<_> = diagram
        .tables
        .iter()
        .filter(|table| !indices.contains_key(&table.id))
        .map(canvas::table_rect)
        .collect();
    loop {
        let mut shift = 0.0_f32;
        for (i, item) in items.iter().enumerate() {
            let rect = Rect::from_min_size(positions[i], item.2.size());
            for obstacle in &stationary {
                if rect.expand(gap / 2.0).intersects(*obstacle) {
                    shift = shift.max(obstacle.right() + gap - rect.left());
                }
            }
        }
        if shift == 0.0 {
            break;
        }
        for position in &mut positions {
            position.x += shift;
        }
    }
    for (item, position) in items.iter().zip(positions) {
        diagram.tables[item.0].x = position.x;
        diagram.tables[item.0].y = position.y;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordering_reduces_crossings_without_changing_layers() {
        let mut layers = vec![vec![0, 1], vec![2, 3]];
        let depths = [0, 0, 1, 1];
        let edges = [(0, 3), (1, 2)];
        assert_eq!(crossings(&layers, &depths, &edges), 1);
        order_layers(&mut layers, &depths, &edges);
        assert_eq!(crossings(&layers, &depths, &edges), 0);
        assert!(layers[0].iter().all(|&id| depths[id] == 0));
        assert!(layers[1].iter().all(|&id| depths[id] == 1));
    }

    #[test]
    fn whole_diagram_layout_layers_cycles_and_separates_components() {
        let mut diagram = Diagram::new();
        let ids: Vec<_> = (0..7).map(|_| diagram.add_table()).collect();
        for (child, parent) in [(1, 0), (2, 1), (1, 2), (3, 2), (5, 4)] {
            diagram.link_tables(ids[child], ids[parent]).unwrap();
        }
        let links = serde_json::to_string(&diagram.relationships).unwrap();
        arrange(&mut diagram, &HashSet::new());
        assert!(diagram.tables[0].x < diagram.tables[1].x);
        assert_eq!(
            diagram.tables[1].x - canvas::table_rect(&diagram.tables[0]).right(),
            TABLE_WIDTH,
        );
        assert_eq!(diagram.tables[1].x, diagram.tables[2].x);
        assert!(diagram.tables[2].x < diagram.tables[3].x);
        assert_eq!(
            diagram.tables[3].x - canvas::table_rect(&diagram.tables[2]).right(),
            TABLE_WIDTH,
        );
        let first = diagram.tables[..4]
            .iter()
            .map(canvas::table_rect)
            .reduce(Rect::union)
            .unwrap();
        let second = diagram.tables[4..6]
            .iter()
            .map(canvas::table_rect)
            .reduce(Rect::union)
            .unwrap();
        assert!(first.bottom() < second.top());
        assert!(second.bottom() < diagram.tables[6].y);
        for (i, table) in diagram.tables.iter().enumerate() {
            for other in &diagram.tables[i + 1..] {
                assert!(!canvas::table_rect(table).intersects(canvas::table_rect(other)));
            }
        }
        assert_eq!(
            serde_json::to_string(&diagram.relationships).unwrap(),
            links
        );
        diagram.validate().unwrap();
        let once = serde_json::to_string(&diagram).unwrap();
        arrange(&mut diagram, &HashSet::new());
        assert_eq!(serde_json::to_string(&diagram).unwrap(), once);
    }

    #[test]
    fn selection_layout_leaves_others_fixed_and_avoids_them() {
        let mut diagram = Diagram::new();
        let ids: Vec<_> = (0..4).map(|_| diagram.add_table()).collect();
        diagram.link_tables(ids[1], ids[0]).unwrap();
        diagram.link_tables(ids[2], ids[1]).unwrap();
        diagram.tables[3].x = 344.0;
        diagram.tables[3].y = 80.0;
        let before = diagram.tables[3].clone();
        arrange(&mut diagram, &HashSet::from([ids[0], ids[1], ids[2]]));
        assert_eq!(
            (diagram.tables[3].x, diagram.tables[3].y),
            (before.x, before.y)
        );
        for table in &diagram.tables[..3] {
            assert!(!canvas::table_rect(table).intersects(canvas::table_rect(&before)));
        }
        let once = serde_json::to_string(&diagram).unwrap();
        arrange(&mut diagram, &HashSet::from([ids[0]]));
        assert_eq!(serde_json::to_string(&diagram).unwrap(), once);
        arrange(&mut Diagram::new(), &HashSet::new());
    }
}
