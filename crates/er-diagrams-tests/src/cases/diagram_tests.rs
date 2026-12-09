use super::*;

#[test]
fn optional_lengths_round_trip_validate_and_copy_to_foreign_keys() {
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    diagram.tables[0].columns[0].data_type = "TEXT".into();
    diagram.tables[0].columns[0].length = Some(80);
    diagram.link_tables(child, parent).unwrap();
    assert_eq!(diagram.tables[1].columns[1].length, Some(80));
    let json = serde_json::to_string(&diagram).unwrap();
    let restored: Diagram = serde_json::from_str(&json).unwrap();
    assert_eq!(restored.tables[0].columns[0].length, Some(80));
    restored.validate().unwrap();
    diagram.tables[0].columns[0].length = Some(0);
    assert!(diagram.validate().is_err());
    diagram.tables[0].columns[0].length = Some(80);
    diagram.tables[0].columns[0].data_type = "INTEGER".into();
    assert!(diagram.validate().is_err());
    diagram.tables[0].columns[0].data_type = "BINARY".into();
    diagram.validate().unwrap();
}

#[test]
fn logical_and_legacy_type_strings_survive_round_trip() {
    let mut diagram = Diagram::new();
    diagram.add_table();
    for data_type in ["TEXT", "DECIMAL", "nvarchar(200)", "custom_identifier"] {
        diagram.tables[0].columns[0].data_type = data_type.to_owned();
        let json = serde_json::to_string(&diagram).unwrap();
        let restored: Diagram = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.tables[0].columns[0].data_type, data_type);
        assert!(restored.validate().is_ok());
    }
}

#[test]
fn header_color_applies_only_to_selected_tables_and_round_trips() {
    let mut diagram = Diagram::new();
    let first = diagram.add_table();
    let second = diagram.add_table();
    diagram.add_table();
    let color = [250, 243, 177];
    diagram.set_header_color(&HashSet::from([first, second]), color);
    assert_eq!(diagram.tables[0].header_color, color);
    assert_eq!(diagram.tables[1].header_color, color);
    assert_eq!(diagram.tables[2].header_color, DEFAULT_HEADER_COLOR);
    let restored: Diagram =
        serde_json::from_str(&serde_json::to_string(&diagram).unwrap()).unwrap();
    assert!(restored.validate().is_ok());
    assert_eq!(restored.tables[0].header_color, color);
    assert_eq!(restored.tables[1].header_color, color);
    assert_eq!(restored.tables[2].header_color, DEFAULT_HEADER_COLOR);
    diagram.set_header_color(&HashSet::new(), [207, 240, 198]);
    assert_eq!(diagram.tables[0].header_color, color);
}

#[test]
fn older_diagrams_default_to_original_header_color() {
    let mut diagram = Diagram::new();
    diagram.add_table();
    let mut json = serde_json::to_value(diagram).unwrap();
    json["tables"][0]
        .as_object_mut()
        .unwrap()
        .remove("header_color");
    let restored: Diagram = serde_json::from_value(json).unwrap();
    assert_eq!(restored.tables[0].header_color, DEFAULT_HEADER_COLOR);
    assert!(restored.validate().is_ok());
}

#[test]
fn links_can_be_repeated_and_self_referential() {
    let mut diagram = Diagram::new();
    let table = diagram.add_table();
    diagram.link_tables(table, table).unwrap();
    diagram.link_tables(table, table).unwrap();
    assert_eq!(diagram.tables[0].columns[1].name, "table_1_id");
    assert_eq!(diagram.tables[0].columns[2].name, "table_1_id_2");
    assert_eq!(diagram.relationships.len(), 2);
    assert!(diagram.validate().is_ok());
}

#[test]
fn link_reuses_existing_matching_non_primary_column() {
    let mut diagram = Diagram::new();
    let source = diagram.add_table();
    let target = diagram.add_table();
    diagram.tables[1].columns[0].name = "user_id".into();
    let target_column = diagram.tables[1].columns[0].id;
    let id = diagram.id();
    diagram.tables[0].columns.push(Column {
        id,
        name: "USER_ID".into(),
        data_type: "integer".into(),
        length: None,
        primary_key: false,
        nullable: true,
    });
    diagram.link_tables(source, target).unwrap();
    assert_eq!(diagram.tables[0].columns.len(), 2);
    assert!(diagram.tables[0].columns[1].nullable);
    assert_eq!(diagram.relationships[0].from_column, id);
    assert_eq!(diagram.relationships[0].to_column, target_column);
    let before = serde_json::to_string(&diagram).unwrap();
    assert!(
        diagram
            .link_tables(source, target)
            .unwrap_err()
            .contains("already linked")
    );
    assert_eq!(serde_json::to_string(&diagram).unwrap(), before);
}

#[test]
fn link_creates_key_named_column_when_absent() {
    let mut diagram = Diagram::new();
    let source = diagram.add_table();
    let target = diagram.add_table();
    diagram.tables[1].columns[0].name = "customer_number".into();
    diagram.tables[1].columns[0].data_type = "BIGINT".into();
    diagram.link_tables(source, target).unwrap();
    assert_eq!(diagram.tables[0].columns[1].name, "customer_number");
    assert_eq!(diagram.tables[0].columns[1].data_type, "BIGINT");
}

#[test]
fn link_rejects_mismatched_existing_column_type_without_changes() {
    let mut diagram = Diagram::new();
    let source = diagram.add_table();
    let target = diagram.add_table();
    diagram.tables[0].columns[0].primary_key = false;
    diagram.tables[0].columns[0].data_type = "TEXT".into();
    let before = serde_json::to_string(&diagram).unwrap();
    assert!(
        diagram
            .link_tables(source, target)
            .unwrap_err()
            .contains("has type")
    );
    assert_eq!(serde_json::to_string(&diagram).unwrap(), before);
}

#[test]
fn link_rejects_missing_or_composite_primary_key_without_modification() {
    let mut diagram = Diagram::new();
    let source = diagram.add_table();
    let target = diagram.add_table();
    diagram.tables[1].columns[0].primary_key = false;
    let before = serde_json::to_string(&diagram).unwrap();
    assert!(
        diagram
            .link_tables(source, target)
            .unwrap_err()
            .contains("no primary key")
    );
    assert_eq!(serde_json::to_string(&diagram).unwrap(), before);
    diagram.tables[1].columns[0].primary_key = true;
    let id = diagram.id();
    let mut second_key = diagram.tables[1].columns[0].clone();
    second_key.id = id;
    diagram.tables[1].columns.push(second_key);
    let before = serde_json::to_string(&diagram).unwrap();
    assert!(
        diagram
            .link_tables(source, target)
            .unwrap_err()
            .contains("multiple primary-key")
    );
    assert_eq!(serde_json::to_string(&diagram).unwrap(), before);
}

#[test]
fn rejects_dangling_relationships_and_duplicate_ids() {
    let mut diagram = Diagram::new();
    let table = diagram.add_table();
    let column = diagram.tables[0].columns[0].id;
    let id = diagram.id();
    diagram.relationships.push(Relationship {
        id,
        from_table: table,
        from_column: column,
        to_table: table,
        to_column: 999,
        foreign_key: None,
    });
    assert!(diagram.validate().is_err());
    diagram.relationships.clear();
    diagram.tables[0].columns[0].id = table;
    assert!(diagram.validate().is_err());
}
