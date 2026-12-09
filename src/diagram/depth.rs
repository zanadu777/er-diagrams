use super::Diagram;
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DependencyDepth {
    Level(usize),
    Cyclic,
}

impl Diagram {
    pub fn dependency_depths(&self) -> HashMap<u64, DependencyDepth> {
        let indices: HashMap<_, _> = self
            .tables
            .iter()
            .enumerate()
            .map(|(index, table)| (table.id, index))
            .collect();
        let mut children = vec![Vec::new(); self.tables.len()];
        let mut remaining = vec![0; self.tables.len()];
        let mut levels = vec![0; self.tables.len()];
        let mut edges = HashSet::new();
        for link in &self.relationships {
            if link.from_table == link.to_table {
                continue;
            }
            if let (Some(&child), Some(&parent)) =
                (indices.get(&link.from_table), indices.get(&link.to_table))
            {
                if edges.insert((parent, child)) {
                    children[parent].push(child);
                    remaining[child] += 1;
                    levels[parent] = 1;
                    levels[child] = 1;
                }
            }
        }
        let mut pending: VecDeque<_> = (0..self.tables.len())
            .filter(|&index| remaining[index] == 0)
            .collect();
        while let Some(parent) = pending.pop_front() {
            for &child in &children[parent] {
                levels[child] = levels[child].max(levels[parent] + 1);
                remaining[child] -= 1;
                if remaining[child] == 0 {
                    pending.push_back(child);
                }
            }
        }
        self.tables
            .iter()
            .enumerate()
            .map(|(index, table)| {
                (
                    table.id,
                    if remaining[index] == 0 {
                        DependencyDepth::Level(levels[index])
                    } else {
                        DependencyDepth::Cyclic
                    },
                )
            })
            .collect()
    }
}
