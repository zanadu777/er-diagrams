use super::*;

#[test]
fn link_tool_creates_foreign_key_and_relationship() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let source = editor.diagram.add_table();
    let target = editor.diagram.add_table();
    editor.diagram.tables[1].name = "users".into();
    editor.diagram.tables[1].columns[0].data_type = "UUID".into();
    let target_column = editor.diagram.tables[1].columns[0].id;
    editor.set_tool(Tool::Link);
    editor.click_table(target);
    assert_eq!(editor.link_source, Some(target));
    assert!(editor.diagram.relationships.is_empty());
    editor.click_table(source);
    assert_eq!(editor.link_source, None);
    let foreign_key = &editor.diagram.tables[0].columns[1];
    assert_eq!(foreign_key.name, "users_id");
    assert_eq!(foreign_key.data_type, "UUID");
    assert!(!foreign_key.primary_key);
    assert!(!foreign_key.nullable);
    let relationship = &editor.diagram.relationships[0];
    assert_eq!(
        (relationship.from_table, relationship.from_column),
        (source, foreign_key.id)
    );
    assert_eq!(
        (relationship.to_table, relationship.to_column),
        (target, target_column)
    );
    assert!(editor.diagram.validate().is_ok());
    let json = serde_json::to_string(&editor.diagram).unwrap();
    let restored: Diagram = serde_json::from_str(&json).unwrap();
    assert!(restored.validate().is_ok());
    assert_eq!(restored.relationships.len(), 1);
}

#[test]
fn switching_tools_cancels_pending_link() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let table = editor.diagram.add_table();
    editor.set_tool(Tool::Link);
    editor.click_table(table);
    editor.set_tool(Tool::Select);
    editor.set_tool(Tool::Link);
    assert_eq!(editor.link_source, None);
    editor.click_table(table);
    assert!(editor.diagram.relationships.is_empty());
}
