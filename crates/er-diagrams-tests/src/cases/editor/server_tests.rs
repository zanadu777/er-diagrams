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
    let ctx = server_test_context();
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

fn server_test_context() -> egui::Context {
    let ctx = egui::Context::default();
    ::logical_grid::install_fonts(&ctx);
    ctx
}

fn mapping_trash(shapes: &[egui::epaint::ClippedShape], row_y: f32) -> Option<Pos2> {
    fn find(shape: &egui::Shape, row_y: f32) -> Option<Pos2> {
        match shape {
            egui::Shape::Path(path) if path.points.len() == 4 => {
                let center = path.points[0] + Vec2::new(4.0, 3.0);
                let expected = [
                    center + Vec2::new(-4.0, -3.0), center + Vec2::new(-3.0, 5.0),
                    center + Vec2::new(3.0, 5.0), center + Vec2::new(4.0, -3.0),
                ];
                ((center.y - row_y).abs() < 12.0 && path.points.iter().zip(expected).all(|(a, b)| a.distance(b) < 0.1))
                    .then_some(center)
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, row_y)),
            _ => None,
        }
    }
    shapes.iter().find_map(|shape| find(&shape.shape, row_y).filter(|pos| shape.clip_rect.contains(*pos)))
}

fn use_test_mapping(editor: &mut Editor) {
    editor.type_mapping_profiles.insert("Test mapping".into(), Default::default());
    editor.server.selected_mapping_profile = crate::storage::TypeMappingPreset::Custom("Test mapping".into());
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
fn settings_window_retains_vertical_resize() {
    use crate::editor::server::SettingsPage;
    for page in [SettingsPage::Appearance, SettingsPage::Credentials, SettingsPage::QueryEditor,
        SettingsPage::Dbms(crate::diagram::models::Dbms::SqlServer)] {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.server.settings_open = true;
        editor.server.settings_page = page;
        let ctx = server_test_context();
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
            events, ..Default::default()
        }, |root| editor.show_server_windows(root.ctx()));
        frame(&mut editor, vec![]);
        frame(&mut editor, vec![]);
        let rect = || ctx.memory(|memory| memory.area_rect(egui::Id::unique(Some("Settings"))).unwrap());
        let before = rect();
        let from = Pos2::new(before.center().x, before.bottom() - 1.0);
        let to = from + Vec2::new(0.0, 120.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(from), button(from, true)]);
        frame(&mut editor, vec![egui::Event::PointerMoved(to)]);
        frame(&mut editor, vec![button(to, false)]);
        let output = frame(&mut editor, vec![]);
        let after = rect();
        assert!(after.height() >= before.height() + 100.0,
            "settings height did not follow the drag: {before:?} -> {after:?}");
        if page == SettingsPage::Dbms(crate::diagram::models::Dbms::SqlServer) {
            assert!(visible_text(&output.shapes, "ROWVERSION").is_some());
        }
        let from = Pos2::new(after.center().x, after.bottom() - 1.0);
        let to = from - Vec2::new(0.0, 80.0);
        frame(&mut editor, vec![egui::Event::PointerMoved(from), button(from, true)]);
        frame(&mut editor, vec![egui::Event::PointerMoved(to)]);
        frame(&mut editor, vec![button(to, false)]);
        frame(&mut editor, vec![]);
        let shrunk = rect();
        assert!(shrunk.height() <= after.height() - 60.0);
        let from = Pos2::new(shrunk.right() - 1.0, shrunk.center().y);
        let to = from + Vec2::new(120.0, 0.0);
        frame(&mut editor, vec![egui::Event::PointerMoved(from), button(from, true)]);
        frame(&mut editor, vec![egui::Event::PointerMoved(to)]);
        frame(&mut editor, vec![button(to, false)]);
        frame(&mut editor, vec![]);
        assert!(rect().width() >= shrunk.width() + 100.0);
    }
}

#[test]
fn dbms_settings_save_mappings_for_generation() {
    use crate::diagram::models::Dbms;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut editor = Editor::new(Ok(path.clone()));
    use_test_mapping(&mut editor);
    editor.server.settings_open = true;
    editor.server.settings_page = crate::editor::server::SettingsPage::Dbms(Dbms::SqlServer);
    let ctx = server_test_context();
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
    assert!(visible_text(&output.shapes, "DBMS").is_some());
    let text = visible_text(&output.shapes, "nvarchar").unwrap();
    click(&mut editor, text);
    frame(&mut editor, vec![
        egui::Event::Key {
            key: egui::Key::A, physical_key: None, pressed: true, repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        },
        egui::Event::Text("varchar(max)".into()),
    ]);
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Save mappings").unwrap());
    assert!(editor.error.is_none(), "{:?}", editor.error);
    assert_eq!(crate::storage::read_settings(&path).unwrap().type_mapping_profiles["Test mapping"][&Dbms::SqlServer]["TEXT"], "varchar(max)");
    let mut reopened = Editor::new(Ok(path.clone()));
    reopened.diagram.add_table();
    reopened.diagram.tables[0].columns[0].data_type = "TEXT".into();
    reopened.diagram.tables[0].columns[0].length = Some(50);
    let schema = crate::diagram::models::Schema {
        tables: reopened.diagram.tables.clone(),
        relationships: vec![], procedures: vec![], functions: vec![], sequences: vec![],
        synonyms: vec![], catalog: Default::default(), views: vec![],
        refresh_baseline: None, island_names: vec![],
    };
    let generated = crate::physical_generation::generate_with_mappings(
        &schema, crate::system(Dbms::SqlServer), &reopened.type_mapping_profiles["Test mapping"],
    ).unwrap();
    assert_eq!(generated.tables[0].columns[0].data_type, "varchar(50)");
    let output = frame(&mut editor, vec![]);
    assert!(visible_text(&output.shapes, "Reset to automatic").is_none());
}

