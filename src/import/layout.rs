use super::plan::ImportPlan;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Layout {
    #[default]
    Vertical,
    Horizontal,
}

pub(crate) fn positions(plan: &ImportPlan, sizes: &[[f32; 2]], layout: Layout) -> Vec<[f32; 2]> {
    const GAP: f32 = 60.0;
    let mut depths = vec![0; sizes.len()];
    for link in &plan.links {
        depths[link.child] = depths[link.child].max(depths[link.parent] + 1);
    }
    let mut result = vec![[0.0; 2]; sizes.len()];
    let mut x = 0.0;
    for depth in 0..=depths.iter().copied().max().unwrap_or(0) {
        let mut y = 0.0;
        let mut width = 0.0_f32;
        for (index, size) in sizes.iter().enumerate() {
            if depths[index] != depth {
                continue;
            }
            result[index] = [x, y];
            width = width.max(size[0]);
            match layout {
                Layout::Vertical => y += size[1] + GAP,
                Layout::Horizontal => x += size[0] + GAP,
            }
        }
        if layout == Layout::Vertical {
            x += width + GAP;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::super::{csv::infer_file, plan::InferredLink};
    use super::*;

    #[test]
    fn vertical_stacks_siblings_and_places_nested_children_in_next_column() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("table.csv");
        std::fs::write(&path, "id\n1\n").unwrap();
        let root = infer_file(&path).unwrap();
        assert_eq!(root.layout, Layout::Vertical);
        let plan = ImportPlan {
            tables: vec![root.clone(); 4],
            links: vec![
                InferredLink {
                    parent: 0,
                    child: 1,
                    primary_key: 0,
                    foreign_key: 0,
                },
                InferredLink {
                    parent: 0,
                    child: 2,
                    primary_key: 0,
                    foreign_key: 0,
                },
                InferredLink {
                    parent: 1,
                    child: 3,
                    primary_key: 0,
                    foreign_key: 0,
                },
            ],
        };
        let sizes = [
            [220.0, 500.0],
            [220.0, 150.0],
            [220.0, 200.0],
            [220.0, 100.0],
        ];
        let vertical = positions(&plan, &sizes, Layout::Vertical);
        assert_eq!(
            vertical,
            vec![[0.0, 0.0], [280.0, 0.0], [280.0, 210.0], [560.0, 0.0]]
        );
        let horizontal = positions(&plan, &sizes, Layout::Horizontal);
        assert_eq!(
            horizontal,
            vec![[0.0, 0.0], [280.0, 0.0], [560.0, 0.0], [840.0, 0.0]]
        );
    }
}
