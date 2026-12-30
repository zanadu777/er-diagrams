use super::*;


#[test]
fn creation_script_tabs_render_highlighted_sql_and_restore_without_a_connection() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let sql =
        "CREATE TABLE [Example] ([id] int NOT NULL, [name] nvarchar(30) NULL, PRIMARY KEY ([id]));";
    let id = editor.queries.open_creation_text(
        0,
        "Example: SQL Server creation".into(),
        sql.into(),
        crate::diagram::models::Dbms::SqlServer,
        None,
        crate::diagram::models::Schema {
            tables: vec![],
            relationships: vec![],
            procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
            refresh_baseline: None,
            island_names: vec![],
        },
    );
    editor.active_tab = DesignTab::Query(id);
    for dark in [false, true] {
        let ctx = egui::Context::default();
        ctx.set_visuals(if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        });
        let output = crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
                events: vec![egui::Event::Key {
                    key: egui::Key::F5,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |root| editor.show_query(root, id),
        );
        fn colored_sql(shape: &egui::Shape, sql: &str) -> bool {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == sql => {
                    let colors: std::collections::HashSet<_> = text
                        .galley
                        .job
                        .sections
                        .iter()
                        .map(|part| part.format.color)
                        .collect();
                    colors.len() > 1
                }
                egui::Shape::Vec(shapes) => shapes.iter().any(|shape| colored_sql(shape, sql)),
                _ => false,
            }
        }
        assert!(
            output
                .shapes
                .iter()
                .any(|shape| colored_sql(&shape.shape, sql)),
            "script lacks SQL coloring"
        );
    }
    assert!(editor.error.is_none(), "{:?}", editor.error);
    assert!(editor.queries.tabs[0].session.sender.is_none());
    assert!(!editor.queries.tabs[0].session.running);
    let session = editor
        .queries
        .snapshot("diagram.json".into(), editor.active_tab);
    let mut restored = QueryState::default();
    let selected = restored
        .restore(serde_json::from_str(&serde_json::to_string(&session).unwrap()).unwrap())
        .unwrap();
    assert_eq!(restored.sql(selected), sql);
    assert_eq!(
        restored.tabs().next().unwrap().1,
        "Example: SQL Server creation"
    );
    assert!(!restored.tabs[0].reconnect_pending);
    assert_eq!(
        restored.tabs[0].dbms,
        Some(crate::diagram::models::Dbms::SqlServer)
    );
    editor.close_query_with_confirmation(id, |_| true);
    assert_eq!(editor.queries.tabs().count(), 0);
}

#[test]
fn new_diagram_protects_query_work_and_running_queries() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.queries.open(source());
    editor.queries.tabs[0].sql = "SELECT 1".into();
    assert!(
        !editor
            .new_diagram_with_confirmation(|warning| {
                assert!(warning.contains("query text"));
                assert!(!warning.contains("transaction"));
                false
            })
            .unwrap()
    );
    assert_eq!(editor.queries.tabs[0].sql, "SELECT 1");
    let (_sender, receiver) = mpsc::channel();
    editor.queries.tabs[0].session.running = true;
    editor.queries.tabs[0].session.receiver = Some(receiver);
    assert!(
        editor
            .new_diagram_with_confirmation(|_| panic!("must not confirm running query"))
            .is_err()
    );
    assert_eq!(editor.queries.tabs[0].sql, "SELECT 1");
    editor.queries.tabs[0].session.running = false;
    assert!(editor.new_diagram_with_confirmation(|_| true).unwrap());
    assert!(editor.queries.tabs.is_empty());
}

#[test]
fn new_diagram_only_warns_about_actual_query_risks() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.queries.open(source());
    let (sender, _receiver) = mpsc::channel();
    editor.queries.tabs[0].session.sender = Some(sender);
    assert!(
        editor
            .new_diagram_with_confirmation(|_| panic!("idle connection is safe"))
            .unwrap()
    );

    editor.queries.open(source());
    let (sender, _receiver) = mpsc::channel();
    editor.queries.tabs[0].session.sender = Some(sender);
    editor.queries.tabs[0].session.result = Some(QueryResult {
        transaction_open: Some(true),
        ..Default::default()
    });
    assert!(
        !editor
            .new_diagram_with_confirmation(|warning| {
                assert!(warning.contains("transactions"));
                assert!(!warning.contains("query text"));
                false
            })
            .unwrap()
    );
    assert_eq!(editor.queries.tabs.len(), 1);
    assert!(editor.new_diagram_with_confirmation(|_| true).unwrap());
}

