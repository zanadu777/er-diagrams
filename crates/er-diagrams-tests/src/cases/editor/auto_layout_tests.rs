use super::*;

#[test]
fn disconnected_components_are_not_interleaved_with_split_groups() {
    for columnar in [false, true] {
        for mode in [
            GroupArrangement::Grid,
            GroupArrangement::Row,
            GroupArrangement::Column,
        ] {
            let mut diagram = Diagram::new();
            let ids: Vec<_> = (0..12).map(|_| diagram.add_table()).collect();
            // IDs of isolated tables and the smaller component are interspersed
            // with IDs in the large component, which is split into several groups.
            for (child, parent) in [(3, 0), (5, 3), (7, 5), (9, 7), (11, 9), (4, 1), (6, 4)] {
                diagram.link_tables(ids[child], ids[parent]).unwrap();
            }
            let main = [0, 3, 5, 7, 9, 11];
            let secondary = [1, 4, 6];
            let detached = [2, 8, 10];
            arrange_groups(&mut diagram, &HashSet::new(), columnar, 2, mode);
            let bounds = |indices: &[usize]| {
                indices
                    .iter()
                    .map(|&i| canvas::table_rect(&diagram.tables[i]))
                    .reduce(Rect::union)
                    .unwrap()
            };
            let main_bounds = bounds(&main);
            let secondary_bounds = bounds(&secondary);
            assert!(!main_bounds.intersects(secondary_bounds));
            for &i in &detached {
                let rect = canvas::table_rect(&diagram.tables[i]);
                assert!(!main_bounds.intersects(rect));
                assert!(!secondary_bounds.intersects(rect));
            }
            for (i, table) in diagram.tables.iter().enumerate() {
                if columnar {
                    assert_eq!(table.x, super::super::columnar::snap_x(table.x));
                }
                for other in &diagram.tables[i + 1..] {
                    assert!(!canvas::table_rect(table).intersects(canvas::table_rect(other)));
                }
            }
            let first = serde_json::to_string(&diagram.tables).unwrap();
            arrange_groups(&mut diagram, &HashSet::new(), columnar, 2, mode);
            assert_eq!(serde_json::to_string(&diagram.tables).unwrap(), first);
        }
    }
}

#[test]
fn grouped_layouts_preserve_links_columns_and_stationary_tables() {
    for mode in [
        GroupArrangement::Grid,
        GroupArrangement::Row,
        GroupArrangement::Column,
    ] {
        let mut diagram = Diagram::new();
        let ids: Vec<_> = (0..8).map(|_| diagram.add_table()).collect();
        for child in 1..7 {
            diagram.link_tables(ids[child], ids[child - 1]).unwrap();
        }
        let selected: HashSet<_> = ids[..7].iter().copied().collect();
        let stationary = diagram.tables[7].clone();
        let links = diagram.relationships.clone();
        let columns: Vec<_> = diagram.tables.iter().map(|t| t.columns.clone()).collect();
        arrange_groups(&mut diagram, &selected, false, 3, mode);
        assert!(diagram.relationships == links);
        assert!(diagram.tables.iter().map(|t| &t.columns).eq(columns.iter()));
        assert_eq!(
            (diagram.tables[7].x, diagram.tables[7].y),
            (stationary.x, stationary.y)
        );
        for (i, table) in diagram.tables.iter().enumerate() {
            for other in &diagram.tables[i + 1..] {
                assert!(!canvas::table_rect(table).intersects(canvas::table_rect(other)));
            }
        }
        diagram.validate().unwrap();
    }
}

#[test]
fn grouped_columnar_layout_is_lane_aligned_and_arranges_every_table() {
    let mut diagram = Diagram::new();
    let ids: Vec<_> = (0..7).map(|_| diagram.add_table()).collect();
    for child in 1..7 {
        diagram.link_tables(ids[child], ids[child - 1]).unwrap();
    }
    arrange_groups(
        &mut diagram,
        &HashSet::from([ids[0]]),
        true,
        2,
        GroupArrangement::Grid,
    );
    for (i, table) in diagram.tables.iter().enumerate() {
        assert_eq!(table.x, super::super::columnar::snap_x(table.x));
        for other in &diagram.tables[i + 1..] {
            assert!(!canvas::table_rect(table).intersects(canvas::table_rect(other)));
        }
    }
}

#[test]
fn grouped_arrangements_respect_group_limit_and_grid_shape() {
    for (mode, expected) in [
        (GroupArrangement::Row, (3, 1)),
        (GroupArrangement::Column, (1, 3)),
        (GroupArrangement::Grid, (2, 2)),
    ] {
        let mut diagram = Diagram::new();
        for _ in 0..3 {
            diagram.add_table();
        }
        arrange_groups(&mut diagram, &HashSet::new(), false, 1, mode);
        let unique_x: HashSet<_> = diagram.tables.iter().map(|t| t.x as u32).collect();
        let unique_y: HashSet<_> = diagram.tables.iter().map(|t| t.y as u32).collect();
        assert_eq!((unique_x.len(), unique_y.len()), expected);
    }
}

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
