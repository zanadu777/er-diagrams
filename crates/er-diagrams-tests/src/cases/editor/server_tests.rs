use super::*;

#[test]
fn clickhouse_transport_rejects_ambiguous_tls_and_invalid_connection_details() {
    use er_diagrams::test_support::dbms::clickhouse::transport;
    use crate::diagram::models::PgSslMode;
    let mut profile = Profile::default();
    profile.host = "example.test".into();
    profile.username = "user".into();
    profile.port = "8123".into();
    assert!(transport::execute_for_test(&profile, "SELECT 1").err().unwrap().contains("automatic TLS downgrade"));
    profile.ssl_mode = PgSslMode::Disable;
    profile.host = "example.test/path".into();
    assert!(transport::execute_for_test(&profile, "SELECT 1").err().unwrap().contains("hostname"));
    profile.host = "example.test".into();
    profile.port = "0".into();
    assert!(transport::execute_for_test(&profile, "SELECT 1").err().unwrap().contains("valid TCP port"));
}

#[test]
fn connection_toml_round_trip_preserves_authentication_and_passwords() {
    use er_diagrams::test_support::editor::connection_file;
    use crate::diagram::models::{Dbms, PgSslMode};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("servers.toml");
    let mut integrated = Profile::default();
    integrated.name = "Windows login".into();
    integrated.host = "host".into();
    let mut postgres = Profile::default();
    postgres.dbms = Dbms::PostgreSql;
    postgres.name = "Asgard".into();
    postgres.host = "example".into();
    postgres.port = "5432".into();
    postgres.windows_auth = false;
    postgres.username = "user".into();
    postgres.password = "a'\"\\\ncomplex password".into();
    postgres.ssl_mode = PgSslMode::Require;
    postgres.ca_file = "C:\\certs\\ca.pem".into();
    let mut mysql = postgres.clone();
    mysql.dbms = Dbms::MySql;
    mysql.port = "3306".into();
    mysql.password.clear();
    let mut maria = mysql.clone();
    maria.dbms = Dbms::MariaDb;
    maria.port = "3307".into();
    let mut firebird = Profile::default();
    firebird.dbms = Dbms::Firebird;
    firebird.name = "Firebird".into();
    firebird.host = "host".into();
    firebird.port = "3050".into();
    firebird.database = "C:\\data\\example.fdb".into();
    firebird.windows_auth = false;
    firebird.username = "user".into();
    firebird.password = "secret".into();
    let profiles = [integrated, postgres, mysql, maria, firebird];
    connection_file::export(&profiles, &path).unwrap();
    let contents = std::fs::read_to_string(&path).unwrap();
    assert!(contents.contains("plaintext passwords"));
    let restored = connection_file::parse(&contents).unwrap();
    assert_eq!(restored.len(), profiles.len());
    for (a, b) in profiles.iter().zip(&restored) {
        assert!(connection_file::same_profile(a, b));
    }
    let duplicate = format!("{contents}\n[[server]]\nname = 'asgard'\ntype = 'MySQL'\nhost = 'host'\nport = 3306\nauthentication = 'password'\nusername = 'u'\npassword = 'secret'\n");
    assert!(connection_file::parse(&duplicate).err().unwrap().contains("Duplicate"));
    let malformed = "[[server]]\npassword = 'secret-password'\ninvalid";
    assert!(!connection_file::parse(malformed).err().unwrap().contains("secret-password"));
    let missing = "[[server]]\nname='x'\ntype='MySQL'\nhost='x'\nport=3306\nauthentication='password'\nusername='u'\n";
    assert!(connection_file::parse(missing).err().unwrap().contains("Password is required"));
    let firebird_tls = "[[server]]\nname='x'\ntype='Firebird'\nhost='x'\nport=3050\nauthentication='password'\nusername='u'\npassword='x'\ndatabase='db'\nssl_mode='require'\n";
    assert!(connection_file::parse(firebird_tls).err().unwrap().contains("does not use TLS"));
}

