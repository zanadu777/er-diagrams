use super::*;

#[test]
fn explorer_refresh_resolves_credentials_only_from_matching_vault_profile() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    fill_profile(&mut editor.server);
    let source = crate::diagram::models::DatabaseSource::sql_server(&editor.server.profile);
    assert!(editor.explorer_connection(&source).is_err());
    let mut vault = Vault::create("test master password").unwrap();
    vault.profiles.push(editor.server.profile.clone());
    editor.server.vault = Some(vault);
    let profile = editor.explorer_connection(&source).unwrap();
    assert_eq!(profile.password, "test_password");
    assert_eq!(profile.host, "db.example.test");
    editor.server.vault.as_mut().unwrap().profiles[0].host = "different.example.test".into();
    assert!(editor.explorer_connection(&source).is_err());
}

#[test]
fn attaching_saved_connection_preserves_credentials_in_vault() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    fill_profile(&mut editor.server);
    assert!(editor.saved_database_sources().is_err());
    let mut vault = Vault::create("test master password").unwrap();
    vault.profiles.push(editor.server.profile.clone());
    editor.server.vault = Some(vault);
    let sources = editor.saved_database_sources().unwrap();
    assert_eq!(sources.len(), 1);
    let json = serde_json::to_string(&sources[0]).unwrap();
    assert!(!json.contains("test_user"));
    assert!(!json.contains("test_password"));
    assert_eq!(
        editor.explorer_connection(&sources[0]).unwrap().password,
        "test_password"
    );
}

#[test]
fn existing_model_connect_button_attaches_selected_profile() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.add_table();
    let schema = crate::diagram::models::Schema {
        tables: editor.diagram.tables.clone(),
        relationships: vec![],
        procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    };
    editor
        .diagram
        .models
        .push(crate::diagram::models::ImportedModels {
            name: "Existing model".into(),
            logical: schema.clone(),
            physical_models: vec![crate::diagram::models::PhysicalModel {
                presentation: Default::default(),
                schema,
                dbms: Some(crate::diagram::models::Dbms::SqlServer),
                actuals: vec![],
            }],
        });
    fill_profile(&mut editor.server);
    let mut vault = Vault::create("test master password").unwrap();
    vault.profiles.push(editor.server.profile.clone());
    editor.server.vault = Some(vault);
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
                events,
                ..Default::default()
            },
            |root| editor.show_explorer(root),
        )
    };
    fn text(shape: &egui::Shape, label: &str) -> Option<Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text().trim() == label => {
                Some(t.pos + t.galley.size() / 2.0)
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| text(s, label)),
            _ => None,
        }
    }
    let click = |editor: &mut Editor, pos| {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(editor, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(editor, vec![button(false)])
    };
    let output = frame(&mut editor, vec![]);
    let folder = output
        .shapes
        .iter()
        .find_map(|s| text(&s.shape, "Actual databases"))
        .unwrap();
    let secondary = |pressed| egui::Event::PointerButton {
        pos: folder,
        button: egui::PointerButton::Secondary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(
        &mut editor,
        vec![egui::Event::PointerMoved(folder), secondary(true)],
    );
    frame(&mut editor, vec![secondary(false)]);
    let output = frame(&mut editor, vec![]);
    let connect = output
        .shapes
        .iter()
        .find_map(|s| text(&s.shape, "Add actual database..."))
        .expect("connect context menu");
    let _ = click(&mut editor, connect);
    let output = frame(&mut editor, vec![]);
    let saved = output
        .shapes
        .iter()
        .find_map(|s| text(&s.shape, "Test server — db.example.test / app"))
        .expect("saved connection in picker");
    let _ = click(&mut editor, saved);
    let output = frame(&mut editor, vec![]);
    assert_eq!(
        Some(&editor.diagram.models[0].physical_models[0].actuals[0].source),
        Some(&crate::diagram::models::DatabaseSource::sql_server(
            &editor.server.profile
        ))
    );
    assert!(
        output
            .shapes
            .iter()
            .any(|s| text(&s.shape, "Actual databases").is_some())
    );
    let path = dir.path().join("diagram.json");
    editor.save_diagram(&path).unwrap();
    let file = std::fs::read_to_string(path).unwrap();
    assert!(!file.contains("test_user") && !file.contains("test_password"));
}

fn fill_profile(state: &mut ServerState) {
    state.profile.name = " Test server ".into();
    state.profile.host = "db.example.test".into();
    state.profile.database = "app".into();
    state.profile.windows_auth = false;
    state.profile.username = "test_user".into();
    state.profile.password = "test_password".into();
    state.profile.trust_server_certificate = true;
}

#[test]
fn save_request_creates_vault_and_persists_connection() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("credentials.vault");
    let mut state = ServerState::default();
    fill_profile(&mut state);
    state.request_save(&path).unwrap();
    assert!(state.pending_save);
    assert!(!path.exists());
    state.master.push_str("test master password");
    state.confirmation.push_str("test master password");
    state.open_vault(&path, false).unwrap();
    assert!(!state.pending_save);
    assert!(state.saved_notice);
    assert!(state.master.is_empty());
    assert!(state.confirmation.is_empty());
    assert_eq!(state.profile.name, "Test server");
    let restored = Vault::unlock(&path, Some("test master password")).unwrap();
    let profile = &restored.profiles[0];
    assert_eq!(profile.name, "Test server");
    assert_eq!(profile.host, "db.example.test");
    assert_eq!(profile.database, "app");
    assert_eq!(profile.username, "test_user");
    assert_eq!(profile.password, "test_password");
    assert!(!profile.windows_auth);
    assert!(profile.trust_server_certificate);
    assert!(
        !std::fs::read_to_string(path)
            .unwrap()
            .contains("test_password")
    );
}

