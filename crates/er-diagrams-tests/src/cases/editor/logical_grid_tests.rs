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
            foreign_key: None,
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
            foreign_key: None,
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
                foreign_key: None,
            });
        }
        diagram.relationships.push(Relationship {
            id: 0,
            from_table: ids[0],
            from_column: diagram.tables[0].columns[0].id,
            to_table: ids[0],
            to_column: diagram.tables[0].columns[0].id,
            foreign_key: None,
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