#[test]
fn new_diagram_preserves_restored_queries_across_restarts_and_other_diagrams() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let first = dir.path().join("first.json");
    let second = dir.path().join("second.json");
    let mut editor = Editor::new(Ok(settings.clone()));
    editor.save_diagram(&first).unwrap();
    crate::storage::set_restore_connections(&settings, true).unwrap();
    editor.restore_connections = true;
    editor.queries.open_for_model(source(), 0);
    editor.queries.tabs[0].sql = "SELECT 1".into();
    editor.save_workspace().unwrap();

    let mut restored = Editor::new(Ok(settings.clone()));
    assert_eq!(restored.queries.tabs[0].sql, "SELECT 1");
    let (sender, _receiver) = mpsc::channel();
    restored.queries.tabs[0].session.sender = Some(sender);
    restored.queries.tabs[0].sql = "SELECT 123".into();
    assert!(
        restored
            .new_diagram_with_confirmation(|_| panic!("saved query must not prompt"))
            .unwrap()
    );
    restored.save_workspace().unwrap();
    restored.save_diagram(&second).unwrap();
    restored.queries.open_for_model(source(), 0);
    restored.queries.tabs[0].sql = "SELECT 2".into();
    restored.save_workspace().unwrap();
    drop(restored);

    let mut restarted = Editor::new(Ok(settings.clone()));
    assert_eq!(restarted.queries.tabs[0].sql, "SELECT 2");
    restarted.open_diagram(&first).unwrap();
    assert_eq!(restarted.queries.tabs[0].sql, "SELECT 123");
    restarted.open_diagram(&second).unwrap();
    assert_eq!(restarted.queries.tabs[0].sql, "SELECT 2");
    crate::storage::set_restore_connections(&settings, false).unwrap();
    crate::storage::set_restore_connections(&settings, true).unwrap();
    assert!(
        crate::storage::query_session_for_diagram(&settings, &first)
            .unwrap()
            .is_none()
    );
}

#[test]
fn new_diagram_keeps_queries_if_session_cannot_be_saved() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let mut editor = Editor::new(Ok(settings.clone()));
    let diagram = dir.path().join("diagram.json");
    editor.save_diagram(&diagram).unwrap();
    crate::storage::set_restore_connections(&settings, true).unwrap();
    editor.restore_connections = true;
    editor.queries.open_for_model(source(), 0);
    editor.queries.tabs[0].sql = "SELECT 1".into();
    editor.settings_path = Err("settings unavailable".into());
    assert!(
        editor
            .new_diagram_with_confirmation(|_| panic!("query should be preserved"))
            .is_err()
    );
    assert_eq!(editor.queries.tabs[0].sql, "SELECT 1");
    assert_eq!(editor.path.as_deref(), Some(diagram.as_path()));
}

#[test]
fn query_schema_loading_reports_results_and_worker_failure() {
    let mut state = QueryState::default();
    state.open(source());
    let tab = &mut state.tabs[0];
    let (sender, receiver) = mpsc::channel();
    tab.schema_receiver = Some(receiver);
    sender.send(Err("connection refused".into())).unwrap();
    tab.poll_schema();
    assert_eq!(tab.schema_error.as_deref(), Some("connection refused"));
    assert!(tab.schema_receiver.is_none());

    let (sender, receiver) = mpsc::channel();
    tab.schema_receiver = Some(receiver);
    sender
        .send(Ok(crate::diagram::models::Schema {
            tables: vec![],
            relationships: vec![],
            procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
            refresh_baseline: None,
            island_names: vec![],
        }))
        .unwrap();
    tab.poll_schema();
    assert!(tab.fallback_schema.is_some());
    assert!(tab.schema_error.is_none());

    let (sender, receiver) = mpsc::channel();
    tab.schema_receiver = Some(receiver);
    drop(sender);
    tab.poll_schema();
    assert_eq!(
        tab.schema_error.as_deref(),
        Some("Schema loading worker stopped unexpectedly.")
    );
}

#[test]
fn cross_schema_loading_caches_success_and_errors() {
    let mut state = QueryState::default();
    state.open(source());
    let tab = &mut state.tabs[0];
    let (sender, receiver) = mpsc::channel();
    tab.cross_receiver = Some(("other".into(), receiver));
    sender
        .send(Ok((
            "Other".into(),
            crate::diagram::models::Schema {
                tables: vec![],
                relationships: vec![],
                procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
                refresh_baseline: None,
                island_names: vec![],
            },
        )))
        .unwrap();
    tab.poll_cross_schema();
    assert!(
        matches!(tab.cross_schemas.get("other"), Some(CrossSchema::Loaded(name, _)) if name == "Other")
    );
    let (sender, receiver) = mpsc::channel();
    tab.cross_receiver = Some(("denied".into(), receiver));
    sender.send(Err("permission denied".into())).unwrap();
    tab.poll_cross_schema();
    assert!(
        matches!(tab.cross_schemas.get("denied"), Some(CrossSchema::Failed(error)) if error == "permission denied")
    );
}

#[test]
fn exit_warning_only_reports_known_running_queries_or_open_transactions() {
    let mut state = QueryState::default();
    assert!(state.exit_warning().is_none());
    state.open(source());
    state.tabs[0].sql = "SELECT 1".into();
    assert!(state.exit_warning().is_none());
    let (sender, _receiver) = mpsc::channel();
    state.tabs[0].session.sender = Some(sender);
    assert!(state.exit_warning().is_none());
    state.tabs[0].session.result = Some(QueryResult {
        transaction_open: Some(false),
        ..Default::default()
    });
    assert!(state.exit_warning().is_none());
    state.tabs[0].session.result.as_mut().unwrap().transaction_open = Some(true);
    let warning = state.exit_warning().unwrap();
    assert!(warning.contains("has an open transaction"));
    assert!(!warning.contains("SQL is still running"));
    state.tabs[0].session.running = true;
    let warning = state.exit_warning().unwrap();
    assert!(warning.contains("SQL is still running."));
    state.tabs[0].session.running = false;
    state.tabs[0].session.sender = None;
    assert!(state.exit_warning().is_none());
}