#[test]
fn unlocking_to_save_keeps_entered_connection_and_updates_existing_profile() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("credentials.vault");
    let mut state = ServerState::default();
    state.master.push_str("test master password");
    state.confirmation.push_str("test master password");
    state.open_vault(&path, false).unwrap();
    fill_profile(&mut state);
    state.request_save(&path).unwrap();
    state.vault.as_mut().unwrap().profiles[0].name = " Test server ".into();
    state.vault.as_ref().unwrap().save(&path).unwrap();
    state.vault = None;
    state.profile.name = "test SERVER".into();
    state.profile.password = "updated_password".into();
    state.request_save(&path).unwrap();
    state.master.push_str("wrong password");
    assert!(state.open_vault(&path, true).is_err());
    assert!(state.pending_save);
    assert_eq!(state.profile.password, "updated_password");
    state.master.push_str("test master password");
    state.open_vault(&path, true).unwrap();
    let restored = Vault::unlock(&path, Some("test master password")).unwrap();
    assert_eq!(restored.profiles.len(), 1);
    assert_eq!(restored.profiles[0].name, "test SERVER");
    assert_eq!(restored.profiles[0].password, "updated_password");
}

#[test]
fn invalid_or_failed_save_does_not_replace_saved_connection() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("credentials.vault");
    let mut state = ServerState::default();
    assert!(state.request_save(&path).is_err());
    assert!(!state.pending_save);
    state.master.push_str("test master password");
    state.confirmation.push_str("test master password");
    state.open_vault(&path, false).unwrap();
    fill_profile(&mut state);
    state.save_profile(&path).unwrap();
    state.profile.password = "new_password".into();
    let invalid_path = dir.path().join("credentials.vault").join("vault");
    assert!(state.save_profile(&invalid_path).is_err());
    assert!(!state.saved_notice);
    assert_eq!(
        state.vault.as_ref().unwrap().profiles[0].password,
        "test_password"
    );
    assert_eq!(
        Vault::unlock(&path, Some("test master password"))
            .unwrap()
            .profiles[0]
            .password,
        "test_password"
    );
}

#[test]
fn cancelling_connection_clears_pending_save_and_vault_input() {
    let mut state = ServerState::default();
    state.pending_save = true;
    state.master.push_str("test master password");
    state.confirmation.push_str("test master password");
    state.cancel_connection();
    assert!(!state.pending_save);
    assert!(state.master.is_empty());
    assert!(state.confirmation.is_empty());
}

#[test]
fn successful_connection_cancels_pending_save_and_clears_vault_input() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.server.connection_open = true;
    editor.server.pending_save = true;
    editor.server.master.push_str("test master password");
    let (sender, receiver) = mpsc::channel();
    sender
        .send(Ok(crate::import::ImportPreview {
            procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
            table_definitions: Vec::new(),
            native_types: vec![],
            tables: vec![],
            selected: vec![],
            links: vec![],
            layout: Default::default(),
        }))
        .unwrap();
    editor.server.worker = Some(receiver);
    let ctx = egui::Context::default();
    let _ = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
        editor.show_server_windows(root.ctx())
    });
    assert!(editor.database_preview.is_some());
    assert!(!editor.server.pending_save);
    assert!(editor.server.master.is_empty());
    assert!(!editor.server.connection_open);
}