#[test]
fn sql_server_temporal_precision_is_editable_validated_and_persisted() {
    use crate::diagram::models::Dbms;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut editor = Editor::new(Ok(path.clone()));
    use_test_mapping(&mut editor);
    editor.server.settings_open = true;
    editor.server.settings_page = crate::editor::server::SettingsPage::Dbms(Dbms::SqlServer);
    let ctx = server_test_context();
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
    frame(&mut editor, vec![]);
    let rect = ctx.memory(|memory| memory.area_rect(egui::Id::unique(Some("Settings"))).unwrap());
    let from = Pos2::new(rect.right() - 1.0, rect.bottom() - 1.0);
    let to = from + Vec2::new(500.0, 300.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![egui::Event::PointerMoved(from), button(from, true)]);
    frame(&mut editor, vec![egui::Event::PointerMoved(to)]);
    frame(&mut editor, vec![button(to, false)]);
    let output = frame(&mut editor, vec![]);
    let precision = visible_text(&output.shapes, "Precision").unwrap();
    let datetime = visible_text(&output.shapes, "DATETIME").unwrap();
    assert!(visible_text(&output.shapes, "7").is_some());
    assert!(visible_text(&output.shapes, "53").is_some());
    let assert_borders = |output: &egui::FullOutput| {
        let size = visible_text(&output.shapes, "Size").unwrap().x;
        let precision = visible_text(&output.shapes, "Precision").unwrap().x;
        let scale = visible_text(&output.shapes, "Scale").unwrap().x;
        let text = visible_text(&output.shapes, "TEXT").unwrap().y;
        let decimal = visible_text(&output.shapes, "DECIMAL").unwrap().y;
        for pos in [Pos2::new(size, text), Pos2::new(precision, decimal), Pos2::new(scale, decimal)] {
            assert!(output.shapes.iter().any(|shape| matches!(
                &shape.shape, egui::Shape::Rect(rect)
                    if rect.rect.contains(pos) && shape.clip_rect.contains(pos)
                        && rect.stroke.width == 1.0 && rect.stroke.color.r() == rect.stroke.color.g()
                        && rect.stroke.color.g() == rect.stroke.color.b() && rect.stroke.color.a() > 0
            )), "missing parameter border at {pos:?}");
        }
    };
    assert_borders(&output);
    click(&mut editor, Pos2::new(precision.x, datetime.y));
    frame(&mut editor, vec![egui::Event::Text("8".into())]);
    assert_eq!(editor.server.mapping_drafts[&Dbms::SqlServer]["DATETIME"].precision, "8");
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Save mappings").unwrap());
    assert!(editor.error.as_deref().unwrap().contains("between 0 and 7"));
    editor.error = None;
    click(&mut editor, Pos2::new(precision.x, datetime.y));
    frame(&mut editor, vec![
        egui::Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND },
        egui::Event::Text("0".into()),
    ]);
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Save mappings").unwrap());
    assert!(editor.error.is_none(), "{:?}", editor.error);
    let saved = crate::storage::read_settings(&path).unwrap();
    assert_eq!(saved.type_mapping_profiles["Test mapping"][&Dbms::SqlServer]["DATETIME"], "datetime2(0)");
    let mut reopened = Editor::new(Ok(path.clone()));
    reopened.server.settings_open = true;
    reopened.server.settings_page = crate::editor::server::SettingsPage::Dbms(Dbms::SqlServer);
    reopened.server.selected_mapping_profile = crate::storage::TypeMappingPreset::Custom("Test mapping".into());
    frame(&mut reopened, vec![]);
    assert_eq!(reopened.server.mapping_drafts[&Dbms::SqlServer]["DATETIME"].native, "datetime2");
    assert_eq!(reopened.server.mapping_drafts[&Dbms::SqlServer]["DATETIME"].precision, "0");
    let mut builtin = Editor::new(Ok(path));
    builtin.server.settings_open = true;
    builtin.server.settings_page = crate::editor::server::SettingsPage::Dbms(Dbms::SqlServer);
    frame(&mut builtin, vec![]);
    let output = frame(&mut builtin, vec![]);
    assert_borders(&output);
}