#[test]
fn transaction_state_updates_after_each_query_and_clears_on_failure() {
    let mut state = QueryState::default();
    state.open(source());
    let (commands, _command_rx) = mpsc::channel();
    let (events, receiver) = mpsc::channel();
    state.tabs[0].session.sender = Some(commands);
    state.tabs[0].session.receiver = Some(receiver);
    for open in [true, false, true] {
        state.tabs[0].session.running = true;
        events
            .send(SessionEvent::Result(QueryResult {
                transaction_open: Some(open),
                ..Default::default()
            }))
            .unwrap();
        state.poll();
        assert_eq!(state.exit_warning().is_some(), open);
    }
    state.tabs[0].session.running = true;
    events
        .send(SessionEvent::Result(QueryResult {
            failed: true,
            ..Default::default()
        }))
        .unwrap();
    state.poll();
    assert!(state.exit_warning().is_none());
}

#[test]
fn completion_messages_distinguish_returned_rows_from_affected_rows() {
    let time = chrono::DateTime::from_timestamp(0, 0).unwrap();
    let (message, failed) = completion_message(Ok(()), true, 12_345, time);
    assert_eq!(
        message,
        "(12345 rows returned)\n\nCompletion time: 1970-01-01T00:00:00+00:00"
    );
    assert!(!failed);
    let (message, failed) = completion_message(Ok(()), false, 0, time);
    assert!(message.contains("Affected-row counts are unavailable."));
    assert!(!failed);
    let (message, failed) = completion_message(Err("bad SQL".into()), true, 1, time);
    assert!(failed);
    assert!(message.contains("Query failed: bad SQL"));
    assert!(message.contains("Completion time:"));
}

#[test]
fn output_tabs_and_editor_zoom_are_interactive() {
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
        shapes
            .iter()
            .find_map(|s| find(&s.shape, text))
            .unwrap_or_else(|| panic!("Missing {text}"))
    }
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let id = editor.queries.open(source());
    editor.queries.tabs[0].sql = "SELECT 42".into();
    editor.queries.tabs[0].session.result = Some(QueryResult {
        sets: vec![ResultSet {
            columns: vec!["answer".into()],
            rows: vec![vec!["42".into()]],
            ..Default::default()
        }],
        message: "(1 rows returned)\n\nCompletion time: 1970-01-01T00:00:00+00:00".into(),
        ..Default::default()
    });
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                events,
                ..Default::default()
            },
            |root| editor.show_query(root, id),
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
    assert!(position(&output.shapes, "SELECT 42").y < position(&output.shapes, "100 %").y);
    assert!(position(&output.shapes, "100 %").y < position(&output.shapes, "Results").y);
    let text_height = |shapes: &[egui::epaint::ClippedShape]| {
        shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "SELECT 42" => Some(t.galley.size().y),
                _ => None,
            })
            .unwrap()
    };
    let initial_height = text_height(&output.shapes);
    position(&output.shapes, "answer");
    click(&mut editor, position(&output.shapes, "Messages"));
    let output = frame(&mut editor, vec![]);
    position(
        &output.shapes,
        "(1 rows returned)\n\nCompletion time: 1970-01-01T00:00:00+00:00",
    );
    click(&mut editor, position(&output.shapes, "100 %"));
    let output = frame(&mut editor, vec![]);
    click(&mut editor, position(&output.shapes, "150 %"));
    assert_eq!(editor.queries.tabs[0].zoom_percent, 150);
    let output = frame(&mut editor, vec![]);
    assert!(text_height(&output.shapes) > initial_height);
}

fn source() -> DatabaseSource {
    DatabaseSource::SqlServer {
        profile_name: "test".into(),
        host: "localhost".into(),
        port: "1433".into(),
        database: "example".into(),
        windows_auth: true,
        ca_file: String::new(),
        trust_server_certificate: false,
    }
}

#[test]
fn output_splitter_keeps_dragged_height_after_release_with_or_without_results() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let id = editor.queries.open(source());
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                events,
                ..Default::default()
            },
            |root| editor.show_query(root, id),
        )
    };
    for messages in [false, true] {
        if messages {
            editor.queries.tabs[0].messages = true;
            editor.queries.tabs[0].session.result = Some(QueryResult {
                message: "done".into(),
                ..Default::default()
            });
        }
        frame(&mut editor, vec![]);
        frame(&mut editor, vec![]);
        let before = editor.queries.tabs[0].output_height;
        let from = Pos2::new(500.0, 792.0 - before);
        let to = from - Vec2::new(0.0, 80.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(from)]);
        frame(&mut editor, vec![button(from, true)]);
        frame(&mut editor, vec![egui::Event::PointerMoved(to)]);
        frame(&mut editor, vec![]);
        frame(&mut editor, vec![button(to, false)]);
        for _ in 0..3 {
            frame(&mut editor, vec![]);
        }
        let after = editor.queries.tabs[0].output_height;
        assert!(
            (after - before - 80.0).abs() < 5.0,
            "before={before}, after={after}"
        );
    }
}

