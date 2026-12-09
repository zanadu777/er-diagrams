use super::*;

#[test]
fn depths_follow_deepest_referenced_table_and_ignore_self_links() {
    let mut diagram = Diagram::new();
    let ids: Vec<_> = (0..7).map(|_| diagram.add_table()).collect();
    for (child, parent) in [(1, 0), (2, 1), (3, 0), (3, 2), (4, 4), (0, 0), (2, 2)] {
        diagram.link_tables(ids[child], ids[parent]).unwrap();
    }
    let mut duplicate = diagram.relationships[0].clone();
    duplicate.id = diagram.id();
    diagram.relationships.push(duplicate);
    let depths = diagram.dependency_depths();
    for (id, expected) in ids.iter().zip([1, 2, 3, 4, 0, 0, 0]) {
        assert_eq!(depths[id], DependencyDepth::Level(expected));
    }
}

#[test]
fn cycles_and_their_dependents_are_cyclic_but_ancestors_are_not() {
    let mut diagram = Diagram::new();
    let ids: Vec<_> = (0..6).map(|_| diagram.add_table()).collect();
    for (child, parent) in [(1, 0), (2, 1), (1, 2), (3, 2), (3, 4)] {
        diagram.link_tables(ids[child], ids[parent]).unwrap();
    }
    let depths = diagram.dependency_depths();
    for id in &ids[1..4] {
        assert_eq!(depths[id], DependencyDepth::Cyclic);
    }
    assert_eq!(depths[&ids[0]], DependencyDepth::Level(1));
    assert_eq!(depths[&ids[4]], DependencyDepth::Level(1));
    assert_eq!(depths[&ids[5]], DependencyDepth::Level(0));
    diagram
        .relationships
        .retain(|link| !(link.from_table == ids[1] && link.to_table == ids[2]));
    assert_eq!(
        diagram.dependency_depths()[&ids[3]],
        DependencyDepth::Level(4)
    );
    assert!(Diagram::new().dependency_depths().is_empty());
}