#[test]
fn postgres_and_mysql_temporal_precision_is_editable_and_persisted() {
    use crate::diagram::models::Dbms;
    for (dbms, original, expected_base, expected) in [
        (Dbms::PostgreSql, "timestamp(4) with time zone", "timestamp with time zone", "timestamp(0) with time zone"),
        (Dbms::MySql, "DATETIME(4)", "DATETIME", "DATETIME(0)"),
        (Dbms::MariaDb, "DATETIME(4)", "DATETIME", "DATETIME(0)"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut editor = Editor::new(Ok(path.clone()));
        use_test_mapping(&mut editor);
        editor.type_mapping_profiles.get_mut("Test mapping").unwrap().insert(
            dbms, [("DATETIME".into(), original.into())].into_iter().collect(),
        );
        editor.server.settings_open = true;
        editor.server.settings_page = crate::editor::server::SettingsPage::Dbms(dbms);
        let ctx = server_test_context();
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
        frame(&mut editor, vec![]);
        let rect = ctx.memory(|memory| memory.area_rect(egui::Id::unique(Some("Settings"))).unwrap());
        let from = Pos2::new(rect.right() - 1.0, rect.bottom() - 1.0);
        let to = from + Vec2::new(500.0, 300.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(from), button(from, true)]);
        frame(&mut editor, vec![egui::Event::PointerMoved(to)]);
        frame(&mut editor, vec![button(to, false)]);
        let output = frame(&mut editor, vec![]);
        let precision = visible_text(&output.shapes, "Precision").unwrap();
        let datetime = visible_text(&output.shapes, "DATETIME").unwrap();
        let time = visible_text(&output.shapes, "TIME").unwrap();
        let time_precision = Pos2::new(precision.x, time.y);
        assert!(output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Rect(rect)
                if rect.rect.contains(time_precision) && rect.stroke.width == 1.0 && shape.clip_rect.contains(time_precision)
        )), "{dbms:?}: TIME precision field is missing");
        assert!(visible_text(&output.shapes, if dbms == Dbms::PostgreSql { "default" } else { "0" }).is_some());
        assert_eq!(editor.server.mapping_drafts[&dbms]["DATETIME"].native, expected_base);
        assert_eq!(editor.server.mapping_drafts[&dbms]["DATETIME"].precision, "4");
        click(&mut editor, Pos2::new(precision.x, datetime.y));
        frame(&mut editor, vec![
            egui::Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND },
            egui::Event::Text("7".into()),
        ]);
        let output = frame(&mut editor, vec![]);
        click(&mut editor, visible_text(&output.shapes, "Save mappings").unwrap());
        assert!(editor.error.as_deref().unwrap().contains("between 0 and 6"), "{dbms:?}");
        editor.error = None;
        click(&mut editor, Pos2::new(precision.x, datetime.y));
        frame(&mut editor, vec![
            egui::Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND },
            egui::Event::Text("0".into()),
        ]);
        let output = frame(&mut editor, vec![]);
        click(&mut editor, visible_text(&output.shapes, "Save mappings").unwrap());
        assert!(editor.error.is_none(), "{dbms:?}: {:?}", editor.error);
        assert_eq!(crate::storage::read_settings(&path).unwrap().type_mapping_profiles["Test mapping"][&dbms]["DATETIME"], expected);
        let reopened = Editor::new(Ok(path));
        assert_eq!(reopened.type_mapping_profiles["Test mapping"][&dbms]["DATETIME"], expected);
    }
}

#[test]
fn sql_server_builtin_mapping_presets_are_read_only() {
    use crate::diagram::models::Dbms;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut editor = Editor::new(Ok(path.clone()));
    editor.server.settings_open = true;
    editor.server.settings_page = crate::editor::server::SettingsPage::Dbms(Dbms::SqlServer);
    let ctx = server_test_context();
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
    assert!(visible_text(&output.shapes, "International").is_some());
    click(&mut editor, visible_text(&output.shapes, "International").unwrap());
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "US").unwrap());
    assert_eq!(editor.server.mapping_drafts[&Dbms::SqlServer]["TEXT"].declaration().unwrap(), "varchar(max)");

    let output = frame(&mut editor, vec![]);
    assert!(visible_text(&output.shapes, "varchar").is_some());
    assert!(visible_text(&output.shapes, "max").is_some());
    click(&mut editor, visible_text(&output.shapes, "varchar").unwrap());
    frame(&mut editor, vec![
        egui::Event::Key {
            key: egui::Key::A, physical_key: None, pressed: true, repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        },
        egui::Event::Text("char(10)".into()),
    ]);
    assert_eq!(editor.server.mapping_drafts[&Dbms::SqlServer]["TEXT"].declaration().unwrap(), "varchar(max)");
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Save mappings").unwrap());
    assert!(!path.exists());

    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "US").unwrap());
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "International").unwrap());
    let output = frame(&mut editor, vec![]);
    assert!(visible_text(&output.shapes, "nvarchar").is_some());
    assert_eq!(editor.server.mapping_drafts[&Dbms::SqlServer]["TEXT"].declaration().unwrap(), "nvarchar(max)");
}