#[test]
fn query_attempts_are_saved_and_history_opens_a_new_tab() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let mut editor = Editor::new(Ok(settings.clone()));
    let mut connection = source();
    if let DatabaseSource::SqlServer { windows_auth, .. } = &mut connection {
        *windows_auth = false;
    }
    let id = editor.queries.open_for_model(connection.clone(), 0);
    editor.active_tab = DesignTab::Query(id);
    editor.queries.tabs[0].sql = "SELECT 42".into();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                events,
                ..Default::default()
            },
            |root| editor.show_query(root, id),
        )
    };
    let key = |pressed| egui::Event::Key {
        key: egui::Key::F5,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![]);
    frame(&mut editor, vec![key(true)]);
    frame(&mut editor, vec![key(false)]);
    assert!(editor.error.as_ref().unwrap().contains("vault"));
    frame(&mut editor, vec![key(true)]);
    frame(&mut editor, vec![key(false)]);
    editor.queries.tabs[0].sql = "  ".into();
    frame(&mut editor, vec![key(true)]);
    frame(&mut editor, vec![key(false)]);
    editor.queries.tabs[0].sql = "SELECT 42".into();
    editor.queries.tabs[0].session.running = true;
    frame(&mut editor, vec![key(true)]);
    frame(&mut editor, vec![key(false)]);
    editor.queries.tabs[0].session.running = false;
    let (history, _) = super::super::query_history::search(&settings, &connection, "", 0).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].sql, "SELECT 42");
    assert_eq!(history[0].run_count, 2);

    fn label(shape: &egui::Shape, text: &str) -> Option<Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text().contains(text) => {
                Some(t.pos + t.galley.size() / 2.0)
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| label(s, text)),
            _ => None,
        }
    }
    let click = |editor: &mut Editor, pos| {
        let event = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(editor, vec![egui::Event::PointerMoved(pos), event(true)]);
        frame(editor, vec![event(false)])
    };
    let output = frame(&mut editor, vec![]);
    let button = output
        .shapes
        .iter()
        .find_map(|s| label(&s.shape, "Query history..."))
        .unwrap();
    click(&mut editor, button);
    let output = frame(&mut editor, vec![]);
    let entry = output
        .shapes
        .iter()
        .find_map(|s| label(&s.shape, "SELECT 42  (2 runs)"))
        .unwrap();
    click(&mut editor, entry);
    let output = frame(&mut editor, vec![]);
    let button = output
        .shapes
        .iter()
        .find_map(|s| label(&s.shape, "Open in new query tab"))
        .unwrap();
    click(&mut editor, button);
    assert_eq!(editor.queries.tabs.len(), 2);
    assert_eq!(editor.queries.tabs[0].sql, "SELECT 42");
    assert_eq!(editor.queries.tabs[1].sql, "SELECT 42");
    assert_eq!(editor.queries.tabs[1].source, Some(connection));
    assert_eq!(editor.queries.tabs[1].model, Some(0));
    assert!(editor.active_tab == DesignTab::Query(editor.queries.tabs[1].id));
    assert!(editor.queries.tabs[1].session.sender.is_none());
}

#[test]
fn history_write_failure_prevents_execution() {
    let dir = tempfile::tempdir().unwrap();
    let bad_parent = dir.path().join("file");
    std::fs::write(&bad_parent, "not a directory").unwrap();
    let mut editor = Editor::new(Ok(bad_parent.join("settings.json")));
    let id = editor.queries.open(source());
    editor.queries.tabs[0].sql = "SELECT 1".into();
    let ctx = egui::Context::default();
    crate::editor::test_frame(
        &ctx,
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::F5,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
        |root| editor.show_query(root, id),
    );
    assert!(editor.error.as_ref().unwrap().contains("not executed"));
    assert!(editor.queries.tabs[0].session.sender.is_none());
}

#[test]
fn query_session_restores_text_and_active_tab_without_executing() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let diagram_path = dir.path().join("diagram.json");
    let mut editor = Editor::new(Ok(settings.clone()));
    let schema = crate::diagram::models::Schema {
        tables: vec![],
        relationships: vec![],
        procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    };
    editor
        .diagram
        .models
        .push(crate::diagram::models::ImportedModels {
            name: "Example".into(),
            logical: schema.clone(),
            physical_models: vec![crate::diagram::models::PhysicalModel { database_properties: None, database_creation: None,
                presentation: Default::default(),
                dbms: Some(crate::diagram::models::Dbms::SqlServer),
                schema,
                actuals: vec![crate::diagram::models::ActualDatabase {
                    name: "test".into(),
                    source: source(),
                }],
            }],
        });
    editor.save_diagram(&diagram_path).unwrap();
    crate::storage::set_restore_connections(&settings, true).unwrap();
    editor.restore_connections = true;
    editor.queries.open_for_model(source(), 0);
    let second = editor.queries.open_for_model(source(), 0);
    editor.queries.tabs[0].sql = "SELECT 1".into();
    editor.queries.tabs[1].sql = "SELECT 2".into();
    editor.queries.tabs[1].output_height = 360.0;
    editor.queries.tabs[1].zoom_percent = 150;
    editor.queries.tabs[1].messages = true;
    editor.explorer.open = false;
    editor.explorer.width = 310.0;
    editor.active_tab = DesignTab::Query(second);
    editor.save_workspace().unwrap();
    let contents = std::fs::read_to_string(&settings).unwrap();
    assert!(contents.contains("SELECT 2"));
    assert!(!contents.contains("password"));
    let mut restored = Editor::new(Ok(settings.clone()));
    assert!(restored.restore_connections && restored.restore_pending);
    assert_eq!(restored.queries.tabs.len(), 2);
    assert_eq!(restored.queries.tabs[0].sql, "SELECT 1");
    assert_eq!(restored.queries.tabs[1].sql, "SELECT 2");
    assert_eq!(restored.queries.tabs[1].output_height, 360.0);
    assert_eq!(restored.queries.tabs[1].zoom_percent, 150);
    assert!(restored.queries.tabs[1].messages);
    assert!(!restored.explorer.open);
    assert_eq!(restored.explorer.width, 310.0);
    assert!(restored.active_tab == DesignTab::Query(restored.queries.tabs[1].id));
    assert!(
        restored
            .queries
            .tabs
            .iter()
            .all(|tab| tab.reconnect_pending && tab.session.sender.is_none())
    );
    let id = restored.queries.tabs[1].id;
    let ctx = egui::Context::default();
    for _ in 0..3 {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                ..Default::default()
            },
            |root| restored.show_query(root, id),
        );
    }

    assert!((restored.queries.tabs[1].output_height - 360.0).abs() < 2.0);
    crate::storage::set_restore_connections(&settings, false).unwrap();
    let disabled = Editor::new(Ok(settings));
    assert!(disabled.queries.tabs.is_empty());
    assert!(!disabled.restore_connections);
}