#[test]
fn connection_window_saves_and_selects_a_profile() {
    fn text_position(shapes: &[egui::epaint::ClippedShape], text: &str) -> Pos2 {
        fn find(shape: &egui::Shape, text: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(shape) if shape.galley.job.text == text => {
                    Some(shape.pos + shape.galley.size() / 2.0)
                }
                egui::Shape::Vec(shapes) => shapes.iter().rev().find_map(|s| find(s, text)),
                _ => None,
            }
        }
        shapes
            .iter()
            .rev()
            .find_map(|s| find(&s.shape, text))
            .unwrap_or_else(|| panic!("Could not find {text:?}"))
    }
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.server.connection_open = true;
    fill_profile(&mut editor.server);
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
                events,
                ..Default::default()
            },
            |root| editor.show_server_windows(root.ctx()),
        )
    };
    let click = |editor: &mut Editor, pos| {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(editor, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(editor, vec![button(false)])
    };
    frame(&mut editor, vec![]);
    let output = frame(&mut editor, vec![]);
    let pos = text_position(&output.shapes, "Save connection");
    click(&mut editor, pos);
    assert!(editor.server.pending_save);
    editor.server.master.push_str("test master password");
    editor.server.confirmation.push_str("test master password");
    let output = frame(&mut editor, vec![]);
    let pos = text_position(&output.shapes, "Create vault");
    click(&mut editor, pos);
    assert!(editor.server.saved_notice, "{:?}", editor.error);
    editor.server.profile = Profile::default();
    let output = frame(&mut editor, vec![]);
    let pos = text_position(&output.shapes, "Choose a connection");
    click(&mut editor, pos);
    let output = frame(&mut editor, vec![]);
    let pos = text_position(&output.shapes, "Test server (SQL Server)");
    click(&mut editor, pos);
    assert_eq!(editor.server.profile.host, "db.example.test");
    assert_eq!(editor.server.profile.password, "test_password");
    assert!(editor.error.is_none());
}

#[test]
fn settings_and_connection_windows_are_available_without_a_vault() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.server.settings_open = true;
    editor.server.connection_open = true;
    let ctx = egui::Context::default();
    let _ = crate::editor::test_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
            ..Default::default()
        },
        |root| editor.show_server_windows(root.ctx()),
    );
    assert!(editor.server.settings_open);
    assert!(editor.server.connection_open);
    assert!(editor.server.vault.is_none());
    assert!(editor.error.is_none());
}

#[test]
fn query_editor_setting_can_be_enabled_and_restored() {
    fn position(shapes: &[egui::epaint::ClippedShape], text: &str) -> Pos2 {
        fn find(shape: &egui::Shape, text: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == text => {
                    Some(t.pos + t.galley.size() / 2.0)
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, text)),
                _ => None,
            }
        }
        shapes.iter().find_map(|s| find(&s.shape, text)).unwrap()
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut editor = Editor::new(Ok(path.clone()));
    assert!(!editor.wrap_completion_names);
    editor.server.settings_open = true;
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
                events,
                ..Default::default()
            },
            |root| editor.show_server_windows(root.ctx()),
        )
    };
    let click = |editor: &mut Editor, pos| {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(editor, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(editor, vec![button(false)]);
    };
    frame(&mut editor, vec![]);
    let output = frame(&mut editor, vec![]);
    click(&mut editor, position(&output.shapes, "Query Editor"));
    let output = frame(&mut editor, vec![]);
    click(
        &mut editor,
        position(&output.shapes, "Wrap names in brackets on autocomplete"),
    );
    assert!(editor.wrap_completion_names, "{:?}", editor.error);
    let output = frame(&mut editor, vec![]);
    click(&mut editor, position(&output.shapes, "Always quote identifiers"));
    assert_eq!(editor.identifier_quoting, crate::ddl::identifier_quoting::IdentifierQuoting::Always, "{:?}", editor.error);
    let restored = Editor::new(Ok(path));
    assert!(restored.wrap_completion_names);
    assert_eq!(restored.identifier_quoting, crate::ddl::identifier_quoting::IdentifierQuoting::Always);
}

#[cfg(windows)]
#[test]
fn saved_vault_unlocks_automatically_only_when_enabled() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("credentials.vault");
    let mut vault = Vault::create("a sufficiently long password").unwrap();
    vault.save(&path).unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.initialize_vault(&path);
    assert!(editor.server.vault.is_none());
    vault.save_auto(&path, true).unwrap();
    let mut restarted = Editor::new(Ok(dir.path().join("settings.json")));
    restarted.initialize_vault(&path);
    assert!(restarted.server.vault.is_some());
    assert!(restarted.error.is_none());
}

#[cfg(windows)]
#[test]
fn inline_setup_can_enable_automatic_unlock_and_restore_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("credentials.vault");
    let mut state = ServerState::default();
    fill_profile(&mut state);
    state.request_save(&path).unwrap();
    state.master.push_str("test master password");
    state.confirmation.push_str("test master password");
    state.auto_unlock_on_open = true;
    state.open_vault(&path, false).unwrap();
    let mut restarted = Editor::new(Ok(dir.path().join("settings.json")));
    restarted.initialize_vault(&path);
    let profile = &restarted.server.vault.as_ref().unwrap().profiles[0];
    assert_eq!(profile.name, "Test server");
    assert_eq!(profile.password, "test_password");
}