#[test]
fn non_sql_server_builtin_presets_have_same_mappings() {
    use crate::diagram::models::Dbms;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut editor = Editor::new(Ok(path.clone()));
    editor.server.settings_open = true;
    editor.server.settings_page = crate::editor::server::SettingsPage::Dbms(Dbms::PostgreSql);
    let ctx = server_test_context();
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
    let initial_mappings = editor.server.mapping_drafts[&Dbms::PostgreSql].clone();
    click(&mut editor, visible_text(&output.shapes, "International").unwrap());
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "US").unwrap());
    let output = frame(&mut editor, vec![]);
    assert!(visible_text(&output.shapes, "US").is_some());
    assert_eq!(editor.server.mapping_drafts[&Dbms::PostgreSql], initial_mappings);
    assert!(!path.exists());
}

#[test]
fn custom_mapping_copies_and_edits_multiple_databases() {
    use crate::diagram::models::Dbms;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut editor = Editor::new(Ok(path.clone()));
    editor.server.settings_open = true;
    editor.server.settings_page = crate::editor::server::SettingsPage::Dbms(Dbms::SqlServer);
    let ctx = server_test_context();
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
    click(&mut editor, visible_text(&output.shapes, "International").unwrap());
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "US").unwrap());
    editor.server.new_mapping_profile_name = "My mapping".into();
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Create copy").unwrap());
    assert_eq!(editor.type_mapping_profiles["My mapping"][&Dbms::SqlServer]["TEXT"], "varchar(max)");

    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "max").unwrap());
    frame(&mut editor, vec![
        egui::Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND },
        egui::Event::Text("120".into()),
    ]);
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Save mappings").unwrap());
    assert!(editor.error.is_none(), "{:?}", editor.error);
    assert_eq!(crate::storage::read_settings(&path).unwrap().type_mapping_profiles["My mapping"][&Dbms::SqlServer]["TEXT"], "varchar(120)");
    let decimal = editor.server.mapping_drafts.get_mut(&Dbms::SqlServer).unwrap().get_mut("DECIMAL").unwrap();
    decimal.precision = "12".into();
    decimal.scale = "13".into();
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Save mappings").unwrap());
    assert!(editor.error.as_deref().unwrap().contains("Scale"));
    editor.error = None;
    editor.server.mapping_drafts.get_mut(&Dbms::SqlServer).unwrap().get_mut("DECIMAL").unwrap().scale = "4".into();
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Save mappings").unwrap());
    assert!(editor.error.is_none(), "{:?}", editor.error);
    assert_eq!(crate::storage::read_settings(&path).unwrap().type_mapping_profiles["My mapping"][&Dbms::SqlServer]["DECIMAL"], "decimal(12,4)");

    editor.server.settings_page = crate::editor::server::SettingsPage::Dbms(Dbms::PostgreSql);
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "integer").unwrap());
    frame(&mut editor, vec![
        egui::Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND },
        egui::Event::Text("bigint".into()),
    ]);
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Save mappings").unwrap());
    assert!(editor.error.is_none(), "{:?}", editor.error);
    editor.server.new_mapping_profile_name = "Second copy".into();
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Create copy").unwrap());
    let restored = crate::storage::read_settings(&path).unwrap();
    assert_eq!(restored.type_mapping_profiles["Second copy"][&Dbms::SqlServer]["TEXT"], "varchar(120)");
    assert_eq!(restored.type_mapping_profiles["Second copy"][&Dbms::PostgreSql]["INTEGER"], "bigint");
    assert_eq!(crate::storage::TypeMappingPreset::Us.mappings(&restored.type_mapping_profiles).unwrap()[&Dbms::SqlServer]["TEXT"], "varchar(max)");

    editor.server.new_mapping_profile_name = "us".into();
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Create copy").unwrap());
    assert!(editor.error.as_deref().unwrap().contains("already exists"));
    editor.error = None;
    let invalid_settings = dir.path().join("settings-directory");
    std::fs::create_dir(&invalid_settings).unwrap();
    editor.settings_path = Ok(invalid_settings);
    editor.server.new_mapping_profile_name = "Unsaved copy".into();
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Create copy").unwrap());
    assert!(editor.error.as_deref().unwrap().contains("Could not create type mapping"));
    assert!(!editor.type_mapping_profiles.contains_key("Unsaved copy"));
    assert_eq!(crate::storage::read_settings(&path).unwrap().type_mapping_profiles.len(), 2);
    editor.error = None;
    editor.server.new_mapping_profile_name = " my mapping ".into();
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Create copy").unwrap());
    assert!(editor.error.as_deref().unwrap().contains("already exists"));
}