#[test]
fn query_session_keeps_each_actual_database_source() {
    let mut queries = QueryState::default();
    let uat = source();
    let mut prod = uat.clone();
    if let DatabaseSource::SqlServer {
        profile_name, host, ..
    } = &mut prod
    {
        *profile_name = "production".into();
        *host = "prod.example".into();
    }
    queries.open_for_model(uat.clone(), 0);
    let second = queries.open_for_model(prod.clone(), 0);
    queries.tabs[0].sql = "SELECT 1".into();
    queries.tabs[1].sql = "SELECT 2".into();
    let saved = queries.snapshot("diagram.json".into(), DesignTab::Query(second));
    let encoded = serde_json::to_string(&saved).unwrap();
    let mut restored = QueryState::default();
    let selected = restored.restore(serde_json::from_str(&encoded).unwrap());
    assert_eq!(restored.tabs[0].source, Some(uat));
    assert_eq!(restored.tabs[1].source, Some(prod));
    assert_eq!(restored.tabs[0].sql, "SELECT 1");
    assert_eq!(restored.tabs[1].sql, "SELECT 2");
    assert_eq!(selected, Some(restored.tabs[1].id));
}

#[test]
fn workspace_layout_restores_without_enabling_query_text_restoration() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let mut editor = Editor::new(Ok(settings.clone()));
    editor.active_tab = DesignTab::Grid;
    editor.explorer.open = false;
    editor.queries.open(source());
    editor.queries.tabs[0].sql = "not opted in".into();
    struct AppStorage;
    impl eframe::Storage for AppStorage {
        fn get_string(&self, _key: &str) -> Option<String> {
            None
        }
        fn set_string(&mut self, _key: &str, _value: String) {}
        fn remove_string(&mut self, _key: &str) {}
        fn flush(&mut self) {}
    }
    eframe::App::save(&mut editor, &mut AppStorage);
    let restored = Editor::new(Ok(settings.clone()));
    assert!(restored.error.is_none(), "{:?}", restored.error);
    assert!(!restored.explorer.open);
    assert!(restored.active_tab == DesignTab::Grid);
    assert!(restored.queries.tabs.is_empty());
    assert!(
        !std::fs::read_to_string(settings)
            .unwrap()
            .contains("not opted in")
    );
}

#[test]
fn workspace_changes_persist_without_exit_or_autosave() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let diagram = dir.path().join("diagram.json");
    let mut editor = Editor::new(Ok(settings.clone()));
    editor.save_diagram(&diagram).unwrap();
    crate::storage::set_restore_connections(&settings, true).unwrap();
    editor.restore_connections = true;
    editor.save_workspace_if_changed().unwrap();

    let id = editor.queries.open_for_model(source(), 0);
    editor.active_tab = DesignTab::Query(id);
    editor.save_workspace_if_changed().unwrap();
    let restored = Editor::new(Ok(settings.clone()));
    assert_eq!(restored.queries.tabs.len(), 1);
    assert!(restored.active_tab == DesignTab::Query(restored.queries.tabs[0].id));

    editor.explorer.open = false;
    editor.queries.tabs[0].output_height = 350.0;
    editor.queries.tabs[0].sql = "SELECT 123".into();
    editor.save_workspace_if_changed().unwrap();
    let restored = Editor::new(Ok(settings.clone()));
    assert!(!restored.explorer.open);
    assert_eq!(restored.queries.tabs[0].output_height, 350.0);
    assert_eq!(restored.queries.tabs[0].sql, "SELECT 123");

    editor.queries.clear();
    editor.active_tab = DesignTab::Columnar;
    editor.save_workspace_if_changed().unwrap();
    let restored = Editor::new(Ok(settings.clone()));
    assert!(restored.queries.tabs.is_empty());
    assert!(restored.active_tab == DesignTab::Columnar);

    std::fs::write(&settings, "invalid").unwrap();
    editor.save_workspace_if_changed().unwrap();
    editor.explorer.open = true;
    assert!(editor.save_workspace_if_changed().is_err());
    assert_eq!(std::fs::read_to_string(settings).unwrap(), "invalid");
}

