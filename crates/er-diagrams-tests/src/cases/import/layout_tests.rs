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
                foreign_key_group: None,
            },
            InferredLink {
                parent: 0,
                child: 2,
                primary_key: 0,
                foreign_key: 0,
                foreign_key_group: None,
            },
            InferredLink {
                parent: 1,
                child: 3,
                primary_key: 0,
                foreign_key: 0,
                foreign_key_group: None,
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
