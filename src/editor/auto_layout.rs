use super::*;
use std::collections::HashMap;

pub fn ranks(layers: &[Vec<usize>], count: usize) -> Vec<f32> {
    let mut result = vec![0.0; count];
    for layer in layers {
        for (rank, &node) in layer.iter().enumerate() {
            result[node] = rank as f32;
        }
    }
    result
}

pub fn crossings(layers: &[Vec<usize>], depths: &[usize], edges: &[(usize, usize)]) -> usize {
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

pub fn order_layers(layers: &mut Vec<Vec<usize>>, depths: &[usize], edges: &[(usize, usize)]) {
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

pub fn arrange(diagram: &mut Diagram, selected: &HashSet<u64>) {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupArrangement {
    Grid,
    Row,
    Column,
}

pub type GroupLayout = (Vec<(u64, Pos2)>, Vec2);

pub fn pack_groups(
    layouts: Vec<GroupLayout>,
    arrangement: GroupArrangement,
    columnar: bool,
) -> GroupLayout {
    let columns = match arrangement {
        GroupArrangement::Row => layouts.len(),
        GroupArrangement::Column => 1,
        GroupArrangement::Grid => (layouts.len() as f64).sqrt().ceil() as usize,
    };
    let rows = layouts.len().div_ceil(columns);
    let mut widths = vec![0.0_f32; columns];
    let mut heights = vec![0.0_f32; rows];
    for (i, (_, size)) in layouts.iter().enumerate() {
        widths[i % columns] = widths[i % columns].max(size.x);
        heights[i / columns] = heights[i / columns].max(size.y);
    }
    let mut xs = vec![0.0; columns];
    for i in 1..columns {
        let step = widths[i - 1] + TABLE_WIDTH;
        xs[i] = xs[i - 1]
            + if columnar {
                (step / super::columnar::PITCH).ceil() * super::columnar::PITCH
            } else {
                step
            };
    }
    let mut ys = vec![0.0; rows];
    for i in 1..rows {
        ys[i] = ys[i - 1] + heights[i - 1] + ROW_HEIGHT * 4.0;
    }
    let size = Vec2::new(
        xs.iter()
            .zip(&widths)
            .map(|(x, width)| x + width)
            .fold(0.0, f32::max),
        ys.iter()
            .zip(&heights)
            .map(|(y, height)| y + height)
            .fold(0.0, f32::max),
    );
    let mut positions = Vec::new();
    for (i, (group, _)) in layouts.into_iter().enumerate() {
        positions.extend(group.into_iter().map(|(id, offset)| {
            (
                id,
                Pos2::new(xs[i % columns] + offset.x, ys[i / columns] + offset.y),
            )
        }));
    }
    (positions, size)
}

/// Arrange bounded, connected groups while keeping every relationship in the diagram.
pub fn arrange_groups(
    diagram: &mut Diagram,
    selected: &HashSet<u64>,
    columnar: bool,
    max_group: usize,
    arrangement: GroupArrangement,
) {
    let mut ids: Vec<_> = diagram
        .tables
        .iter()
        .filter(|table| columnar || selected.is_empty() || selected.contains(&table.id))
        .map(|table| table.id)
        .collect();
    if ids.len() < 2 {
        return;
    }
    ids.sort_unstable();
    let included: HashSet<_> = ids.iter().copied().collect();
    let mut neighbors: HashMap<u64, Vec<u64>> = ids.iter().map(|&id| (id, Vec::new())).collect();
    for link in &diagram.relationships {
        if link.from_table != link.to_table
            && included.contains(&link.from_table)
            && included.contains(&link.to_table)
        {
            neighbors
                .get_mut(&link.from_table)
                .unwrap()
                .push(link.to_table);
            neighbors
                .get_mut(&link.to_table)
                .unwrap()
                .push(link.from_table);
        }
    }
    for adjacent in neighbors.values_mut() {
        adjacent.sort_unstable();
        adjacent.dedup();
    }

    let mut remaining: std::collections::BTreeSet<_> = ids.iter().copied().collect();
    let mut components = Vec::new();
    while let Some(&root) = remaining.iter().next() {
        let mut pending = std::collections::VecDeque::from([root]);
        let mut component = Vec::new();
        while let Some(id) = pending.pop_front() {
            if !remaining.remove(&id) {
                continue;
            }
            component.push(id);
            pending.extend(
                neighbors[&id]
                    .iter()
                    .copied()
                    .filter(|id| remaining.contains(id)),
            );
        }
        component.sort_unstable();
        components.push(component);
    }
    components.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a[0].cmp(&b[0])));

    let bounds = diagram
        .tables
        .iter()
        .filter(|table| included.contains(&table.id))
        .map(canvas::table_rect)
        .reduce(Rect::union)
        .unwrap();
    let origin = Pos2::new(
        if columnar {
            super::columnar::snap_x(bounds.left())
        } else {
            bounds.left().max(0.0)
        },
        bounds.top().max(0.0),
    );
    let gap = ROW_HEIGHT * 2.0;
    let mut component_layouts = Vec::new();
    for component in components {
        let mut remaining: std::collections::BTreeSet<_> = component.into_iter().collect();
        let mut groups = Vec::new();
        while let Some(&root) = remaining.iter().next() {
            let mut pending = std::collections::VecDeque::from([root]);
            let mut group = Vec::new();
            while let Some(id) = pending.pop_front() {
                if group.len() == max_group.max(1) {
                    break;
                }
                if !remaining.remove(&id) {
                    continue;
                }
                group.push(id);
                pending.extend(
                    neighbors[&id]
                        .iter()
                        .copied()
                        .filter(|id| remaining.contains(id)),
                );
            }
            groups.push(group);
        }
        let mut layouts = Vec::new();
        for group in groups {
            let group_ids: HashSet<_> = group.into_iter().collect();
            let mut local = Diagram::new();
            local.tables = diagram
                .tables
                .iter()
                .filter(|table| group_ids.contains(&table.id))
                .cloned()
                .collect();
            local.relationships = diagram
                .relationships
                .iter()
                .filter(|link| {
                    group_ids.contains(&link.from_table) && group_ids.contains(&link.to_table)
                })
                .cloned()
                .collect();
            if local.tables.len() > 1 {
                if columnar {
                    super::columnar::arrange(&mut local);
                } else {
                    arrange(&mut local, &HashSet::new());
                }
            }
            let group_bounds = local
                .tables
                .iter()
                .map(canvas::table_rect)
                .reduce(Rect::union)
                .unwrap();
            let positions = local
                .tables
                .iter()
                .map(|table| {
                    (
                        table.id,
                        Pos2::new(table.x - group_bounds.left(), table.y - group_bounds.top()),
                    )
                })
                .collect::<Vec<_>>();
            layouts.push((positions, group_bounds.size()));
        }
        component_layouts.push(pack_groups(layouts, arrangement, columnar));
    }
    let mut positions = HashMap::new();
    for (id, offset) in pack_groups(component_layouts, arrangement, columnar).0 {
        positions.insert(id, origin + offset.to_vec2());
    }

    let stationary: Vec<_> = diagram
        .tables
        .iter()
        .filter(|table| !included.contains(&table.id))
        .map(canvas::table_rect)
        .collect();
    loop {
        let mut shift = 0.0_f32;
        for table in diagram
            .tables
            .iter()
            .filter(|table| included.contains(&table.id))
        {
            let rect = Rect::from_min_size(positions[&table.id], canvas::table_rect(table).size());
            for obstacle in &stationary {
                if rect.expand(gap / 2.0).intersects(*obstacle) {
                    shift = shift.max(obstacle.right() + gap - rect.left());
                }
            }
        }
        if shift == 0.0 {
            break;
        }
        for position in positions.values_mut() {
            position.x += shift;
        }
    }
    for table in &mut diagram.tables {
        if let Some(position) = positions.get(&table.id) {
            table.x = position.x;
            table.y = position.y;
        }
    }
}