#[test]
fn custom_mapping_delete_confirms_and_updates_active_selection() {
    use crate::diagram::models::Dbms;
    use crate::storage::TypeMappingPreset;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let name = "My mapping";
    let profile = TypeMappingPreset::Custom(name.into());
    crate::storage::save_type_mapping_profiles(&path, [(name.into(), Default::default())].into_iter().collect()).unwrap();
    crate::storage::save_physical_model_mapping_preset(&path, profile.clone()).unwrap();
    let mut editor = Editor::new(Ok(path.clone()));
    editor.server.settings_open = true;
    editor.server.settings_page = crate::editor::server::SettingsPage::Dbms(Dbms::SqlServer);
    editor.explorer.create_physical_models = Some(crate::editor::explorer::CreatePhysicalModels {
        use_size: true,
        databases: Default::default(), mapping_preset: profile.clone(), error: None,
    });
    let ctx = server_test_context();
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
    for label in ["Logical type", "Default native type"] {
        assert!(output.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label =>
                text.galley.job.sections[0].format.font_id.family == ::logical_grid::bold_font_family(),
            _ => false,
        }), "{label}");
    }
    assert!(visible_text(&output.shapes, "Reset to automatic").is_none());
    let row = visible_text(&output.shapes, "Defaults:").unwrap();
    let trash = mapping_trash(&output.shapes, row.y).expect("custom profile delete icon");
    click(&mut editor, trash);
    let output = frame(&mut editor, vec![]);
    assert!(visible_text(&output.shapes, "Delete type mapping 'My mapping'?").is_some());
    click(&mut editor, visible_text(&output.shapes, "Cancel").unwrap());
    assert!(editor.type_mapping_profiles.contains_key(name));

    frame(&mut editor, vec![]);
    click(&mut editor, trash);
    let invalid_settings = dir.path().join("settings-directory");
    std::fs::create_dir(&invalid_settings).unwrap();
    editor.settings_path = Ok(invalid_settings);
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Delete mapping").unwrap());
    assert!(editor.error.as_deref().unwrap().contains("Could not delete type mapping"));
    assert!(editor.type_mapping_profiles.contains_key(name));
    assert!(crate::storage::read_settings(&path).unwrap().type_mapping_profiles.contains_key(name));

    editor.error = None;
    editor.settings_path = Ok(path.clone());
    frame(&mut editor, vec![]);
    click(&mut editor, trash);
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Delete mapping").unwrap());
    assert!(!editor.type_mapping_profiles.contains_key(name));
    assert_eq!(editor.server.selected_mapping_profile, TypeMappingPreset::International);
    assert_eq!(editor.physical_model_mapping_preset, TypeMappingPreset::International);
    assert_eq!(editor.explorer.create_physical_models.as_ref().unwrap().mapping_preset, TypeMappingPreset::International);
    let settings = crate::storage::read_settings(&path).unwrap();
    assert!(!settings.type_mapping_profiles.contains_key(name));
    assert_eq!(settings.physical_model_mapping_preset, TypeMappingPreset::International);
    let output = frame(&mut editor, vec![]);
    let row = visible_text(&output.shapes, "Defaults:").unwrap();
    assert!(mapping_trash(&output.shapes, row.y).is_none());
    assert!(!editor.server.mapping_draft_cache.contains_key(&profile));
}

#[test]
fn database_settings_save_and_apply_only_to_new_models() {
    use crate::diagram::models::Dbms;
    for (dbms, field, key, value) in [
        (Dbms::PostgreSql, "Encoding", "encoding", "UTF8"),
        (Dbms::SqlServer, "Collation", "collation", "Latin1_General_100_CI_AS_SC_UTF8"),
        (Dbms::MySql, "Character set", "character_set", "utf8mb4"),
        (Dbms::MariaDb, "Character set", "character_set", "latin1"),
        (Dbms::Firebird, "Character set", "character_set", "UTF8"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut editor = Editor::new(Ok(path.clone()));
        editor.diagram.add_table();
        editor.create_physical_models_from_design(&[dbms]).unwrap();
        editor.server.settings_open = true;
        editor.server.settings_page = crate::editor::server::SettingsPage::Dbms(dbms);
        let ctx = server_test_context();
        ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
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
        click(&mut editor, visible_text(&output.shapes, "Database creation").unwrap());
        let output = frame(&mut editor, vec![]);
        let field_pos = visible_text(&output.shapes, field).unwrap();
        click(&mut editor, field_pos + Vec2::new(75.0, 0.0));
        frame(&mut editor, vec![egui::Event::Text(value.into())]);
        assert_eq!(editor.server.creation_drafts[&dbms][key], value);
        let output = frame(&mut editor, vec![]);
        click(&mut editor, visible_text(&output.shapes, "Save database settings").unwrap());
        assert!(editor.error.is_none(), "{:?}", editor.error);
        assert_eq!(crate::storage::read_settings(&path).unwrap().dbms_creation_options[&dbms][key], value);
        assert!(editor.diagram.models[0].physical_models[0].database_creation.as_ref().unwrap().is_empty());
        let mut reopened = Editor::new(Ok(path));
        reopened.diagram.add_table();
        reopened.create_physical_models_from_design(&[dbms]).unwrap();
        assert_eq!(reopened.diagram.models[0].physical_models[0].database_creation.as_ref().unwrap()[key], value);
    }
}

#[test]
fn postgres_database_settings_preserve_multiline_icu_rules() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut editor = Editor::new(Ok(path.clone()));
    let dbms = crate::diagram::models::Dbms::PostgreSql;
    let rules = " &a < b\n &c < d ";
    editor.server.creation_drafts.insert(dbms, [
        ("locale_provider".into(), "icu".into()),
        ("provider_locale".into(), "en-US".into()),
        ("icu_rules".into(), rules.into()),
    ].into_iter().collect());
    editor.server.settings_open = true;
    editor.server.settings_page = crate::editor::server::SettingsPage::Dbms(dbms);
    let ctx = server_test_context();
    ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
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
    click(&mut editor, visible_text(&output.shapes, "Database creation").unwrap());
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Save database settings").unwrap());
    assert!(editor.error.is_none(), "{:?}", editor.error);
    assert_eq!(crate::storage::read_settings(&path).unwrap().dbms_creation_options[&dbms]["icu_rules"], rules);
}