#[test]
fn connection_import_preserves_old_databases_and_handles_failures() {
    use er_diagrams::test_support::editor::connection_file;
    let mut old = Profile::default();
    old.name = "Example".into();
    old.host = "old".into();
    old.windows_auth = false;
    old.username = "user".into();
    old.password = "old-secret".into();
    old.database = "previous".into();
    old.databases.push("remembered".into());
    let identical = connection_file::prepare_import(vec![old.clone()], vec![old.clone()], |_| panic!("unchanged connection must not connect"));
    assert!(!identical.changed);
    let mut new = old.clone();
    new.host = "new".into();
    new.password = "new-secret".into();
    let rejected = connection_file::prepare_import(vec![old.clone()], vec![new.clone()], |profile| {
        Ok(if profile.host == "old" { vec!["a".into(), "b".into()] } else { vec!["a".into(), "c".into()] })
    });
    assert!(!rejected.changed);
    assert!(rejected.messages.join(" ").contains("b"));
    let failed = connection_file::prepare_import(vec![old.clone()], vec![new.clone()], |_| Err("new-secret failed".into()));
    assert!(!failed.changed);
    assert!(!failed.messages.join(" ").contains("new-secret"));
    let accepted = connection_file::prepare_import(vec![old.clone()], vec![new.clone()], |profile| {
        Ok(if profile.host == "old" { vec!["a".into()] } else { vec!["a".into(), "b".into()] })
    });
    assert!(accepted.changed);
    assert_eq!(accepted.updated[0].host, "new");
    assert_eq!(accepted.updated[0].databases, ["remembered", "previous"]);
    let recovery = connection_file::prepare_import(vec![old.clone()], vec![new.clone()], |profile| {
        if profile.host == "old" { Err("old-secret failed".into()) } else { Ok(vec![]) }
    });
    assert!(recovery.changed);
    assert!(!recovery.messages.join(" ").contains("old-secret"));
    assert!(recovery.messages.join(" ").contains("old connection failed"));
    let ambiguous = connection_file::prepare_import(vec![old.clone(), old.clone()], vec![new.clone()], |_| panic!("ambiguous"));
    assert!(!ambiguous.changed);
    let added = connection_file::prepare_import(vec![], vec![new], |_| panic!("new entries do not need a connection"));
    assert!(added.changed);
}

#[test]
fn connection_import_result_is_persisted_and_rejects_concurrent_changes() {
    use er_diagrams::test_support::editor::connection_file;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("credentials.vault");
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.explorer.sidebar_tab = crate::editor::explorer::SidebarTab::Servers;
    editor.server.initialized = true;
    let mut vault = Vault::create("test master password").unwrap();
    fill_profile(&mut editor.server);
    vault.profiles.push(editor.server.profile.clone());
    vault.save(&path).unwrap();
    editor.server.vault = Some(vault);
    let original = editor.server.vault.as_ref().unwrap().profiles.clone();
    let mut incoming = original[0].clone();
    incoming.password = "replacement".into();
    let plan = connection_file::prepare_import(original.clone(), vec![incoming.clone()], |_| Ok(vec!["db".into()]));
    let (tx, rx) = mpsc::channel();
    tx.send(plan).unwrap();
    editor.explorer.connection_import_worker = Some(rx);
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor| crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0))),
        ..Default::default()
    }, |root| editor.show_explorer(root));
    frame(&mut editor);
    assert_eq!(Vault::unlock(&path, Some("test master password")).unwrap().profiles[0].password, "replacement");
    assert!(editor.explorer.connection_import_report.as_ref().unwrap().join(" ").contains("updated"));
    editor.explorer.connection_import_report = None;
    let saved = editor.server.vault.as_ref().unwrap().profiles.clone();
    incoming.password = "later".into();
    let plan = connection_file::prepare_import(saved, vec![incoming], |_| Ok(vec!["db".into()]));
    editor.server.vault.as_mut().unwrap().profiles[0].password = "concurrent".into();
    let (tx, rx) = mpsc::channel();
    tx.send(plan).unwrap();
    editor.explorer.connection_import_worker = Some(rx);
    frame(&mut editor);
    assert_eq!(editor.server.vault.as_ref().unwrap().profiles[0].password, "concurrent");
    assert_eq!(Vault::unlock(&path, Some("test master password")).unwrap().profiles[0].password, "replacement");
    assert!(editor.explorer.connection_import_report.as_ref().unwrap().join(" ").contains("No changes were saved"));

    editor.explorer.connection_import_report = None;
    let saved = editor.server.vault.as_ref().unwrap().profiles.clone();
    let mut incoming = saved[0].clone();
    incoming.password = "unsaved".into();
    let plan = connection_file::prepare_import(saved, vec![incoming], |_| Ok(vec!["db".into()]));
    let invalid_parent = dir.path().join("not-a-directory");
    std::fs::write(&invalid_parent, "file").unwrap();
    editor.settings_path = Ok(invalid_parent.join("settings.json"));
    let (tx, rx) = mpsc::channel();
    tx.send(plan).unwrap();
    editor.explorer.connection_import_worker = Some(rx);
    frame(&mut editor);
    assert_eq!(editor.server.vault.as_ref().unwrap().profiles[0].password, "concurrent");
    assert_eq!(Vault::unlock(&path, Some("test master password")).unwrap().profiles[0].password, "replacement");
    assert!(editor.explorer.connection_import_report.as_ref().unwrap().join(" ").contains("No changes were saved"));
}

