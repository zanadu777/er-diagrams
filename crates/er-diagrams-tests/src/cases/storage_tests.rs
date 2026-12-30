use super::*;

#[test]
fn dbms_type_mappings_round_trip_and_keep_other_settings() {
    use crate::diagram::models::Dbms;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    assert!(read_settings(&path).unwrap().dbms_type_mappings.is_empty());
    remember_key_style(&path, KeyStyle::Icon).unwrap();
    let mappings = [(Dbms::PostgreSql, [("TEXT".into(), "varchar".into())].into_iter().collect())]
        .into_iter().collect();
    save_dbms_type_mappings(&path, mappings).unwrap();
    let restored = read_settings(&path).unwrap();
    assert_eq!(restored.dbms_type_mappings[&Dbms::PostgreSql]["TEXT"], "varchar");
    assert_eq!(restored.type_mapping_profiles["User default"][&Dbms::PostgreSql]["TEXT"], "varchar");
    assert_eq!(restored.key_style, KeyStyle::Icon);
}

#[test]
fn deleting_migrated_mapping_does_not_restore_it_and_preserves_legacy_mappings() {
    use crate::diagram::models::Dbms;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mappings = [(Dbms::PostgreSql, [("TEXT".into(), "varchar".into())].into_iter().collect())]
        .into_iter().collect();
    save_dbms_type_mappings(&path, mappings).unwrap();
    save_physical_model_mapping_preset(&path, TypeMappingPreset::Custom("User default".into())).unwrap();
    delete_type_mapping_profile(&path, "User default").unwrap();
    let restored = read_settings(&path).unwrap();
    assert!(restored.type_mapping_profiles.is_empty());
    assert_eq!(restored.dbms_type_mappings[&Dbms::PostgreSql]["TEXT"], "varchar");
    assert_eq!(restored.physical_model_mapping_preset, TypeMappingPreset::International);
    remember_key_style(&path, KeyStyle::Icon).unwrap();
    assert!(read_settings(&path).unwrap().type_mapping_profiles.is_empty());
}

#[test]
fn deleting_an_inactive_mapping_keeps_the_active_mapping() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    save_type_mapping_profiles(&path, [
        ("First".into(), Default::default()),
        ("Second".into(), Default::default()),
    ].into_iter().collect()).unwrap();
    save_physical_model_mapping_preset(&path, TypeMappingPreset::Custom("Second".into())).unwrap();
    delete_type_mapping_profile(&path, "First").unwrap();
    let settings = read_settings(&path).unwrap();
    assert_eq!(settings.physical_model_mapping_preset, TypeMappingPreset::Custom("Second".into()));
    assert!(settings.type_mapping_profiles.contains_key("Second"));
}

#[test]
fn diagram_file_versions_reject_missing_invalid_or_future_versions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("versioned.json");
    let mut diagram = Diagram::new();
    diagram.add_table();
    save_diagram(&path, &diagram).unwrap();
    let current: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(current["format_version"], 0);
    assert!(load_diagram(&path).unwrap().models.is_empty());

    let mut legacy = current.clone();
    legacy.as_object_mut().unwrap().remove("format_version");
    let original = legacy.to_string();
    fs::write(&path, &original).unwrap();
    assert!(load_diagram(&path).err().unwrap().contains("version"));
    assert_eq!(fs::read_to_string(&path).unwrap(), original);

    for version in [serde_json::json!(1), serde_json::json!(2), serde_json::json!(-1), serde_json::json!(1.5),
        serde_json::json!("1"), serde_json::Value::Null] {
        let mut invalid = current.clone();
        invalid["format_version"] = version;
        fs::write(&path, invalid.to_string()).unwrap();
        assert!(load_diagram(&path).err().unwrap().contains("version"));
    }
}

#[test]
fn native_metadata_round_trips_in_every_diagram_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("source.db");
    rusqlite::Connection::open(&db_path).unwrap()
        .execute_batch("CREATE TABLE example (id INTEGER PRIMARY KEY, label TEXT DEFAULT 'x');")
        .unwrap();
    let preview = crate::dbms::sqlite::import::infer_file(&db_path).unwrap();
    let schema = crate::editor::explorer::physical_schema(&preview).unwrap();
    let mut diagram = Diagram::new();
    diagram.tables = schema.tables.clone();
    diagram.next_id = diagram.tables.iter()
        .flat_map(|table| std::iter::once(table.id).chain(table.columns.iter().map(|column| column.id)))
        .max().unwrap() + 1;
    diagram.models.push(crate::diagram::models::ImportedModels {
        name: "Example".into(),
        logical: schema.clone(),
        physical_models: vec![crate::diagram::models::PhysicalModel { database_properties: None, database_creation: None,
            dbms: Some(crate::diagram::models::Dbms::Sqlite),
            schema,
            presentation: Default::default(),
            actuals: Vec::new(),
        }],
    });
    let path = dir.path().join("diagram.json");
    save_diagram(&path, &diagram).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved["format_version"], 0);
    for pointer in ["/tables/0", "/models/0/logical/tables/0", "/models/0/physical_models/0/schema/tables/0"] {
        let table = saved.pointer(pointer).unwrap();
        assert!(table.get("native").is_some());
        assert!(table.get("sql_server").is_none());
    }
    let restored = load_diagram(&path).unwrap();
    assert!(restored.tables == diagram.tables);
    assert!(restored.models == diagram.models);
}