#[test]
fn access_database_collation_dropdown_saves_for_new_models() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut editor = Editor::new(Ok(path.clone()));
    editor.diagram.add_table();
    editor.create_physical_models_from_design(&[crate::diagram::models::Dbms::Access]).unwrap();
    editor.server.settings_open = true;
    editor.server.settings_page = crate::editor::server::SettingsPage::Dbms(crate::diagram::models::Dbms::Access);
    let ctx = server_test_context();
    ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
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
    click(&mut editor, visible_text(&output.shapes, "Database creation").unwrap());
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Database default").unwrap());
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "dbLangGeneral").unwrap());
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Save database settings").unwrap());
    assert!(editor.error.is_none(), "{:?}", editor.error);
    assert_eq!(crate::storage::read_settings(&path).unwrap().dbms_creation_options[&crate::diagram::models::Dbms::Access]["collation"], "dbLangGeneral");
    assert!(editor.diagram.models[0].physical_models[0].database_creation.as_ref().unwrap().is_empty());
    let mut reopened = Editor::new(Ok(path));
    reopened.diagram.add_table();
    reopened.create_physical_models_from_design(&[crate::diagram::models::Dbms::Access]).unwrap();
    assert_eq!(reopened.diagram.models[0].physical_models[0].database_creation.as_ref().unwrap()["collation"], "dbLangGeneral");
}

#[test]
fn sqlite_database_encoding_dropdown_saves_and_applies_to_new_models() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut editor = Editor::new(Ok(path.clone()));
    editor.diagram.add_table();
    editor.create_physical_models_from_design(&[crate::diagram::models::Dbms::Sqlite]).unwrap();
    editor.server.settings_open = true;
    editor.server.settings_page = crate::editor::server::SettingsPage::Dbms(crate::diagram::models::Dbms::Sqlite);
    let ctx = server_test_context();
    ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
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
    click(&mut editor, visible_text(&output.shapes, "Database creation").unwrap());
    let output = frame(&mut editor, vec![]);
    assert!(visible_text(&output.shapes, "SQLite encoding is fixed when the database is first created. Collation is selected per column or expression, not per database.").is_some());
    click(&mut editor, visible_text(&output.shapes, "Database default").unwrap());
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "UTF-16le").unwrap());
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Save database settings").unwrap());
    assert!(editor.error.is_none(), "{:?}", editor.error);
    assert_eq!(crate::storage::read_settings(&path).unwrap().dbms_creation_options[&crate::diagram::models::Dbms::Sqlite]["encoding"], "UTF-16le");
    assert!(editor.diagram.models[0].physical_models[0].database_creation.as_ref().unwrap().is_empty());
    let mut reopened = Editor::new(Ok(path.clone()));
    reopened.diagram.add_table();
    reopened.create_physical_models_from_design(&[crate::diagram::models::Dbms::Sqlite]).unwrap();
    assert_eq!(reopened.diagram.models[0].physical_models[0].database_creation.as_ref().unwrap()["encoding"], "UTF-16le");
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "UTF-16le").unwrap());
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Database default").unwrap());
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Save database settings").unwrap());
    assert!(!crate::storage::read_settings(&path).unwrap().dbms_creation_options.contains_key(&crate::diagram::models::Dbms::Sqlite));
    assert_eq!(reopened.diagram.models[0].physical_models[0].database_creation.as_ref().unwrap()["encoding"], "UTF-16le");
}