fn visible_text(shapes: &[egui::epaint::ClippedShape], label: &str) -> Option<Pos2> {
    fn find(shape: &egui::Shape, label: &str) -> Option<Pos2> {
        match shape {
            egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos + text.galley.size() / 2.0),
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, label)),
            _ => None,
        }
    }
    shapes.iter().find_map(|shape| find(&shape.shape, label).filter(|pos| shape.clip_rect.contains(*pos)))
}

fn password_eyes(shapes: &[egui::epaint::ClippedShape]) -> Vec<Pos2> {
    fn find(shape: &egui::Shape, clip: Rect, eyes: &mut Vec<Pos2>) {
        match shape {
            egui::Shape::Path(path) if path.points.len() == 9 && path.points.first() == path.points.last() => {
                let center = path.points[0] + Vec2::new(8.0, 0.0);
                if clip.contains(center) { eyes.push(center); }
            }
            egui::Shape::Vec(shapes) => for shape in shapes { find(shape, clip, eyes); },
            _ => {}
        }
    }
    let mut eyes = Vec::new();
    for shape in shapes { find(&shape.shape, shape.clip_rect, &mut eyes); }
    eyes.sort_by(|a, b| a.y.total_cmp(&b.y));
    eyes
}

#[test]
fn password_eyes_toggle_independently_and_reset_on_close() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.server.settings_open = true;
    editor.server.master.push_str("master-visible-test");
    editor.server.confirmation.push_str("confirm-visible-test");
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
        events, ..Default::default()
    }, |root| editor.show_server_windows(root.ctx()));
    let click = |editor: &mut Editor, pos| {
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(editor, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(editor, vec![button(false)]);
    };
    frame(&mut editor, vec![]);
    let output = frame(&mut editor, vec![]);
    let eyes = password_eyes(&output.shapes);
    assert_eq!(eyes.len(), 2);
    assert!(visible_text(&output.shapes, "master-visible-test").is_none());
    click(&mut editor, eyes[0]);
    let output = frame(&mut editor, vec![]);
    assert!(visible_text(&output.shapes, "master-visible-test").is_some());
    assert!(visible_text(&output.shapes, "confirm-visible-test").is_none());
    click(&mut editor, eyes[1]);
    assert!(visible_text(&frame(&mut editor, vec![]).shapes, "confirm-visible-test").is_some());
    editor.server.clear_vault_input();
    editor.server.master.push_str("master-visible-test");
    assert!(visible_text(&frame(&mut editor, vec![]).shapes, "master-visible-test").is_none());

    editor.server.settings_open = false;
    editor.server.connection_open = true;
    editor.server.vault = Some(Vault::create("test master password").unwrap());
    fill_profile(&mut editor.server);
    frame(&mut editor, vec![]);
    let output = frame(&mut editor, vec![]);
    let eyes = password_eyes(&output.shapes);
    assert_eq!(eyes.len(), 1);
    assert!(visible_text(&output.shapes, "test_password").is_none());
    click(&mut editor, eyes[0]);
    assert!(visible_text(&frame(&mut editor, vec![]).shapes, "test_password").is_some());
    editor.server.cancel_connection();
    editor.server.connection_open = true;
    fill_profile(&mut editor.server);
    assert!(visible_text(&frame(&mut editor, vec![]).shapes, "test_password").is_none());
}

#[test]
fn discovery_result_scrolls_into_view_and_reports_empty_and_failure() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.server.connection_open = true;
    editor.server.vault = Some(Vault::create("test master password").unwrap());
    fill_profile(&mut editor.server);
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor| crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
        ..Default::default()
    }, |root| editor.show_server_windows(root.ctx()));
    frame(&mut editor);
    let (sender, receiver) = mpsc::channel();
    sender.send(Ok(vec!["first_db".into(), "second_db".into()])).unwrap();
    editor.server.database_worker = Some(receiver);
    frame(&mut editor);
    let output = frame(&mut editor);
    assert!(visible_text(&output.shapes, "Found 2 databases. Choose one below.").is_some());
    assert!(visible_text(&output.shapes, "Choose database").is_some());

    let (sender, receiver) = mpsc::channel();
    sender.send(Ok(vec![])).unwrap();
    editor.server.database_worker = Some(receiver);
    frame(&mut editor);
    assert!(visible_text(&frame(&mut editor).shapes, "No databases are visible to this login.").is_some());

    let (sender, receiver) = mpsc::channel();
    sender.send(Err("host not found".into())).unwrap();
    editor.server.database_worker = Some(receiver);
    frame(&mut editor);
    assert!(editor.error.as_deref().unwrap().contains("host not found"));
    let output = frame(&mut editor);
    assert!(visible_text(&output.shapes, "Could not list databases: host not found. You can still enter a database name manually.").is_some());
}

