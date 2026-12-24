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
fn link_rejects_missing_primary_key_without_modification() {
    let mut diagram = Diagram::new();
    let source = diagram.add_table();
    let target = diagram.add_table();
    diagram.tables[1].columns[0].primary_key = false;
    let before = serde_json::to_string(&diagram).unwrap();
    let error = diagram.link_tables(source, target).unwrap_err();
    assert!(error.contains("no primary key"));
    assert!(error.contains("referenced table 'table_2'"));
    assert_eq!(serde_json::to_string(&diagram).unwrap(), before);
}

#[test]
fn links_composite_primary_key_as_one_foreign_key() {
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    diagram.tables[0].name = "Model".into();
    diagram.tables[1].name = "ModelTable".into();
    diagram.tables[0].columns[0].name = "ModelId".into();
    for name in ["DiagramId", "DbmsId", "ModelType_Id"] {
        let id = diagram.id();
        let mut column = diagram.tables[0].columns[0].clone();
        column.id = id;
        column.name = name.into();
        diagram.tables[0].columns.push(column);
    }
    let existing = diagram.id();
    let mut reused = diagram.tables[0].columns[1].clone();
    reused.id = existing;
    reused.primary_key = false;
    diagram.tables[1].columns.push(reused);
    diagram.link_tables(child, parent).unwrap();
    assert_eq!(diagram.relationships.len(), 4);
    assert_eq!(diagram.tables[1].columns.len(), 5);
    assert_eq!(diagram.relationships[1].from_column, existing);
    let group = &diagram.relationships[0].foreign_key.as_ref().unwrap().group;
    for (ordinal, link) in diagram.relationships.iter().enumerate() {
        let part = link.foreign_key.as_ref().unwrap();
        assert_eq!((&part.group, part.ordinal, part.count), (group, ordinal, 4));
        assert_eq!(link.to_column, diagram.tables[0].columns[ordinal].id);
    }
    let restored: Diagram = serde_json::from_str(&serde_json::to_string(&diagram).unwrap()).unwrap();
    restored.validate().unwrap();
    let mut schema: crate::diagram::models::Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.tables = restored.tables;
    schema.relationships = restored.relationships;
    let script = crate::ddl::script_tables(&schema, crate::system(crate::diagram::models::Dbms::Sqlite), Default::default()).unwrap();
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    connection.execute_batch(&script).unwrap();
    let mut statement = connection.prepare("PRAGMA foreign_key_list('ModelTable')").unwrap();
    let rows = statement.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(3)?, row.get::<_, String>(4)?)))
        .unwrap().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|row| row.0 == rows[0].0));
    for (row, name) in rows.iter().zip(["ModelId", "DiagramId", "DbmsId", "ModelType_Id"]) {
        assert_eq!((row.1.as_str(), row.2.as_str()), (name, name));
    }
}

#[test]
fn composite_link_failure_is_atomic_and_self_references_work() {
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    diagram.tables[0].columns[0].name = "first".into();
    let id = diagram.id();
    let mut key = diagram.tables[0].columns[0].clone();
    key.id = id;
    key.name = "second".into();
    diagram.tables[0].columns.push(key);
    let id = diagram.id();
    let mut mismatch = diagram.tables[0].columns[1].clone();
    mismatch.id = id;
    mismatch.primary_key = false;
    mismatch.data_type = "TEXT".into();
    diagram.tables[1].columns.push(mismatch);
    let before = serde_json::to_string(&diagram).unwrap();
    assert!(diagram.link_tables(child, parent).unwrap_err().contains("has type"));
    assert_eq!(serde_json::to_string(&diagram).unwrap(), before);
    diagram.link_tables(parent, parent).unwrap();
    assert_eq!(diagram.relationships.len(), 2);
    assert!(diagram.relationships.iter().all(|link| link.from_column != link.to_column));
    diagram.validate().unwrap();
}

#[test]
fn removing_composite_key_part_removes_the_entire_relationship() {
    use er_diagrams::test_support::editor::table_details::TableEdit;
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    let id = diagram.id();
    let mut key = diagram.tables[0].columns[0].clone();
    key.id = id;
    key.name = "other".into();
    diagram.tables[0].columns.push(key);
    diagram.link_tables(child, parent).unwrap();
    let link = diagram.relationships[0].id;
    TableEdit::RemoveRelationship(link).apply(&mut diagram, child, "TEXT").unwrap();
    assert!(diagram.relationships.is_empty());
    diagram.link_tables(child, parent).unwrap();
    let column = diagram.relationships[0].from_column;
    TableEdit::RemoveColumn(column).apply(&mut diagram, child, "TEXT").unwrap();
    assert!(diagram.relationships.is_empty());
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