#[test]
fn index_folder_placement_defaults_to_both_and_persists_without_losing_settings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    assert_eq!(read_settings(&path).unwrap().index_folder_placement, IndexFolderPlacement::Both);
    fs::write(&path, r#"{"wrap_completion_names":true}"#).unwrap();
    assert_eq!(read_settings(&path).unwrap().index_folder_placement, IndexFolderPlacement::Both);
    for placement in [IndexFolderPlacement::UnderTables, IndexFolderPlacement::BesideTables, IndexFolderPlacement::Both] {
        set_index_folder_placement(&path, placement).unwrap();
        let settings = read_settings(&path).unwrap();
        assert_eq!(settings.index_folder_placement, placement);
        assert!(settings.wrap_completion_names);
        assert_eq!(placement.under_tables(), placement != IndexFolderPlacement::BesideTables);
        assert_eq!(placement.beside_tables(), placement != IndexFolderPlacement::UnderTables);
    }
}

#[test]
fn startup_log_clear_removes_current_and_rotated_entries_without_touching_settings() {
    use er_diagrams::test_support::error_log;
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    fs::write(&settings, "settings preserved").unwrap();
    error_log::append(&settings, "old-session", "", "old error").unwrap();
    fs::write(dir.path().join("errors.previous.jsonl"), "older error").unwrap();
    error_log::clear(&settings).unwrap();
    assert_eq!(fs::read_to_string(error_log::path(&settings)).unwrap(), "");
    assert!(!dir.path().join("errors.previous.jsonl").exists());
    assert_eq!(fs::read_to_string(&settings).unwrap(), "settings preserved");
    error_log::append(&settings, "new-session", "", "new error").unwrap();
    let text = fs::read_to_string(error_log::path(&settings)).unwrap();
    assert!(!text.contains("old error"));
    assert!(text.contains("new error"));
    error_log::clear(&settings).unwrap();
}

#[test]
fn identifier_quoting_defaults_and_persists_without_overwriting_other_settings() {
    use crate::ddl::identifier_quoting::IdentifierQuoting;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    assert_eq!(read_settings(&path).unwrap().identifier_quoting, IdentifierQuoting::WhenNeeded);
    fs::write(&path, r#"{"key_style":"Icon","wrap_completion_names":true}"#).unwrap();
    assert_eq!(read_settings(&path).unwrap().identifier_quoting, IdentifierQuoting::WhenNeeded);
    set_identifier_quoting(&path, IdentifierQuoting::Always).unwrap();
    let settings = read_settings(&path).unwrap();
    assert_eq!(settings.identifier_quoting, IdentifierQuoting::Always);
    assert_eq!(settings.key_style, KeyStyle::Icon);
    assert!(settings.wrap_completion_names);
    remember_key_style(&path, KeyStyle::Text).unwrap();
    assert_eq!(read_settings(&path).unwrap().identifier_quoting, IdentifierQuoting::Always);
    set_identifier_quoting(&path, IdentifierQuoting::WhenNeeded).unwrap();
    assert_eq!(read_settings(&path).unwrap().identifier_quoting, IdentifierQuoting::WhenNeeded);
    fs::write(&path, "invalid").unwrap();
    assert!(set_identifier_quoting(&path, IdentifierQuoting::Always).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "invalid");
}

#[test]
fn legacy_query_session_is_preserved_when_another_diagram_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let first = dir.path().join("first.json");
    let second = dir.path().join("second.json");
    save_diagram(&first, &Diagram::new()).unwrap();
    save_diagram(&second, &Diagram::new()).unwrap();
    let legacy = QuerySession {
        diagram: fs::canonicalize(&first).unwrap(),
        ..Default::default()
    };
    write_settings(
        &settings,
        &Settings {
            restore_connections: true,
            query_session: Some(legacy.clone()),
            ..Default::default()
        },
    )
    .unwrap();
    let other = QuerySession {
        diagram: fs::canonicalize(&second).unwrap(),
        ..Default::default()
    };
    save_query_session(&settings, other.clone()).unwrap();
    clear_last_diagram(&settings).unwrap();
    assert_eq!(
        query_session_for_diagram(&settings, &first).unwrap(),
        Some(legacy)
    );
    assert_eq!(
        query_session_for_diagram(&settings, &second).unwrap(),
        Some(other)
    );
}