#[test]
fn list_databases_button_runs_discovery_and_reports_connection_errors() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.server.connection_open = true;
    editor.server.vault = Some(Vault::create("test master password").unwrap());
    fill_profile(&mut editor.server);
    editor.server.profile.dbms = crate::diagram::models::Dbms::MySql;
    editor.server.profile.port = "invalid".into();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
        events, ..Default::default()
    }, |root| editor.show_server_windows(root.ctx()));
    frame(&mut editor, vec![]);
    let output = frame(&mut editor, vec![]);
    let pos = visible_text(&output.shapes, "List databases").unwrap();
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(true)]);
    frame(&mut editor, vec![button(false)]);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while editor.error.is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
        frame(&mut editor, vec![]);
    }
    assert!(editor.error.as_deref().is_some_and(|error| error.contains("valid TCP port")));
}

#[test]
fn server_tree_discovers_and_refreshes_instead_of_showing_remembered_databases() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.explorer.sidebar_tab = crate::editor::explorer::SidebarTab::Servers;
    fill_profile(&mut editor.server);
    editor.server.profile.port = "invalid".into();
    editor.server.profile.database = "remembered_only".into();
    let mut vault = Vault::create("test master password").unwrap();
    vault.profiles.push(editor.server.profile.clone());
    editor.server.vault = Some(vault);
    editor.server.initialized = true;
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0))),
        events, ..Default::default()
    }, |root| editor.show_explorer(root));
    frame(&mut editor, vec![]);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let output = loop {
        let output = frame(&mut editor, vec![]);
        if visible_text(&output.shapes, "Could not list databases: Enter a valid TCP port.").is_some() { break output; }
        assert!(std::time::Instant::now() < deadline, "discovery failure did not appear");
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    assert!(visible_text(&output.shapes, "remembered_only").is_none());
    assert!(visible_text(&output.shapes, "Retrying automatically...").is_some());
    editor.explorer.server_discovery.make_retry_due(0);
    frame(&mut editor, vec![]);
    assert_eq!(editor.explorer.server_discovery.retry_count(0), 1);
    let log = std::fs::read_to_string(dir.path().join("errors.jsonl")).unwrap();
    assert!(log.contains("server-database-discovery"));
    assert!(!log.contains("test_password"));
    let profile = editor.server.vault.as_ref().unwrap().profiles[0].clone();
    editor.explorer.server_discovery.set_result(0, &profile, Ok(vec!["accessible_now".into()]));
    let output = frame(&mut editor, vec![]);
    assert!(visible_text(&output.shapes, "accessible_now").is_some());
    let server = visible_text(&output.shapes, "Test server").unwrap();
    let button = |pressed| egui::Event::PointerButton {
        pos: server, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![egui::Event::PointerMoved(server), button(true)]);
    frame(&mut editor, vec![button(false)]);
    let output = frame(&mut editor, vec![]);
    let refresh = visible_text(&output.shapes, "Refresh databases").unwrap();
    let button = |pressed| egui::Event::PointerButton {
        pos: refresh, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![egui::Event::PointerMoved(refresh), button(true)]);
    frame(&mut editor, vec![button(false)]);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let output = frame(&mut editor, vec![]);
        assert!(visible_text(&output.shapes, "remembered_only").is_none());
        if visible_text(&output.shapes, "Could not list databases: Enter a valid TCP port.").is_some() { break; }
        assert!(std::time::Instant::now() < deadline, "refresh did not retry discovery");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    editor.explorer.server_discovery.set_result(0, &profile, Ok(vec!["accessible_now".into()]));
    let output = frame(&mut editor, vec![]);
    assert!(visible_text(&output.shapes, "accessible_now").is_some());
    editor.server.vault.as_mut().unwrap().profiles[0].password.push('x');
    let output = frame(&mut editor, vec![]);
    assert!(visible_text(&output.shapes, "accessible_now").is_none(), "credential changes must invalidate cached results");
    editor.server.vault = None;
    frame(&mut editor, vec![]);
    editor.server.vault = Some(Vault::create("test master password").unwrap());
    editor.server.vault.as_mut().unwrap().profiles.push(profile);
    let output = frame(&mut editor, vec![]);
    assert!(visible_text(&output.shapes, "accessible_now").is_none(), "locking must clear cached results");
}

