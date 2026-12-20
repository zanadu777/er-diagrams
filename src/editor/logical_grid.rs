use std::collections::{HashMap, HashSet};

use super::{Diagram, Editor, egui};
pub use ::logical_grid::LogicalGrid;
use ::logical_grid::Row;

pub fn rows(diagram: &Diagram) -> Vec<Row> {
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
                name: table.qualified_name(),
                foreign_keys_out: out,
                foreign_keys_in: incoming,
                columns: table.columns.len(),
                tables_in_key: key_tables.get(&table.id).map_or(0, HashSet::len),
                articulation_level: articulation[index],
            }
        })
        .collect()
}

pub fn articulation_levels(diagram: &Diagram) -> Vec<usize> {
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
    pub fn show_logical_grid(&mut self, root: &mut egui::Ui) {
        let graph = super::graph_cache::GraphCache::get(root.ctx(), root.scope_id().with("grid_graph"),
            &self.diagram.tables, &self.diagram.relationships);
        let rows = &graph.rows;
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