#[test]
fn connection_events_are_polled_before_query_results() {
    let mut state = QueryState::default();
    state.open(source());
    let (sender, receiver) = mpsc::channel();
    state.tabs[0].session.receiver = Some(receiver);
    state.tabs[0].session.running = true;
    state.tabs[0].session.connecting = true;
    sender.send(SessionEvent::Connected).unwrap();
    sender
        .send(SessionEvent::Result(QueryResult {
            message: "done".into(),
            ..Default::default()
        }))
        .unwrap();
    state.poll();
    assert!(!state.tabs[0].session.connecting);
    assert!(!state.tabs[0].session.running);
    assert_eq!(state.tabs[0].session.result.as_ref().unwrap().message, "done");
}

#[test]
#[cfg(windows)]
fn restored_query_starts_connection_without_sending_sql() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        drop(socket);
    });
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let mut source = source();
    if let DatabaseSource::SqlServer {
        host,
        port: target_port,
        ..
    } = &mut source
    {
        *host = "127.0.0.1".into();
        *target_port = port.to_string();
    }
    editor.queries.open_for_model(source, 0);
    editor.queries.tabs[0].sql = "DELETE FROM example".into();
    editor.queries.tabs[0].reconnect_pending = true;
    editor.reconnect_restored_queries(&egui::Context::default());
    assert!(editor.queries.tabs[0].session.connecting);
    assert!(!editor.queries.tabs[0].session.running);
    assert_eq!(editor.queries.tabs[0].sql, "DELETE FROM example");
    server.join().unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while editor.queries.tabs[0].session.connecting {
        assert!(std::time::Instant::now() < deadline);
        editor.queries.poll();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(editor.queries.tabs[0].session.result.as_ref().unwrap().failed);
}

#[test]
fn tabs_keep_independent_text_and_poll_all_sessions() {
    let mut state = QueryState::default();
    let first = state.open(source());
    let second = state.open(source());
    assert_ne!(first, second);
    state.tabs[0].sql = "SELECT 1".into();
    state.tabs[1].sql = "SELECT 2".into();
    let (tx, rx) = mpsc::channel();
    state.tabs[0].session.receiver = Some(rx);
    state.tabs[0].session.running = true;
    tx.send(SessionEvent::Result(QueryResult {
        message: "Query failed: test".into(),
        failed: true,
        ..Default::default()
    }))
    .unwrap();
    state.poll();
    assert!(!state.is_running());
    assert!(state.tabs[0].messages);
    assert_eq!(
        state.tabs[0].session.result.as_ref().unwrap().message,
        "Query failed: test"
    );
    assert_eq!(state.tabs[1].sql, "SELECT 2");
    assert!(state.has_work());
}

#[test]
fn disconnected_session_reports_unknown_outcome() {
    let mut state = QueryState::default();
    state.open(source());
    let (tx, rx) = mpsc::channel();
    state.tabs[0].session.receiver = Some(rx);
    state.tabs[0].session.running = true;
    drop(tx);
    state.poll();
    assert!(!state.is_running());
    assert!(
        state.tabs[0]
            .session
            .result
            .as_ref()
            .unwrap()
            .message
            .contains("outcome may be unknown")
    );
}

#[test]
fn connection_failure_is_reported_by_worker() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        drop(socket);
    });
    let mut profile = crate::vault::Profile::default();
    profile.host = "127.0.0.1".into();
    profile.port = port.to_string();
    profile.database = "example".into();
    profile.username = "test".into();
    profile.password = "not-a-real-password".into();
    profile.windows_auth = false;
    let (sender, receiver) = spawn_session(profile, egui::Context::default());
    sender.send("SELECT 1".into()).unwrap();
    let event = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .unwrap();
    let SessionEvent::Result(result) = event else {
        panic!("connection should fail");
    };
    assert!(result.failed);
    assert!(result.message.starts_with("Could not connect:"));
    server.join().unwrap();
}

#[test]
fn running_query_prevents_diagram_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("diagram.json");
    crate::storage::save_diagram(&path, &Diagram::new()).unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.queries.open(source());
    let (_tx, rx) = mpsc::channel();
    editor.queries.tabs[0].session.receiver = Some(rx);
    editor.queries.tabs[0].session.running = true;
    assert!(
        editor
            .open_diagram(&path)
            .unwrap_err()
            .contains("running SQL")
    );
    assert_eq!(editor.queries.tabs.len(), 1);
}

#[test]
fn closing_query_preserves_other_tab_and_blocks_running_queries() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let first = editor.queries.open(source());
    let second = editor.queries.open(source());
    editor.active_tab = DesignTab::Query(second);
    editor.close_query(first);
    assert!(editor.active_tab == DesignTab::Query(second));
    assert_eq!(editor.queries.tabs.len(), 1);
    editor.queries.tabs[0].session.running = true;
    editor.close_query(second);
    assert_eq!(editor.queries.tabs.len(), 1);
    assert!(editor.error.as_ref().unwrap().contains("running query"));
}