#[test]
fn server_explorer_toggles_system_databases_without_rediscovery() {
    use crate::diagram::models::Dbms;
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.explorer.sidebar_tab = crate::editor::explorer::SidebarTab::Servers;
    editor.explorer.width = 500.0;
    let mut vault = Vault::create("test master password").unwrap();
    for (index, (dbms, system, user)) in [
        (Dbms::SqlServer, "master", "sql_app"),
        (Dbms::PostgreSql, "postgres", "pg_app"),
        (Dbms::MySql, "performance_schema", "mysql_app"),
        (Dbms::MariaDb, "information_schema", "maria_app"),
    ].into_iter().enumerate() {
        let mut profile = Profile::default();
        profile.dbms = dbms;
        profile.name = format!("Server {index}");
        editor.explorer.server_discovery.set_result(index, &profile, Ok(vec![system.into(), user.into()]));
        vault.profiles.push(profile);
    }
    editor.server.vault = Some(vault);
    editor.server.initialized = true;
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 1400.0))),
        events, ..Default::default()
    }, |root| editor.show_explorer(root));
    let click = |editor: &mut Editor, pos| {
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(editor, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(editor, vec![button(false)]);
    };
    frame(&mut editor, vec![]);
    let output = frame(&mut editor, vec![]);
    assert!(!editor.explorer.show_system_databases);
    for name in ["sql_app", "pg_app", "mysql_app", "maria_app"] {
        assert!(visible_text(&output.shapes, name).is_some(), "missing {name}");
    }
    for name in ["master", "postgres", "performance_schema", "information_schema"] {
        assert!(visible_text(&output.shapes, name).is_none(), "unexpected {name}");
    }
    click(&mut editor, visible_text(&output.shapes, "Show system databases").unwrap());
    let output = frame(&mut editor, vec![]);
    for name in ["master", "postgres", "performance_schema", "information_schema"] {
        assert!(visible_text(&output.shapes, name).is_some(), "missing {name}");
    }
    click(&mut editor, visible_text(&output.shapes, "master").unwrap());
    assert_eq!(editor.explorer.server_database_selection.as_ref().and_then(|source| source.database_name()), Some("master"));
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Show system databases").unwrap());
    let output = frame(&mut editor, vec![]);
    assert!(editor.explorer.server_database_selection.is_none());
    assert!(visible_text(&output.shapes, "master").is_none());
    assert!(visible_text(&output.shapes, "sql_app").is_some());

    let registry = crate::registry();
    for (dbms, names) in [
        (Dbms::SqlServer, &["master", "model", "msdb", "tempdb"][..]),
        (Dbms::PostgreSql, &["postgres", "template0", "template1"][..]),
        (Dbms::MySql, &["information_schema", "mysql", "performance_schema", "sys"][..]),
        (Dbms::MariaDb, &["information_schema", "mysql", "performance_schema", "sys"][..]),
    ] {
        for name in names { assert!(registry.get(dbms).is_system_database(name), "{dbms:?}: {name}"); }
        assert!(!registry.get(dbms).is_system_database("application"));
    }
}

#[test]
fn database_type_headers_show_icons_and_toggle_from_label() {
    use crate::diagram::models::Dbms;
    for dark in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.explorer.sidebar_tab = crate::editor::explorer::SidebarTab::Servers;
        editor.explorer.width = 400.0;
        let mut vault = Vault::create("test master password").unwrap();
        for (index, dbms) in [Dbms::SqlServer, Dbms::PostgreSql, Dbms::MySql, Dbms::MariaDb].into_iter().enumerate() {
            let mut profile = Profile::default();
            profile.dbms = dbms;
            profile.name = format!("Connection {index}");
            editor.explorer.server_discovery.set_result(index, &profile, Ok(vec![format!("database_{index}")]));
            vault.profiles.push(profile);
        }
        editor.server.vault = Some(vault);
        editor.server.initialized = true;
        let ctx = egui::Context::default();
        ctx.set_visuals(if dark { egui::Visuals::dark() } else { egui::Visuals::light() });
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 1000.0))),
            events, ..Default::default()
        }, |root| editor.show_explorer(root));
        frame(&mut editor, vec![]);
        let output = frame(&mut editor, vec![]);
        for label in ["SQL Server", "PostgreSQL", "MySQL", "MariaDB"] {
            let pos = visible_text(&output.shapes, label).expect(label);
            let shapes = output.shapes.iter().filter(|shape| {
                let center = shape.shape.visual_bounding_rect().center();
                !matches!(shape.shape, egui::Shape::Text(_)) && shape.clip_rect.contains(center)
                    && center.x < pos.x - 12.0 && center.x > pos.x - 100.0 && (center.y - pos.y).abs() < 9.0
            }).count();
            assert!(shapes >= 3, "missing icon for {label}");
        }
        let click = |editor: &mut Editor, pos| {
            let button = |pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            };
            frame(editor, vec![egui::Event::PointerMoved(pos), button(true)]);
            frame(editor, vec![button(false)]);
        };
        let label = visible_text(&output.shapes, "MySQL").unwrap();
        click(&mut editor, label);
        for _ in 0..10 { frame(&mut editor, vec![]); }
        assert!(visible_text(&frame(&mut editor, vec![]).shapes, "Connection 2").is_none());
        let output = frame(&mut editor, vec![]);
        let label = visible_text(&output.shapes, "MySQL").unwrap();
        let text_width = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "MySQL" => Some(text.galley.size().x),
            _ => None,
        }).unwrap();
        click(&mut editor, Pos2::new(label.x - text_width / 2.0 - 14.0, label.y));
        for _ in 0..10 { frame(&mut editor, vec![]); }
        assert!(visible_text(&frame(&mut editor, vec![]).shapes, "Connection 2").is_some());
    }
}