#[test]
fn settings_explain_fixed_encoding_and_collation() {
    for (dbms, note) in [
        (crate::diagram::models::Dbms::ClickHouse, "ClickHouse strings are stored as bytes; encoding and collation are not database-wide settings. Collation can be specified for ORDER BY."),
        (crate::diagram::models::Dbms::Turso, "Turso uses UTF-8 for text; collation is selected per column or expression, not per database."),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.server.settings_open = true;
        editor.server.settings_page = crate::editor::server::SettingsPage::Dbms(dbms);
        let ctx = server_test_context();
        ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
            events, ..Default::default()
        }, |root| editor.show_server_windows(root.ctx()));
        frame(&mut editor, vec![]);
        let output = frame(&mut editor, vec![]);
        let pos = visible_text(&output.shapes, "Database creation").unwrap();
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(&mut editor, vec![button(false)]);
        let output = frame(&mut editor, vec![]);
        assert!(visible_text(&output.shapes, note).is_some());
    }
}

#[test]
fn dbms_mapping_dropdown_uses_dialect_choices_and_saves_selection() {
    use crate::diagram::models::Dbms;
    for (dbms, default, expected_choice, absent, expected) in [
        (Dbms::SqlServer, "nvarchar", "varchar", "jsonb", "varchar(max)"),
        (Dbms::PostgreSql, "text", "varchar", "nvarchar", "varchar"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut editor = Editor::new(Ok(path.clone()));
        use_test_mapping(&mut editor);
        editor.server.settings_open = true;
        editor.server.settings_page = crate::editor::server::SettingsPage::Dbms(dbms);
        let ctx = server_test_context();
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
        let start = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == default => Some(text.pos),
            _ => None,
        }).unwrap();
        click(&mut editor, start + Vec2::new(157.0, 5.0));
        let output = frame(&mut editor, vec![]);
        let choice = visible_text(&output.shapes, expected_choice).unwrap();
        assert!(choice.y > start.y, "{dbms:?}");
        assert!(visible_text(&output.shapes, "Compatible with logical type").is_none(), "{dbms:?}");
        assert!(visible_text(&output.shapes, "Other native types").is_none(), "{dbms:?}");
        assert!(visible_text(&output.shapes, "bigint").is_none(), "{dbms:?}");
        assert!(visible_text(&output.shapes, absent).is_none(), "{dbms:?}");
        click(&mut editor, choice);
        assert_eq!(editor.server.mapping_drafts[&dbms]["TEXT"].declaration().unwrap(), expected);
        let output = frame(&mut editor, vec![]);
        click(&mut editor, visible_text(&output.shapes, "Save mappings").unwrap());
        assert!(editor.error.is_none(), "{dbms:?}: {:?}", editor.error);
        assert_eq!(crate::storage::read_settings(&path).unwrap().type_mapping_profiles["Test mapping"][&dbms]["TEXT"], expected);
    }
}

#[test]
fn settings_mapping_scrollbar_does_not_cover_dropdown_buttons() {
    use crate::diagram::models::Dbms;
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    use_test_mapping(&mut editor);
    editor.server.settings_open = true;
    editor.server.settings_page = crate::editor::server::SettingsPage::Dbms(Dbms::SqlServer);
    let ctx = server_test_context();
    let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
        events, ..Default::default()
    }, |root| editor.show_server_windows(root.ctx()));
    frame(&mut editor, vec![]);
    let output = frame(&mut editor, vec![]);
    let start = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text() == "nvarchar" => Some(text.pos),
        _ => None,
    }).unwrap();
    let pos = start + Vec2::new(157.0, 5.0);
    let scrollbar = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Rect(rect) if rect.rect.width() <= 16.0 && rect.rect.height() >= 30.0
            && rect.rect.y_range().contains(pos.y) && rect.rect.left() > start.x => Some(rect.rect),
        _ => None,
    }).min_by(|a, b| a.left().total_cmp(&b.left())).expect("visible settings scrollbar");
    assert!(scrollbar.left() > pos.x + 5.0, "{scrollbar:?} overlaps dropdown at {pos:?}");
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(true)]);
    frame(&mut editor, vec![button(false)]);
    let output = frame(&mut editor, vec![]);
    assert!(visible_text(&output.shapes, "varchar").is_some());
}

#[test]
fn mysql_mapping_dropdown_requires_editing_types_with_mandatory_length() {
    use crate::diagram::models::Dbms;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut editor = Editor::new(Ok(path.clone()));
    use_test_mapping(&mut editor);
    editor.server.settings_open = true;
    editor.server.settings_page = crate::editor::server::SettingsPage::Dbms(Dbms::MySql);
    let ctx = server_test_context();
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
    let start = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text() == "TEXT" => Some(text.pos),
        _ => None,
    }).max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    click(&mut editor, start + Vec2::new(157.0, 5.0));
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "VARCHAR").unwrap());
    assert_eq!(editor.server.mapping_drafts[&Dbms::MySql]["TEXT"].declaration().unwrap(), "VARCHAR");
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Save mappings").unwrap());
    assert!(editor.error.as_deref().unwrap().contains("requires a length"));
    editor.error = None;
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "VARCHAR").unwrap());
    frame(&mut editor, vec![
        egui::Event::Key {
            key: egui::Key::A, physical_key: None, pressed: true, repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        },
        egui::Event::Text("VARCHAR(100)".into()),
    ]);
    let output = frame(&mut editor, vec![]);
    click(&mut editor, visible_text(&output.shapes, "Save mappings").unwrap());
    assert!(editor.error.is_none(), "{:?}", editor.error);
    assert_eq!(crate::storage::read_settings(&path).unwrap().type_mapping_profiles["Test mapping"][&Dbms::MySql]["TEXT"], "VARCHAR(100)");
}