#[test]
fn query_close_confirmation_and_fallback_never_reopen_closed_designs() {
    let mut editor = Editor::new(Err("no settings".into()));
    editor.open_design_tabs = [false; 3];
    let first = editor.queries.open(source());
    let second = editor.queries.open(source());
    editor.active_tab = DesignTab::Query(first);
    editor.queries.tabs[0].sql = "BEGIN TRANSACTION; SELECT 1".into();
    editor.close_query_with_confirmation(first, |warning| {
        assert!(warning.contains("SQL text"));
        assert!(!warning.contains("transaction"));
        false
    });
    assert_eq!(editor.active_tab, DesignTab::Query(first));
    assert_eq!(editor.queries.tabs[0].sql, "BEGIN TRANSACTION; SELECT 1");
    editor.close_query_with_confirmation(first, |_| true);
    assert_eq!(editor.active_tab, DesignTab::Query(second));
    let (sender, receiver) = mpsc::channel();
    editor.queries.tabs[0].session.sender = Some(sender);
    editor.queries.tabs[0].session.result = Some(QueryResult {
        transaction_open: Some(true),
        ..Default::default()
    });
    editor.close_query_with_confirmation(second, |warning| {
        assert!(warning.contains("open transaction"));
        assert!(!warning.contains("SQL text"));
        false
    });
    assert_eq!(editor.queries.tabs.len(), 1);
    editor.queries.tabs[0].session.running = true;
    editor.close_query_with_confirmation(second, |_| panic!("running queries cannot be confirmed"));
    assert_eq!(editor.queries.tabs.len(), 1);
    editor.queries.tabs[0].session.running = false;
    editor.close_query_with_confirmation(second, |_| true);
    assert!(
        receiver.recv().is_err(),
        "closing drops the connection sender"
    );
    assert_eq!(editor.active_tab, DesignTab::None);
    assert_eq!(editor.open_design_tabs, [false; 3]);
}

#[test]
fn closing_query_only_warns_for_actual_work_or_unknown_transaction_state() {
    let mut editor = Editor::new(Err("no settings".into()));
    let id = editor.queries.open(source());
    let (sender, _receiver) = mpsc::channel();
    editor.queries.tabs[0].session.sender = Some(sender);
    editor.queries.tabs[0].sql = "SELECT 1".into();
    editor.close_query_with_confirmation(id, |warning| {
        assert!(warning.contains("SQL text"));
        assert!(!warning.contains("transaction"));
        false
    });
    editor.queries.tabs[0].session.result = Some(QueryResult {
        transaction_check_error: Some("check failed".into()),
        ..Default::default()
    });
    editor.close_query_with_confirmation(id, |warning| {
        assert!(warning.contains("SQL text"));
        assert!(warning.contains("transaction state is unknown"));
        false
    });
    editor.queries.tabs[0].session.result = Some(QueryResult {
        transaction_open: Some(false),
        ..Default::default()
    });
    editor.queries.tabs[0].sql.clear();
    editor.close_query_with_confirmation(id, |_| panic!("idle connection is safe"));
    assert!(editor.queries.tabs.is_empty());
}

#[test]
fn generic_backend_session_tracks_execution_and_closes_when_dropped() {
    use er_diagrams::test_support::editor::query_backend::QueryBackend;
    use er_diagrams::test_support::editor::query_session::{ConnectionState, QuerySession, TransactionState};
    struct Backend(mpsc::Sender<String>);
    impl QueryBackend for Backend {
        fn connect(&mut self) -> Result<(), String> {
            self.0.send("connected".into()).unwrap();
            Ok(())
        }
        fn execute(&mut self, sql: &str) -> QueryResult {
            self.0.send(sql.into()).unwrap();
            QueryResult {
                transaction_open: Some(true),
                ..Default::default()
            }
        }
        fn close(&mut self) {}
    }
    impl Drop for Backend {
        fn drop(&mut self) {
            let _ = self.0.send("closed".into());
        }
    }
    let (events, received) = mpsc::channel();
    let mut session = QuerySession::default();
    session.start(Box::new(Backend(events)), egui::Context::default()).unwrap();
    assert_eq!(received.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), "connected");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while session.connection_state() == ConnectionState::Connecting {
        assert!(std::time::Instant::now() < deadline);
        session.poll();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(session.connection_state(), ConnectionState::Ready);
    assert_eq!(session.transaction_state(), TransactionState::None);
    session.execute("BEGIN".into()).unwrap();
    assert_eq!(session.connection_state(), ConnectionState::Executing);
    assert!(session.execute("SELECT 1".into()).is_err());
    assert_eq!(received.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), "BEGIN");
    while session.connection_state() == ConnectionState::Executing {
        assert!(std::time::Instant::now() < deadline);
        session.poll();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(session.transaction_state(), TransactionState::Open);
    drop(session);
    assert_eq!(received.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), "closed");
}

#[test]
fn unknown_transaction_state_is_consistent_across_close_exit_and_replacement() {
    let mut state = QueryState::default();
    state.open(source());
    let (sender, _receiver) = mpsc::channel();
    state.tabs[0].session.sender = Some(sender);
    state.tabs[0].session.result = Some(QueryResult {
        transaction_check_error: Some("check failed".into()),
        ..Default::default()
    });
    assert!(state.tabs[0].close_warning().unwrap().contains("unknown"));
    assert!(state.exit_warning().unwrap().contains("unknown"));
    assert!(state.replacement_warning(false).unwrap().contains("unknown"));
}