#[test]
fn server_context_menu_removes_only_the_selected_saved_connection() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("credentials.vault");
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.explorer.sidebar_tab = crate::editor::explorer::SidebarTab::Servers;
    fill_profile(&mut editor.server);
    let mut vault = Vault::create("test master password").unwrap();
    let mut first = editor.server.profile.clone();
    first.name = "First connection".into();
    let mut duplicate = first.clone();
    duplicate.name = "Second connection".into();
    duplicate.password = "different password".into();
    vault.profiles.push(first);
    vault.profiles.push(duplicate);
    vault.save(&path).unwrap();
    for (index, profile) in vault.profiles.iter().enumerate() {
        editor.explorer.server_discovery.set_result(index, profile, Ok(vec![format!("db{index}")]));
    }
    editor.server.vault = Some(vault);
    editor.server.initialized = true;
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0))),
        events, ..Default::default()
    }, |root| editor.show_explorer(root));
    let click = |editor: &mut Editor, pos, which| {
        let button = |pressed| egui::Event::PointerButton {
            pos, button: which, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(editor, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(editor, vec![button(false)]);
    };
    let open_removal = |editor: &mut Editor| {
        let output = frame(editor, vec![]);
        let server = visible_text(&output.shapes, "Second connection").unwrap();
        click(editor, server, egui::PointerButton::Secondary);
        let output = frame(editor, vec![]);
        let remove = visible_text(&output.shapes, "Remove server connection").unwrap();
        click(editor, remove, egui::PointerButton::Primary);
        frame(editor, vec![])
    };
    frame(&mut editor, vec![]);
    let output = open_removal(&mut editor);
    assert!(editor.explorer.has_pending_dialog());
    click(&mut editor, visible_text(&output.shapes, "Cancel").unwrap(), egui::PointerButton::Primary);
    assert_eq!(editor.server.vault.as_ref().unwrap().profiles.len(), 2);

    let output = open_removal(&mut editor);
    let invalid_parent = dir.path().join("not-a-directory");
    std::fs::write(&invalid_parent, "file").unwrap();
    editor.settings_path = Ok(invalid_parent.join("settings.json"));
    click(&mut editor, visible_text(&output.shapes, "Remove connection").unwrap(), egui::PointerButton::Primary);
    assert!(editor.error.is_some());
    assert_eq!(editor.server.vault.as_ref().unwrap().profiles.len(), 2);
    assert_eq!(Vault::unlock(&path, Some("test master password")).unwrap().profiles.len(), 2);

    editor.error = None;
    editor.settings_path = Ok(dir.path().join("settings.json"));
    let output = open_removal(&mut editor);
    click(&mut editor, visible_text(&output.shapes, "Remove connection").unwrap(), egui::PointerButton::Primary);
    let restored = Vault::unlock(&path, Some("test master password")).unwrap();
    assert_eq!(restored.profiles.len(), 1);
    assert_eq!(restored.profiles[0].name, "First connection");
    assert_eq!(restored.profiles[0].password, "test_password");
    let output = frame(&mut editor, vec![]);
    assert!(visible_text(&output.shapes, "Second connection").is_none());
    assert!(visible_text(&output.shapes, "First connection").is_some());
}

#[test]
fn bottom_server_tab_groups_saved_connections_and_selects_database() {
    assert_bottom_server_tab(false);
    assert_bottom_server_tab(true);
}

fn assert_bottom_server_tab(dark: bool) {
    fn position(shapes: &[egui::epaint::ClippedShape], label: &str) -> Option<Pos2> {
        fn find(shape: &egui::Shape, label: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos + text.galley.size() / 2.0),
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, label)),
                _ => None,
            }
        }
        shapes.iter().find_map(|shape| find(&shape.shape, label))
    }
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.explorer.width = 160.0;
    fill_profile(&mut editor.server);
    let mut vault = Vault::create("test master password").unwrap();
    let mut sql_server = editor.server.profile.clone();
    sql_server.port = "invalid".into();
    sql_server.databases.push("second_db".into());
    vault.profiles.push(sql_server);
    let mut postgres = Profile::default();
    postgres.dbms = crate::diagram::models::Dbms::PostgreSql;
    postgres.name = "Postgres server".into();
    postgres.database = "postgres_db".into();
    vault.profiles.push(postgres);
    editor.explorer.server_discovery.set_result(0, &vault.profiles[0], Ok(vec!["app".into(), "second_db".into(), "newly_discovered".into()]));
    editor.explorer.server_discovery.set_result(1, &vault.profiles[1], Ok(vec!["postgres_db".into()]));
    editor.server.vault = Some(vault);
    editor.server.initialized = true;
    let ctx = egui::Context::default();
    ctx.set_visuals(if dark { egui::Visuals::dark() } else { egui::Visuals::light() });
    let frame = |editor: &mut Editor, events| crate::editor::test_frame(
        &ctx, egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
            events, ..Default::default() }, |root| editor.show_explorer(root));
    let click = |editor: &mut Editor, pos| {
        let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed,
            modifiers: egui::Modifiers::NONE };
        frame(editor, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(editor, vec![button(false)])
    };
    frame(&mut editor, vec![]);
    let output = frame(&mut editor, vec![]);
    let models = position(&output.shapes, "Models").expect("models tab");
    let servers = position(&output.shapes, "Servers").expect("servers tab");
    let heading = position(&output.shapes, "Model explorer").expect("model explorer heading");
    assert!(servers.y > heading.y && models.y > heading.y);
    click(&mut editor, servers);
    let output = frame(&mut editor, vec![]);
    for label in ["Server explorer", "SQL Server", "PostgreSQL", "Test server", "Postgres server", "app", "second_db", "newly_discovered", "postgres_db"] {
        assert!(position(&output.shapes, label).is_some(), "missing {label}");
    }
    assert!(position(&output.shapes, "Open connection...").is_none());
    let database = position(&output.shapes, "second_db").unwrap();
    click(&mut editor, database);
    assert!(!editor.server.connection_open);
    assert!(editor.server.worker.is_none());
    assert_eq!(editor.explorer.server_database_selection.as_ref().and_then(|source| source.database_name()), Some("second_db"));
    let output = frame(&mut editor, vec![]);
    let other = position(&output.shapes, "app").unwrap();
    click(&mut editor, other);
    assert_eq!(editor.explorer.server_database_selection.as_ref().and_then(|source| source.database_name()), Some("app"));
    let button = |pressed| egui::Event::PointerButton { pos: database, button: egui::PointerButton::Secondary, pressed,
        modifiers: egui::Modifiers::NONE };
    frame(&mut editor, vec![egui::Event::PointerMoved(database), button(true)]);
    frame(&mut editor, vec![button(false)]);
    let output = frame(&mut editor, vec![]);
    assert_eq!(editor.explorer.server_database_selection.as_ref().and_then(|source| source.database_name()), Some("second_db"));
    click(&mut editor, position(&output.shapes, "Create diagram").expect("database context menu"));
    assert!(!editor.server.connection_open);
    assert_eq!(editor.server.worker_source.as_ref().and_then(|source| source.database_name()), Some("second_db"));
    assert!(editor.server.worker.is_some());
    assert!(position(&frame(&mut editor, vec![]).shapes, "Reading database for diagram...").is_some());
    let output = frame(&mut editor, vec![]);
    click(&mut editor, position(&output.shapes, "Models").unwrap());
    assert!(position(&frame(&mut editor, vec![]).shapes, "Model explorer").is_some());
}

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
fn one_saved_server_profile_authenticates_multiple_databases() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    fill_profile(&mut editor.server);
    let mut vault = Vault::create("test master password").unwrap();
    vault.profiles.push(editor.server.profile.clone());
    editor.server.vault = Some(vault);
    let mut second = editor.server.profile.clone();
    second.database = "other_db".into();
    let source = crate::diagram::models::DatabaseSource::from_profile(&second);
    let resolved = editor.explorer_connection(&source).unwrap();
    assert_eq!(resolved.database, "other_db");
    assert_eq!(resolved.password, "test_password");
    assert!(!serde_json::to_string(&source).unwrap().contains("test_password"));
}

