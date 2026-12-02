use super::*;
use std::fs;

#[test]
fn reopens_the_most_recently_saved_or_opened_diagram() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("config").join("settings.json");
    let first = dir.path().join("first.json");
    let second = dir.path().join("second.json");
    let mut editor = Editor::new(Ok(settings.clone()));
    assert!(editor.error.is_none());
    assert!(editor.diagram.tables.is_empty());

    editor.diagram.add_table();
    editor.save_diagram(&first).unwrap();
    editor.diagram.add_table();
    editor.save_diagram(&second).unwrap();
    let mut reopened = Editor::new(Ok(settings.clone()));
    assert_eq!(reopened.diagram.tables.len(), 2);
    assert_eq!(reopened.path, Some(fs::canonicalize(&second).unwrap()));

    reopened.open_diagram(&first).unwrap();
    let reopened_again = Editor::new(Ok(settings));
    assert_eq!(reopened_again.diagram.tables.len(), 1);
    assert_eq!(reopened_again.path, Some(fs::canonicalize(&first).unwrap()));
    assert!(reopened_again.error.is_none());
}

#[test]
fn failed_open_does_not_replace_last_diagram() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let first = dir.path().join("first.json");
    let invalid = dir.path().join("invalid.json");
    let mut editor = Editor::new(Ok(settings.clone()));
    editor.diagram.add_table();
    editor.save_diagram(&first).unwrap();
    fs::write(&invalid, "invalid json").unwrap();
    assert!(editor.open_diagram(&invalid).is_err());
    assert_eq!(editor.path.as_deref(), Some(first.as_path()));
    let reopened = Editor::new(Ok(settings));
    assert_eq!(reopened.diagram.tables.len(), 1);
    assert!(reopened.error.is_none());
}

#[test]
fn reports_missing_last_diagram_and_corrupt_settings() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let first = dir.path().join("first.json");
    let mut editor = Editor::new(Ok(settings.clone()));
    editor.save_diagram(&first).unwrap();
    fs::remove_file(first).unwrap();
    let reopened = Editor::new(Ok(settings.clone()));
    assert!(reopened.error.as_deref().unwrap().contains("first.json"));
    assert!(reopened.diagram.tables.is_empty());
    fs::write(&settings, "invalid json").unwrap();
    let reopened = Editor::new(Ok(settings));
    assert!(reopened.error.as_deref().unwrap().contains("settings.json"));
}
