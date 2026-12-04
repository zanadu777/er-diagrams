use std::collections::{HashMap, HashSet};

use super::{Diagram, Editor, egui};
pub(super) use ::logical_grid::LogicalGrid;
use ::logical_grid::Row;

fn rows(diagram: &Diagram) -> Vec<Row> {
    let mut counts = HashMap::<u64, (usize, usize)>::new();
    let key_columns: HashSet<_> = diagram
        .tables
        .iter()
        .flat_map(|table| {
            table
                .columns
                .iter()
                .filter(|column| column.primary_key)
                .map(move |column| (table.id, column.id))
        })
        .collect();
    let mut key_tables = HashMap::<u64, HashSet<u64>>::new();
    for relationship in &diagram.relationships {
        counts.entry(relationship.from_table).or_default().0 += 1;
        counts.entry(relationship.to_table).or_default().1 += 1;
        if relationship.from_table != relationship.to_table
            && key_columns.contains(&(relationship.from_table, relationship.from_column))
        {
            key_tables
                .entry(relationship.from_table)
                .or_default()
                .insert(relationship.to_table);
        }
    }
    let articulation = articulation_levels(diagram);
    diagram
        .tables
        .iter()
        .enumerate()
        .map(|(index, table)| {
            let (out, incoming) = counts.get(&table.id).copied().unwrap_or_default();
            Row {
                id: table.id,
                name: table.name.clone(),
                foreign_keys_out: out,
                foreign_keys_in: incoming,
                columns: table.columns.len(),
                tables_in_key: key_tables.get(&table.id).map_or(0, HashSet::len),
                articulation_level: articulation[index],
            }
        })
        .collect()
}

fn articulation_levels(diagram: &Diagram) -> Vec<usize> {
    let indices: HashMap<_, _> = diagram
        .tables
        .iter()
        .enumerate()
        .map(|(index, table)| (table.id, index))
        .collect();
    let mut adjacency = vec![Vec::new(); diagram.tables.len()];
    for link in &diagram.relationships {
        if let (Some(&a), Some(&b)) = (indices.get(&link.from_table), indices.get(&link.to_table)) {
            if a != b {
                adjacency[a].push(b);
                adjacency[b].push(a);
            }
        }
    }
    for neighbors in &mut adjacency {
        neighbors.sort_unstable();
        neighbors.dedup();
    }
    let n = adjacency.len();
    let mut discovered = vec![usize::MAX; n];
    let mut low = vec![0; n];
    let mut parent = vec![None; n];
    let mut children = vec![0_usize; n];
    let mut separated = vec![0; n];
    let mut clock = 0;
    for root in 0..n {
        if discovered[root] != usize::MAX {
            continue;
        }
        discovered[root] = clock;
        low[root] = clock;
        clock += 1;
        let mut stack = vec![(root, 0)];
        while let Some((node, next)) = stack.last_mut() {
            let node = *node;
            if *next < adjacency[node].len() {
                let neighbor = adjacency[node][*next];
                *next += 1;
                if discovered[neighbor] == usize::MAX {
                    parent[neighbor] = Some(node);
                    children[node] += 1;
                    discovered[neighbor] = clock;
                    low[neighbor] = clock;
                    clock += 1;
                    stack.push((neighbor, 0));
                } else if parent[node] != Some(neighbor) {
                    low[node] = low[node].min(discovered[neighbor]);
                }
            } else {
                stack.pop();
                if let Some(p) = parent[node] {
                    low[p] = low[p].min(low[node]);
                    if low[node] >= discovered[p] {
                        separated[p] += 1;
                    }
                }
            }
        }
    }
    (0..n)
        .map(|node| {
            if parent[node].is_none() {
                children[node].saturating_sub(1)
            } else {
                separated[node]
            }
        })
        .collect()
}