#[test]
fn unnamed_source_does_not_silently_choose_ambiguous_server_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    fill_profile(&mut editor.server);
    let mut source_profile = editor.server.profile.clone();
    source_profile.name.clear();
    let source = crate::diagram::models::DatabaseSource::from_profile(&source_profile);
    let mut vault = Vault::create("test master password").unwrap();
    vault.profiles.push(editor.server.profile.clone());
    let mut other = editor.server.profile.clone();
    other.name = "Other credentials".into();
    vault.profiles.push(other);
    editor.server.vault = Some(vault);
    assert!(editor.explorer_connection(&source).err().unwrap().contains("Multiple saved"));
}

#[test]
fn saved_server_retains_multiple_database_names_without_duplicate_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vault");
    let mut state = ServerState::default();
    fill_profile(&mut state);
    state.vault = Some(Vault::create("test master password").unwrap());
    state.save_profile(&path).unwrap();
    state.profile.database = "other_db".into();
    state.save_profile(&path).unwrap();
    let restored = Vault::unlock(&path, Some("test master password")).unwrap();
    assert_eq!(restored.profiles.len(), 1);
    assert_eq!(restored.profiles[0].databases, ["app", "other_db"]);
    assert_eq!(restored.profiles[0].password, "test_password");
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.server.vault = Some(restored);
    let sources = editor.saved_database_sources().unwrap();
    assert_eq!(sources.len(), 2);
    assert!(sources.iter().any(|source| source.database_name() == Some("app")));
    assert!(sources.iter().any(|source| source.database_name() == Some("other_db")));
    for source in sources {
        assert_eq!(editor.explorer_connection(&source).unwrap().password, "test_password");
    }
}