#[test]
fn each_dbms_settings_pane_opens_its_native_type_dropdown() {
    use er_diagrams::test_support::editor::table_details::native_types::compatible;
    use er_diagrams::test_support::physical_generation::LogicalKind;
    for dbms in crate::diagram::models::Dbms::ALL {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        use_test_mapping(&mut editor);
        editor.server.settings_open = true;
        editor.server.settings_page = crate::editor::server::SettingsPage::Dbms(dbms);
        let ctx = server_test_context();
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
            events, ..Default::default()
        }, |root| editor.show_server_windows(root.ctx()));
        frame(&mut editor, vec![]);
        let output = frame(&mut editor, vec![]);
        let row = visible_text(&output.shapes, "TEXT").unwrap();
        let default = er_diagrams::test_support::physical_generation::MappingParts::from_declaration(
            LogicalKind::Text, &crate::system(dbms).native_type(LogicalKind::Text, None, None),
        ).native;
        let start = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == default
                && (text.pos.y + text.galley.size().y / 2.0 - row.y).abs() < 5.0 => Some(text.pos),
            _ => None,
        }).max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        let pos = start + Vec2::new(157.0, 5.0);
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(&mut editor, vec![button(false)]);
        let output = frame(&mut editor, vec![]);
        assert!(visible_text(&output.shapes, "Compatible with logical type").is_none(), "{dbms:?}");
        let first = crate::system(dbms).native_type_choices().iter()
            .filter(|(_, category)| compatible(Some("TEXT"), category))
            .map(|(name, _)| *name).min_by_key(|name| name.to_ascii_lowercase()).unwrap();
        assert!(output.shapes.iter().any(|shape|
            visible_text(std::slice::from_ref(shape), first).is_some_and(|choice|
                choice.y > row.y && choice.x > start.x + 120.0)),
            "{dbms:?}: {first}");
    }
}

#[test]
fn settings_provide_a_mapping_pane_for_every_dbms() {
    use crate::diagram::models::Dbms;
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.server.settings_open = true;
    let ctx = server_test_context();
    for dbms in Dbms::ALL {
        editor.server.settings_page = crate::editor::server::SettingsPage::Dbms(dbms);
        let frame = |editor: &mut Editor| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
            ..Default::default()
        }, |root| editor.show_server_windows(root.ctx()));
        frame(&mut editor);
        let output = frame(&mut editor);
        assert!(visible_text(&output.shapes, "Default native types for logical columns").is_some(), "{dbms:?}");
        assert!(visible_text(&output.shapes, "Defaults:").is_some(), "{dbms:?}");
        assert_eq!(editor.server.mapping_drafts[&dbms].len(), 10);
    }
}

#[test]
fn dbms_settings_navigation_is_alphabetical_by_display_name() {
    use crate::diagram::models::Dbms;
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.server.settings_open = true;
    let ctx = server_test_context();
    let frame = |editor: &mut Editor| crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
        ..Default::default()
    }, |root| editor.show_server_windows(root.ctx()));
    frame(&mut editor);
    let output = frame(&mut editor);
    let mut labels = Dbms::ALL.map(Dbms::label);
    labels.sort_by_key(|label| label.to_ascii_lowercase());
    let visible: Vec<_> = labels.iter().filter_map(|label| {
        visible_text(&output.shapes, label).map(|pos| (*label, pos))
    }).collect();
    assert!(visible.len() >= 8, "expected visible DBMS navigation entries: {visible:?}");
    assert!(visible.windows(2).all(|pair| pair[0].1.y < pair[1].1.y), "{visible:?}");
}

#[test]
fn password_eyes_toggle_independently_and_reset_on_close() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.server.settings_open = true;
    editor.server.master.push_str("master-visible-test");
    editor.server.confirmation.push_str("confirm-visible-test");
    let ctx = server_test_context();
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
    let ctx = server_test_context();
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
    let ctx = server_test_context();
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
    let ctx = server_test_context();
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
    let ctx = server_test_context();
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
        let ctx = server_test_context();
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
    let ctx = server_test_context();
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
    let ctx = server_test_context();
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
    let explorer_ctx = server_test_context();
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
    let ctx = server_test_context();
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
            physical_models: vec![crate::diagram::models::PhysicalModel { database_properties: None, database_creation: None,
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
    let ctx = server_test_context();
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
        .send(Ok(crate::import::ImportPreview { database_properties: None,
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
    let ctx = server_test_context();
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
    let ctx = server_test_context();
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
    let ctx = server_test_context();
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
    let ctx = server_test_context();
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