impl Editor {
    pub(super) fn show_logical_grid(&mut self, root: &mut egui::Ui) {
        let rows = rows(&self.diagram);
        egui::CentralPanel::default().show(root, |ui| {
            let grid = self.logical_grid.get_or_insert_with(LogicalGrid::default);
            ui.horizontal(|ui| {
                grid.column_controls(ui);
                if ui
                    .button("Export to Excel...")
                    .on_hover_text(
                        "Export the current filtered and sorted view to an Excel workbook.",
                    )
                    .clicked()
                {
                    if let Some(mut path) = rfd::FileDialog::new()
                        .add_filter("Excel workbook", &["xlsx"])
                        .set_file_name("logical-grid.xlsx")
                        .save_file()
                    {
                        if path.extension().is_none() {
                            path.set_extension("xlsx");
                        }
                        let result = if path
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("xlsx"))
                        {
                            grid.export_xlsx(&rows).and_then(|bytes| {
                                std::fs::write(&path, bytes).map_err(|error| {
                                    format!("Could not write {}: {error}", path.display())
                                })
                            })
                        } else {
                            Err("Choose a filename with the .xlsx extension.".into())
                        };
                        if let Err(error) = result {
                            self.error = Some(format!("Could not export logical grid: {error}"));
                        }
                    }
                }
            });
            if let Err(error) = grid.show(ui, &rows) {
                ui.colored_label(egui::Color32::RED, error);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagram::Relationship;

    #[test]
    fn counts_relationships_including_duplicates_and_self_links() {
        let mut diagram = Diagram::new();
        let a = diagram.add_table();
        let b = diagram.add_table();
        let a_col = diagram.tables[0].columns[0].id;
        let b_col = diagram.tables[1].columns[0].id;
        for (from, from_col, to, to_col) in [
            (a, a_col, b, b_col),
            (a, a_col, b, b_col),
            (a, a_col, a, a_col),
        ] {
            let id = diagram.id();
            diagram.relationships.push(Relationship {
                id,
                from_table: from,
                from_column: from_col,
                to_table: to,
                to_column: to_col,
            });
        }
        let rows = rows(&diagram);
        assert_eq!((rows[0].foreign_keys_out, rows[0].foreign_keys_in), (3, 1));
        assert_eq!((rows[1].foreign_keys_out, rows[1].foreign_keys_in), (0, 2));
        assert_eq!(rows[0].columns, 1);
        assert_eq!(rows[0].id, a);
        assert_eq!(rows[0].tables_in_key, 1);
        assert_eq!(rows[1].tables_in_key, 0);
    }

    #[test]
    fn key_counts_distinct_referenced_tables_only_for_primary_key_columns() {
        let mut diagram = Diagram::new();
        let ids: Vec<_> = (0..4).map(|_| diagram.add_table()).collect();
        let first = diagram.tables[0].columns[0].id;
        let mut extra_key = diagram.tables[0].columns[0].clone();
        extra_key.id = diagram.id();
        let second = extra_key.id;
        diagram.tables[0].columns.push(extra_key);
        let mut non_key = diagram.tables[0].columns[0].clone();
        non_key.id = diagram.id();
        non_key.primary_key = false;
        let non_key_id = non_key.id;
        diagram.tables[0].columns.push(non_key);
        for (from_column, target) in [(first, 1), (first, 1), (second, 2), (non_key_id, 3)] {
            let id = diagram.id();
            diagram.relationships.push(Relationship {
                id,
                from_table: ids[0],
                from_column,
                to_table: ids[target],
                to_column: diagram.tables[target].columns[0].id,
            });
        }
        assert_eq!(rows(&diagram)[0].tables_in_key, 2);
        diagram.tables[0].columns[0].primary_key = false;
        assert_eq!(rows(&diagram)[0].tables_in_key, 1);
    }

    #[test]
    fn articulation_matches_component_increase_for_all_five_node_graphs() {
        let mut diagram = Diagram::new();
        let ids: Vec<_> = (0..5).map(|_| diagram.add_table()).collect();
        let pairs: Vec<_> = (0..5)
            .flat_map(|a| (a + 1..5).map(move |b| (a, b)))
            .collect();
        let components = |edges: &[(usize, usize)], removed: Option<usize>| -> usize {
            let mut seen = [false; 5];
            if let Some(node) = removed {
                seen[node] = true;
            }
            let mut count = 0;
            for start in 0..5 {
                if seen[start] {
                    continue;
                }
                count += 1;
                seen[start] = true;
                let mut stack = vec![start];
                while let Some(node) = stack.pop() {
                    for &(a, b) in edges {
                        let neighbor = if a == node {
                            b
                        } else if b == node {
                            a
                        } else {
                            continue;
                        };
                        if !seen[neighbor] {
                            seen[neighbor] = true;
                            stack.push(neighbor);
                        }
                    }
                }
            }
            count
        };
        for mask in 0..(1 << pairs.len()) {
            let edges: Vec<_> = pairs
                .iter()
                .enumerate()
                .filter_map(|(i, &edge)| ((mask & (1 << i)) != 0).then_some(edge))
                .collect();
            diagram.relationships.clear();
            for &(a, b) in edges.iter().chain(edges.iter().take(1)) {
                diagram.relationships.push(Relationship {
                    id: 0,
                    from_table: ids[a],
                    from_column: diagram.tables[a].columns[0].id,
                    to_table: ids[b],
                    to_column: diagram.tables[b].columns[0].id,
                });
            }
            diagram.relationships.push(Relationship {
                id: 0,
                from_table: ids[0],
                from_column: diagram.tables[0].columns[0].id,
                to_table: ids[0],
                to_column: diagram.tables[0].columns[0].id,
            });
            let expected: Vec<_> = (0..5)
                .map(|node| components(&edges, Some(node)).saturating_sub(components(&edges, None)))
                .collect();
            assert_eq!(articulation_levels(&diagram), expected, "graph mask {mask}");
        }
    }

    #[test]
    fn grid_draws_current_design_and_refreshes_after_rename() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.diagram.add_table();
        editor.diagram.tables[0].name = "Customers".into();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor| {
            crate::editor::test_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1000.0, 700.0),
                    )),
                    ..Default::default()
                },
                |ui| editor.show_logical_grid(ui),
            )
        };
        fn contains(shape: &egui::Shape, value: &str) -> bool {
            match shape {
                egui::Shape::Text(text) => text.galley.text() == value,
                egui::Shape::Vec(shapes) => shapes.iter().any(|shape| contains(shape, value)),
                _ => false,
            }
        }
        let _ = frame(&mut editor);
        let output = frame(&mut editor);
        assert!(
            output
                .shapes
                .iter()
                .any(|shape| contains(&shape.shape, "Customers"))
        );
        editor.diagram.tables[0].name = "Orders".into();
        let output = frame(&mut editor);
        assert!(
            output
                .shapes
                .iter()
                .any(|shape| contains(&shape.shape, "Orders"))
        );
        assert!(
            !output
                .shapes
                .iter()
                .any(|shape| contains(&shape.shape, "Customers"))
        );
    }
}