#[test]
fn same_server_name_across_database_types_preserves_credentials_and_deletes_only_selected_type() {
    use crate::diagram::models::{DatabaseSource, Dbms};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("credentials.vault");
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.server.vault = Some(Vault::create("test master password").unwrap());
    editor.server.initialized = true;
    fill_profile(&mut editor.server);
    editor.server.profile.name = "Asgard".into();
    editor.server.profile.dbms = Dbms::MariaDb;
    editor.server.profile.port = "3307".into();
    editor.server.profile.password = "maria-password".into();
    editor.server.save_profile(&path).unwrap();
    let maria = DatabaseSource::from_profile(&editor.server.profile);
    editor.server.profile.name = " asGARD ".into();
    editor.server.profile.dbms = Dbms::PostgreSql;
    editor.server.profile.port = "5432".into();
    editor.server.profile.password = "postgres-password".into();
    editor.server.save_profile(&path).unwrap();
    let postgres = DatabaseSource::from_profile(&editor.server.profile);
    editor.server.vault = Some(Vault::unlock(&path, Some("test master password")).unwrap());
    assert_eq!(editor.server.vault.as_ref().unwrap().profiles.len(), 2);
    assert_eq!(editor.explorer_connection(&maria).unwrap().password, "maria-password");
    assert_eq!(editor.explorer_connection(&postgres).unwrap().password, "postgres-password");

    editor.explorer.sidebar_tab = crate::editor::explorer::SidebarTab::Servers;
    for (index, profile) in editor.server.vault.as_ref().unwrap().profiles.iter().enumerate() {
        editor.explorer.server_discovery.set_result(index, profile, Ok(vec![format!("visible_db_{index}")]));
    }
    let explorer_ctx = egui::Context::default();
    let explorer_frame = |editor: &mut Editor| crate::editor::test_frame(&explorer_ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0))),
        ..Default::default()
    }, |root| editor.show_explorer(root));
    explorer_frame(&mut editor);
    let output = explorer_frame(&mut editor);
    for label in ["MariaDB", "PostgreSQL", "visible_db_0", "visible_db_1"] {
        assert!(visible_text(&output.shapes, label).is_some(), "missing {label}");
    }

    editor.server.profile.password = "updated-postgres".into();
    editor.server.save_profile(&path).unwrap();
    assert_eq!(editor.server.vault.as_ref().unwrap().profiles.len(), 2);
    assert_eq!(editor.explorer_connection(&maria).unwrap().password, "maria-password");
    assert_eq!(editor.explorer_connection(&postgres).unwrap().password, "updated-postgres");

    editor.server.connection_open = true;
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
        events, ..Default::default()
    }, |root| editor.show_server_windows(root.ctx()));
    frame(&mut editor, vec![]);
    let output = frame(&mut editor, vec![]);
    let pos = visible_text(&output.shapes, "Delete saved connection").unwrap();
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(true)]);
    frame(&mut editor, vec![button(false)]);
    let restored = Vault::unlock(&path, Some("test master password")).unwrap();
    assert_eq!(restored.profiles.len(), 1);
    assert_eq!(restored.profiles[0].dbms, Dbms::MariaDb);
    assert_eq!(restored.profiles[0].password, "maria-password");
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
            case_sensitive_names: false,
            warnings: Vec::new(),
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
    let pos = text_position(&output.shapes, "Save server connection");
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
    let pos = text_position(&output.shapes, "Choose a server");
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