#[test]
fn cells_are_truncated_at_utf8_boundaries() {
    let value = "é".repeat(MAX_CELL_BYTES);
    let truncated = truncate_cell(&value);
    assert!(truncated.len() <= MAX_CELL_BYTES);
    assert!(truncated.ends_with(" [truncated]"));
    assert_eq!(truncate_cell("small"), "small");
}

#[test]
fn result_budget_enforces_row_and_byte_limits() {
    let mut budget = ResultBudget::default();
    assert!(budget.reserve(MAX_RESULT_BYTES - 1, false));
    assert!(!budget.reserve(2, true));
    assert_eq!(budget.rows, 0);
    assert!(budget.reserve(1, true));
    assert!(!budget.reserve(1, true));
    let mut rows = ResultBudget::default();
    for _ in 0..MAX_ROWS {
        assert!(rows.reserve(1, true));
    }
    assert!(!rows.reserve(0, true));
}

#[test]
fn creation_script_tab_has_no_header_and_selects_and_copies_with_keyboard() {
    let mut editor = Editor::new(Err("no settings".into()));
    let sql = "CREATE TABLE [Example] ([id] int NOT NULL);\nCREATE TABLE [Other] ([id] int NULL);";
    let id = editor.queries.open_creation_text(
        0,
        "Example: SQL Server creation".into(),
        sql.into(),
        crate::diagram::models::Dbms::SqlServer,
        None,
        crate::diagram::models::Schema {
            tables: vec![],
            relationships: vec![],
            procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
            refresh_baseline: None,
            island_names: vec![],
        },
    );
    editor.active_tab = DesignTab::Query(id);
    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
    let frame = |editor: &mut Editor, events: Vec<egui::Event>| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput { screen_rect: Some(screen), events, ..Default::default() },
            |root| editor.show_query(root, id),
        )
    };
    fn texts(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Text(text) => out.push((text.galley.text().to_owned(), Rect::from_min_size(text.pos, text.galley.size()))),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, out)),
            _ => {}
        }
    }
    let output = frame(&mut editor, vec![]);
    let mut labels = Vec::new();
    output.shapes.iter().for_each(|shape| texts(&shape.shape, &mut labels));
    assert!(!labels.iter().any(|(text, _)| text.contains("creation script") || text.contains("Not connected")
        || text == "Copy" || text == "Save as..."), "no header bar: {labels:?}");
    let zoom = labels.iter().find(|(text, _)| text == "100 %").expect("zoom in status bar").1;
    assert!(zoom.top() > screen.height() * 0.9, "zoom sits at the bottom: {zoom:?}");
    let code = labels.iter().find(|(text, _)| text == sql).expect("script text").1;
    let pointer = |pressed| egui::Event::PointerButton {
        pos: code.center(),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![egui::Event::PointerMoved(code.center()), pointer(true)]);
    frame(&mut editor, vec![pointer(false)]);
    frame(&mut editor, vec![egui::Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    }]);
    let output = frame(&mut editor, vec![egui::Event::Copy]);
    assert!(output.platform_output.commands.iter().any(|command|
        matches!(command, egui::OutputCommand::CopyText(text) if text == sql)), "Ctrl+A, Ctrl+C copies the whole script");
}

#[test]
fn saved_script_names_are_file_safe() {
    assert_eq!(crate::editor::query::script_file_name("Example: SQL Server creation"), "Example_ SQL Server creation.sql");
    assert_eq!(crate::editor::query::script_file_name("dbo.Proc (actual database)"), "dbo.Proc (actual database).sql");
}

#[test]
fn query_tabs_are_provided_by_the_registry() {
    let file = er_diagrams::test_support::diagram::models::DatabaseSource::Sqlite { path: "missing.db".into() };
    let pg = crate::system(er_diagrams::test_support::diagram::models::Dbms::PostgreSql);
    assert!(pg.capabilities().query_tabs);
    assert!(pg.query_backend(&file, Some(Default::default())).is_some());
    assert!(pg.query_backend(&file, None).is_none(), "server systems need a profile");
    let sqlite = crate::system(er_diagrams::test_support::diagram::models::Dbms::Sqlite);
    assert!(sqlite.capabilities().query_tabs);
    assert!(sqlite.query_backend(&file, None).is_some(), "SQLite queries the file directly");
}

#[test]
fn postgres_completion_messages_report_rows_and_rollback() {
    let time = chrono::DateTime::<chrono::Utc>::from_timestamp(0, 0).unwrap();
    let (message, failed) = postgres_completion_message(Ok(()), true, 3, None, time);
    assert!(!failed);
    assert!(message.starts_with("(3 rows returned)"));
    let (message, _) = postgres_completion_message(Ok(()), false, 0, Some(2), time);
    assert!(message.starts_with("(2 rows affected)\nCommands completed successfully."));
    let (message, _) = postgres_completion_message(Ok(()), false, 0, None, time);
    assert!(message.starts_with("Commands completed successfully."));
    let (message, failed) = postgres_completion_message(Err("boom (42601)".into()), false, 0, None, time);
    assert!(failed);
    assert!(message.contains("rolled back by PostgreSQL"));
}