#[test]
fn legacy_workspace_defaults_to_all_design_tabs_open() {
    for json in [
        r#"{}"#,
        r#"{"workspace_layout":{"design_view":"Grid","explorer_open":false}}"#,
    ] {
        let settings: Settings = serde_json::from_str(json).unwrap();
        assert_eq!(settings.workspace_layout.open_design_tabs, [true; 3]);
        assert!(settings.workspace_layout.design_view.is_some());
    }
    let layout = WorkspaceLayout {
        design_view: None,
        open_design_tabs: [false; 3],
        ..Default::default()
    };
    let restored: WorkspaceLayout =
        serde_json::from_str(&serde_json::to_string(&layout).unwrap()).unwrap();
    assert_eq!(restored, layout);
}

#[test]
fn key_style_defaults_and_preserves_last_diagram_in_both_save_orders() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let diagram = dir.path().join("diagram.json");
    save_diagram(&diagram, &Diagram::new()).unwrap();
    assert_eq!(key_style(&settings).unwrap(), KeyStyle::Text);
    remember_key_style(&settings, KeyStyle::Icon).unwrap();
    assert!(last_diagram(&settings).unwrap().is_none());
    remember_diagram(&settings, &diagram).unwrap();
    assert_eq!(key_style(&settings).unwrap(), KeyStyle::Icon);
    let expected = fs::canonicalize(&diagram).unwrap();
    assert_eq!(last_diagram(&settings).unwrap(), Some(expected.clone()));
    remember_key_style(&settings, KeyStyle::Text).unwrap();
    assert_eq!(last_diagram(&settings).unwrap(), Some(expected));
    assert_eq!(key_style(&settings).unwrap(), KeyStyle::Text);
}

#[test]
fn legacy_settings_default_to_text_and_invalid_settings_are_not_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    fs::write(&path, r#"{"last_diagram":"example.json"}"#).unwrap();
    assert_eq!(key_style(&path).unwrap(), KeyStyle::Text);
    assert_eq!(
        last_diagram(&path).unwrap(),
        Some(PathBuf::from("example.json"))
    );
    fs::write(&path, "invalid").unwrap();
    assert!(remember_key_style(&path, KeyStyle::Icon).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "invalid");
}

#[test]
fn query_completion_setting_defaults_off_and_persists_without_losing_other_settings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    fs::write(&path, r#"{"key_style":"Icon"}"#).unwrap();
    assert!(!wrap_completion_names(&path).unwrap());
    set_wrap_completion_names(&path, true).unwrap();
    assert!(wrap_completion_names(&path).unwrap());
    assert_eq!(key_style(&path).unwrap(), KeyStyle::Icon);
    set_wrap_completion_names(&path, false).unwrap();
    assert!(!wrap_completion_names(&path).unwrap());
    fs::write(&path, "invalid").unwrap();
    assert!(set_wrap_completion_names(&path, true).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "invalid");
}

#[test]
fn legacy_query_tabs_receive_default_layout_without_losing_sql() {
    let query = serde_json::json!({
        "model": 0,
        "source": {
            "SqlServer": {
                "profile_name": "test", "host": "localhost", "port": "1433",
                "database": "example", "windows_auth": true,
                "ca_file": "", "trust_server_certificate": false
            }
        },
        "sql": "SELECT 1"
    });
    let saved: SavedQuery = serde_json::from_value(query).unwrap();
    assert_eq!(saved.output_height, 220.0);
    assert_eq!(saved.zoom_percent, 100);
    assert!(!saved.messages);
    assert_eq!(saved.sql, "SELECT 1");
}
#[test]
fn error_logs_are_bounded_structured_and_rotate_once() {
    use er_diagrams::test_support::error_log;
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    error_log::append(&settings, "database-refresh", "server/database", "first\nerror").unwrap();
    let path = error_log::path(&settings);
    let contents = std::fs::read_to_string(&path).unwrap();
    assert_eq!(contents.lines().count(), 1);
    let event: serde_json::Value = serde_json::from_str(contents.trim()).unwrap();
    assert_eq!(event["operation"], "database-refresh");
    assert_eq!(event["error"], "first\nerror");
    assert!(event["unix_seconds"].is_number());
    std::fs::write(&path, vec![b'x'; error_log::MAX_BYTES as usize]).unwrap();
    error_log::append(&settings, "database-refresh", "server/database", &"é".repeat(9000)).unwrap();
    assert!(std::fs::metadata(&path).unwrap().len() <= error_log::MAX_BYTES);
    let backup = dir.path().join("errors.previous.jsonl");
    assert_eq!(std::fs::metadata(&backup).unwrap().len(), error_log::MAX_BYTES);
    let event: serde_json::Value = serde_json::from_str(std::fs::read_to_string(&path).unwrap().trim()).unwrap();
    assert_eq!(event["error"].as_str().unwrap().chars().count(), 4096);
    std::fs::write(&path, vec![b'y'; error_log::MAX_BYTES as usize]).unwrap();
    error_log::append(&settings, "database-refresh", "server/database", "latest").unwrap();
    assert_eq!(std::fs::read(&backup).unwrap()[0], b'y');
    let blocked = dir.path().join("blocked");
    std::fs::write(&blocked, "not a directory").unwrap();
    assert!(error_log::append(&blocked.join("settings.json"), "operation", "target", "error").is_err());
}
