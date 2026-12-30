use super::*;
use crate::diagram::models::{Dbms, ImportedModels, PhysicalModel};

fn fixture() -> (tempfile::TempDir, Editor) {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let parent = editor.diagram.add_table();
    let child = editor.diagram.add_table();
    editor.diagram.link_tables(child, parent).unwrap();
    let logical = Schema {
        tables: editor.diagram.tables.clone(),
        relationships: editor.diagram.relationships.clone(),
        procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    };
    let mut native = logical.clone();
    native.tables[0].columns[0].data_type = "nvarchar(max)".into();
    native.tables[0].columns[0].length = Some(42);
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: logical.clone(),
        physical_models: vec![
            PhysicalModel { database_properties: None, database_creation: None,
                dbms: Some(Dbms::SqlServer),
                schema: native.clone(),
                presentation: Default::default(),
                actuals: vec![],
            },
            PhysicalModel { database_properties: None, database_creation: None,
                dbms: Some(Dbms::Sqlite),
                schema: native,
                presentation: Default::default(),
                actuals: vec![],
            },
        ],
    });
    editor.reset_history();
    (dir, editor)
}

fn physical_frame(editor: &mut Editor, ctx: &egui::Context) -> egui::FullOutput {
    crate::editor::test_frame(ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
        ..Default::default()
    }, |root| editor.show_active_tab(root))
}

fn visible_canvas_text(output: &egui::FullOutput, text: &str) -> Option<Pos2> {
    fn find(shape: &egui::Shape, clip: Rect, text: &str) -> Option<Pos2> {
        match shape {
            egui::Shape::Text(galley) if galley.galley.text() == text
                && clip.contains(galley.pos) && clip.contains(galley.pos + galley.galley.size()) => Some(galley.pos),
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, clip, text)),
            _ => None,
        }
    }
    output.shapes.iter().find_map(|shape| find(&shape.shape, shape.clip_rect, text))
}

#[test]
fn physical_tab_titles_name_the_dbms_and_disambiguate_models() {
    let (_dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    assert_eq!(editor.physical_tab_titles(), vec![(DesignTab::Physical(0, 0), "Physical Model: SQL Server".into())]);
    editor.open_physical_columnar(0, 0);
    assert!(editor.physical_tab_titles().contains(&(DesignTab::PhysicalColumnar(0, 0), "Physical Model: SQL Server (Columnar)".into())));
    let mut second = editor.diagram.models[0].clone();
    second.name = "Other".into();
    editor.diagram.models.push(second);
    editor.open_physical(1, 0);
    let titles = editor.physical_tab_titles();
    assert!(titles.contains(&(DesignTab::Physical(0, 0), "Physical Model: SQL Server — Example".into())));
    assert!(titles.contains(&(DesignTab::Physical(1, 0), "Physical Model: SQL Server — Other".into())));
    editor.diagram.models[1].name = "Example".into();
    let titles = editor.physical_tab_titles();
    assert!(titles.contains(&(DesignTab::Physical(0, 0), "Physical Model: SQL Server — Example [1:1]".into())));
    assert!(titles.contains(&(DesignTab::Physical(1, 0), "Physical Model: SQL Server — Example [2:1]".into())));
}

#[test]
fn physical_canvas_shows_captured_creation_settings_in_both_views() {
    for columnar in [false, true] {
        let (_dir, mut editor) = fixture();
        editor.diagram.models[0].physical_models[0].database_creation = Some([
            ("collation".into(), "Latin1_General_100_CI_AS_SC_UTF8".into()),
        ].into_iter().collect());
        editor.dbms_creation_options.insert(Dbms::SqlServer, [
            ("collation".into(), "Different_Default".into()),
        ].into_iter().collect());
        if columnar { editor.open_physical_columnar(0, 0); } else { editor.open_physical(0, 0); }
        let ctx = egui::Context::default();
        physical_frame(&mut editor, &ctx);
        let output = physical_frame(&mut editor, &ctx);
        for text in ["Collation: Latin1_General_100_CI_AS_SC_UTF8"] {
            let pos = visible_canvas_text(&output, text).unwrap_or_else(|| panic!("missing visible status: {text}"));
            assert!(pos.y > 800.0, "status should appear at the bottom: {text}: {pos:?}");
        }
        assert!(visible_canvas_text(&output, "Encoding: Depends on type and collation").is_none());
        assert!(visible_canvas_text(&output, "Collation: Different_Default").is_none());
        editor.diagram.models[0].physical_models[0].database_creation = Some(Default::default());
        let output = physical_frame(&mut editor, &ctx);
        assert!(visible_canvas_text(&output, "Collation: Server default").is_some());
        editor.diagram.models[0].physical_models[0].database_creation = None;
        let output = physical_frame(&mut editor, &ctx);
        assert!(visible_canvas_text(&output, "Collation: Not captured").is_some());
        editor.diagram.models[0].physical_models[0].database_properties = Some([
            ("collation".into(), "SQL_Latin1_General_CP1_CI_AS".into()),
        ].into_iter().collect());
        let output = physical_frame(&mut editor, &ctx);
        assert!(visible_canvas_text(&output, "Collation: SQL_Latin1_General_CP1_CI_AS").is_some());
        assert!(editor.diagram.models[0].physical_models[0].database_creation.is_none());
        editor.diagram.models[0].physical_models[0].database_creation = Some(Default::default());
        let output = physical_frame(&mut editor, &ctx);
        assert!(visible_canvas_text(&output, "Collation: Server default").is_some());
        editor.open_physical(0, 1);
        let output = physical_frame(&mut editor, &ctx);
        assert!(visible_canvas_text(&output, "Encoding: Not captured").is_none());
        assert!(visible_canvas_text(&output, "Collation: Per column or expression").is_some());
        editor.active_tab = DesignTab::Logical;
        let output = physical_frame(&mut editor, &ctx);
        assert!(visible_canvas_text(&output, "Encoding: Not captured").is_none());
    }
}

#[test]
fn physical_canvas_shows_dbms_specific_character_sets_and_collations() {
    for (dbms, options, expected) in [
        (Dbms::MySql, vec![("character_set", "utf8mb4"), ("collation", "utf8mb4_bin")],
            vec!["Character set: utf8mb4", "Collation: utf8mb4_bin"]),
        (Dbms::PostgreSql, vec![("encoding", "UTF8"), ("lc_collate", "C"), ("lc_ctype", "C")],
            vec!["LC_COLLATE: C", "LC_CTYPE: C"]),
        (Dbms::DuckDb, vec![], vec!["Collation: Instance or column setting"]),
    ] {
        let (_dir, mut editor) = fixture();
        let physical = &mut editor.diagram.models[0].physical_models[0];
        physical.dbms = Some(dbms);
        physical.database_creation = Some(options.into_iter().map(|(key, value)| (key.into(), value.into())).collect());
        editor.open_physical(0, 0);
        let ctx = egui::Context::default();
        physical_frame(&mut editor, &ctx);
        let output = physical_frame(&mut editor, &ctx);
        for text in expected {
            assert!(visible_canvas_text(&output, text).is_some(), "{dbms:?}: {text}");
        }
    }
}

#[test]
fn physical_status_stays_visible_on_a_narrow_canvas() {
    let (_dir, mut editor) = fixture();
    editor.diagram.models[0].physical_models[0].database_creation = Some([
        ("collation".into(), "Latin1_General_100_CI_AS_SC_UTF8".into()),
    ].into_iter().collect());
    editor.open_physical(0, 0);
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 700.0))),
        events, ..Default::default()
    }, |root| editor.show_active_tab(root));
    for _ in 0..8 { frame(&mut editor, vec![]); }
    let output = frame(&mut editor, vec![]);
    assert!(visible_canvas_text(&output, "Encoding: Depends on type and collation").is_none());
    assert!(visible_canvas_text(&output, "Collation: Latin1_General_100_CI_AS_SC_UTF8").is_some());
    let pos = visible_canvas_text(&output, "Collation: Latin1_General_100_CI_AS_SC_UTF8").unwrap() + Vec2::new(5.0, 5.0);
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(true)]);
    frame(&mut editor, vec![button(false)]);
    let output = frame(&mut editor, vec![]);
    assert!(visible_canvas_text(&output, "Server default").is_some());
    assert!(visible_canvas_text(&output, "Custom collation name:").is_some());
}

#[test]
fn database_collation_selectors_preserve_other_imported_settings() {
    for (dbms, properties, label, choice, key, preserved) in [
        (Dbms::PostgreSql, vec![("encoding", "UTF8"), ("lc_collate", "en_US.UTF-8"), ("lc_ctype", "en_US.UTF-8"), ("observed_locale_provider", "libc")],
            "LC_COLLATE: en_US.UTF-8", "C", "lc_collate", Some(("lc_ctype", "en_US.UTF-8"))),
        (Dbms::MySql, vec![("character_set", "utf8mb4"), ("collation", "utf8mb4_general_ci")],
            "Collation: utf8mb4_general_ci", "utf8mb4_bin", "collation", Some(("character_set", "utf8mb4"))),
        (Dbms::MariaDb, vec![("character_set", "utf8mb4"), ("collation", "utf8mb4_general_ci")],
            "Collation: utf8mb4_general_ci", "utf8mb4_bin", "collation", Some(("character_set", "utf8mb4"))),
        (Dbms::Firebird, vec![("character_set", "UTF8"), ("collation", "UNICODE")],
            "Collation: UNICODE", "UNICODE_CI", "collation", Some(("character_set", "UTF8"))),
        (Dbms::Access, vec![("collation", "General, sort ID 1033, version 1")],
            "Collating order: General, sort ID 1033, version 1", "dbLangGeneral", "collation", None),
    ] {
        for columnar in [false, true] {
            let (dir, mut editor) = fixture();
            let model = &mut editor.diagram.models[0].physical_models[0];
            model.dbms = Some(dbms);
            model.database_properties = (!properties.is_empty()).then(|| properties.iter()
                .map(|(key, value)| ((*key).into(), (*value).into())).collect());
            editor.reset_history();
            if columnar { editor.open_physical_columnar(0, 0); } else { editor.open_physical(0, 0); }
            let ctx = egui::Context::default();
            let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
                events, ..Default::default()
            }, |root| editor.show_active_tab(root));
            let click = |editor: &mut Editor, text: &str| {
                let output = frame(editor, vec![]);
                let pos = visible_canvas_text(&output, text).unwrap_or_else(|| panic!("{dbms:?}: missing {text}")) + Vec2::new(5.0, 5.0);
                let button = |pressed| egui::Event::PointerButton {
                    pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
                };
                frame(editor, vec![egui::Event::PointerMoved(pos), button(true)]);
                frame(editor, vec![button(false)]);
            };
            for _ in 0..8 { frame(&mut editor, vec![]); }
            click(&mut editor, label);
            click(&mut editor, choice);
            let options = editor.diagram.models[0].physical_models[0].database_creation.as_ref().unwrap();
            assert_eq!(options.get(key).map(String::as_str), Some(choice), "{dbms:?}");
            if let Some((key, value)) = preserved {
                assert_eq!(options.get(key).map(String::as_str), Some(value), "{dbms:?}");
            }
            assert!(!options.contains_key("observed_locale_provider"));
            let options = options.clone();
            let schema = &editor.diagram.models[0].physical_models[0].schema;
            let script = editor.registry.get(dbms).database_creation_script("Example", &options, schema, "").unwrap().unwrap();
            let expected = match dbms {
                Dbms::PostgreSql => "LC_COLLATE = E'C'",
                Dbms::MySql | Dbms::MariaDb => "COLLATE = utf8mb4_bin",
                Dbms::Firebird => "COLLATION UNICODE_CI",
                Dbms::Access => "dbLangGeneral",
                _ => unreachable!(),
            };
            assert!(script.contains(expected), "{dbms:?}: {script}");
            let path = dir.path().join("model.json");
            editor.save_diagram(&path).unwrap();
            let restored = crate::storage::load_diagram(&path).unwrap();
            assert_eq!(restored.models[0].physical_models[0].database_creation.as_ref().unwrap(), &options);
            assert_eq!(restored.models[0].physical_models[0].database_properties, editor.diagram.models[0].physical_models[0].database_properties);
            editor.undo();
            assert!(editor.diagram.models[0].physical_models[0].database_creation.is_none());
        }
    }
}

#[test]
fn postgres_imported_provider_settings_survive_canvas_edits() {
    for (provider, locale, rules) in [("ICU", "en-US", Some(" &a < b\n &c < d ")), ("builtin", "C.UTF-8", None)] {
        for columnar in [false, true] {
            let (dir, mut editor) = fixture();
            let model = &mut editor.diagram.models[0].physical_models[0];
            model.dbms = Some(Dbms::PostgreSql);
            let mut observed = [
                ("encoding".into(), "UTF8".into()),
                ("lc_collate".into(), "C".into()),
                ("lc_ctype".into(), "C".into()),
                ("observed_locale_provider".into(), provider.into()),
                ("observed_locale".into(), locale.into()),
            ].into_iter().collect::<std::collections::BTreeMap<String, String>>();
            if let Some(rules) = rules { observed.insert("observed_locale_rules".into(), rules.into()); }
            model.database_properties = Some(observed.clone());
            editor.reset_history();
            if columnar { editor.open_physical_columnar(0, 0); } else { editor.open_physical(0, 0); }
            let ctx = egui::Context::default();
            let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
                events, ..Default::default()
            }, |root| editor.show_active_tab(root));
            let click = |editor: &mut Editor, text: &str| {
                let output = frame(editor, vec![]);
                let pos = visible_canvas_text(&output, text).unwrap_or_else(|| panic!("missing {text}")) + Vec2::new(5.0, 5.0);
                let button = |pressed| egui::Event::PointerButton {
                    pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
                };
                frame(editor, vec![egui::Event::PointerMoved(pos), button(true)]);
                frame(editor, vec![button(false)]);
            };
            for _ in 0..8 { frame(&mut editor, vec![]); }
            let output = frame(&mut editor, vec![]);
            assert!(visible_canvas_text(&output, &format!("Locale provider: {}", provider.to_ascii_lowercase())).is_some());
            assert!(visible_canvas_text(&output, &format!("Provider locale: {locale}")).is_some());
            if rules.is_some() {
                assert!(visible_canvas_text(&output, "ICU rules: Custom rules").is_some());
            }
            click(&mut editor, "LC_COLLATE: C");
            click(&mut editor, "POSIX");
            let model = &editor.diagram.models[0].physical_models[0];
            let options = model.database_creation.as_ref().unwrap().clone();
            assert_eq!(options.get("locale_provider").unwrap(), &provider.to_ascii_lowercase());
            assert_eq!(options.get("provider_locale").map(String::as_str), Some(locale));
            assert_eq!(options.get("icu_rules").map(String::as_str), rules);
            assert_eq!(model.database_properties.as_ref(), Some(&observed));
            let sql = editor.registry.get(Dbms::PostgreSql).database_creation_script("Example", &options, &model.schema, "").unwrap().unwrap();
            assert!(sql.contains(&format!("LOCALE_PROVIDER = {}", provider.to_ascii_lowercase())), "{sql}");
            assert!(sql.contains(if provider == "ICU" { "ICU_LOCALE = E'en-US'" } else { "BUILTIN_LOCALE = E'C.UTF-8'" }), "{sql}");
            let path = dir.path().join("postgres-model.json");
            editor.save_diagram(&path).unwrap();
            let restored = crate::storage::load_diagram(&path).unwrap();
            assert_eq!(restored.models[0].physical_models[0].database_creation.as_ref(), Some(&options));
            assert_eq!(restored.models[0].physical_models[0].database_properties.as_ref(), Some(&observed));
            editor.undo();
            assert!(editor.diagram.models[0].physical_models[0].database_creation.is_none());
            editor.redo();
            assert_eq!(editor.diagram.models[0].physical_models[0].database_creation.as_ref(), Some(&options));
        };
    }
}

#[test]
fn postgres_canvas_edits_multiline_rules_and_requires_explicit_provider_changes() {
    let (_dir, mut editor) = fixture();
    let model = &mut editor.diagram.models[0].physical_models[0];
    model.dbms = Some(Dbms::PostgreSql);
    model.database_creation = Some([
        ("locale_provider".into(), "icu".into()),
        ("provider_locale".into(), "en-US".into()),
        ("icu_rules".into(), "&a < b".into()),
    ].into_iter().collect());
    editor.open_physical(0, 0);
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
        events, ..Default::default()
    }, |root| editor.show_active_tab(root));
    let click = |editor: &mut Editor, text: &str| {
        let output = frame(editor, vec![]);
        let pos = visible_canvas_text(&output, text).unwrap_or_else(|| panic!("missing {text}")) + Vec2::new(5.0, 5.0);
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(editor, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(editor, vec![button(false)]);
    };
    for _ in 0..8 { frame(&mut editor, vec![]); }
    click(&mut editor, "Locale provider: icu");
    click(&mut editor, "builtin");
    assert!(editor.error.as_deref().is_some_and(|error| error.contains("Clear ICU rules")));
    assert_eq!(editor.diagram.models[0].physical_models[0].database_creation.as_ref().unwrap()["locale_provider"], "icu");
    editor.error = None;
    click(&mut editor, "ICU rules: Custom rules");
    let output = frame(&mut editor, vec![]);
    let pos = visible_canvas_text(&output, "Custom ICU rules:").unwrap() + Vec2::new(10.0, 25.0);
    let button = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(true)]);
    frame(&mut editor, vec![button(false)]);
    let rules = " &x < y\n &z < a ";
    frame(&mut editor, vec![
        egui::Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND },
        egui::Event::Paste(rules.into()),
    ]);
    click(&mut editor, "Apply custom rules");
    assert_eq!(editor.diagram.models[0].physical_models[0].database_creation.as_ref().unwrap()["icu_rules"], rules);
    click(&mut editor, "ICU rules: Custom rules");
    click(&mut editor, "Template default");
    click(&mut editor, "Locale provider: icu");
    click(&mut editor, "builtin");
    click(&mut editor, "Provider locale: en-US");
    click(&mut editor, "C.UTF-8");
    let model = &editor.diagram.models[0].physical_models[0];
    let options = model.database_creation.as_ref().unwrap();
    assert_eq!(options["locale_provider"], "builtin");
    assert_eq!(options["provider_locale"], "C.UTF-8");
    assert!(!options.contains_key("icu_rules"));
    let sql = editor.registry.get(Dbms::PostgreSql).database_creation_script("Example", options, &model.schema, "").unwrap().unwrap();
    assert!(sql.contains("LOCALE_PROVIDER = builtin BUILTIN_LOCALE = E'C.UTF-8'"), "{sql}");
}

#[test]
fn sql_server_collation_selector_updates_only_the_active_model_and_is_undoable() {
    for columnar in [false, true] {
        let (dir, mut editor) = fixture();
        if columnar { editor.open_physical_columnar(0, 0); } else { editor.open_physical(0, 0); }
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
            events, ..Default::default()
        }, |root| editor.show_active_tab(root));
        let click = |editor: &mut Editor, text: &str| {
            let output = frame(editor, vec![]);
            let pos = visible_canvas_text(&output, text).unwrap_or_else(|| panic!("missing {text}")) + Vec2::new(5.0, 5.0);
            let button = |pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            };
            frame(editor, vec![egui::Event::PointerMoved(pos), button(true)]);
            frame(editor, vec![button(false)]);
        };
        frame(&mut editor, vec![]);
        frame(&mut editor, vec![]);
        assert!(editor.diagram.models[0].physical_models[0].database_creation.is_none());
        click(&mut editor, "Collation: Not captured");
        click(&mut editor, "Server default");
        assert!(editor.diagram.models[0].physical_models[0].database_creation.as_ref().unwrap().is_empty());
        editor.undo();
        assert!(editor.diagram.models[0].physical_models[0].database_creation.is_none());
        click(&mut editor, "Collation: Not captured");
        click(&mut editor, "Latin1_General_100_CI_AS_SC_UTF8");
        let options = editor.diagram.models[0].physical_models[0].database_creation.clone().unwrap();
        assert_eq!(options.get("collation").map(String::as_str), Some("Latin1_General_100_CI_AS_SC_UTF8"));
        assert!(editor.diagram.models[0].physical_models[1].database_creation.is_none());
        let path = dir.path().join("collation.json");
        editor.save_diagram(&path).unwrap();
        let saved = crate::storage::load_diagram(&path).unwrap();
        assert_eq!(saved.models[0].physical_models[0].database_creation.as_ref().unwrap(), &options);
        let script = editor.registry.get(Dbms::SqlServer).database_creation_script(
            "Example", &options, &editor.diagram.models[0].physical_models[0].schema, "",
        ).unwrap().unwrap();
        assert!(script.contains("CREATE DATABASE [Example] COLLATE Latin1_General_100_CI_AS_SC_UTF8;"));
        editor.undo();
        assert!(editor.diagram.models[0].physical_models[0].database_creation.is_none());
        editor.redo();
        assert_eq!(editor.diagram.models[0].physical_models[0].database_creation.as_ref().unwrap().get("collation").map(String::as_str), Some("Latin1_General_100_CI_AS_SC_UTF8"));
        click(&mut editor, "Collation: Latin1_General_100_CI_AS_SC_UTF8");
        click(&mut editor, "Server default");
        let options = editor.diagram.models[0].physical_models[0].database_creation.as_ref().unwrap();
        assert!(options.is_empty());
        let script = editor.registry.get(Dbms::SqlServer).database_creation_script(
            "Example", options, &editor.diagram.models[0].physical_models[0].schema, "",
        ).unwrap().unwrap();
        assert!(script.contains("CREATE DATABASE [Example];"));
        assert!(!script.contains(" COLLATE "));
        editor.undo();
        assert!(editor.diagram.models[0].physical_models[0].database_creation.as_ref().unwrap().contains_key("collation"));
        click(&mut editor, "Collation: Latin1_General_100_CI_AS_SC_UTF8");
        let output = frame(&mut editor, vec![]);
        let pos = visible_canvas_text(&output, "Custom collation name:").unwrap() + Vec2::new(10.0, 25.0);
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(&mut editor, vec![button(false)]);
        frame(&mut editor, vec![egui::Event::Text("Japanese_XJIS_140_CI_AS".into())]);
        click(&mut editor, "Apply custom name");
        assert_eq!(editor.diagram.models[0].physical_models[0].database_creation.as_ref().unwrap().get("collation").map(String::as_str), Some("Japanese_XJIS_140_CI_AS"));
        click(&mut editor, "Collation: Japanese_XJIS_140_CI_AS");
        let output = frame(&mut editor, vec![]);
        let pos = visible_canvas_text(&output, "Custom collation name:").unwrap() + Vec2::new(10.0, 25.0);
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(&mut editor, vec![button(false)]);
        frame(&mut editor, vec![egui::Event::Text("!".into())]);
        click(&mut editor, "Apply custom name");
        assert!(editor.error.as_deref().is_some_and(|error| error.contains("SQL Server collation")));
        assert_eq!(editor.diagram.models[0].physical_models[0].database_creation.as_ref().unwrap().get("collation").map(String::as_str), Some("Japanese_XJIS_140_CI_AS"));
    }
}

#[test]
fn physical_views_refresh_logical_lineage_without_replacing_the_editors() {
    let (_dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    editor.open_physical_columnar(0, 0);
    editor.diagram.models[0].logical.tables[0].columns[0].data_type = "TEXT".into();
    for columnar in [false, true] {
        editor.ensure_physical_editor(0, 0, columnar);
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        assert_eq!(child.physical_logical_tables[0].columns[0].data_type, "TEXT");
    }
    editor.diagram.design_model = Some(0);
    editor.diagram.tables[0].columns[0].data_type = "BOOLEAN".into();
    for columnar in [false, true] {
        editor.ensure_physical_editor(0, 0, columnar);
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        assert_eq!(child.physical_logical_tables[0].columns[0].data_type, "BOOLEAN");
    }
}

#[test]
fn configured_mapping_is_used_when_regenerating_and_reaches_physical_children() {
    let (_dir, mut editor) = fixture();
    editor.diagram.models[0].logical.tables[0].columns[0].data_type = "INTEGER".into();
    editor.dbms_type_mappings.insert(Dbms::SqlServer, [("INTEGER".into(), "bigint".into())].into_iter().collect());
    editor.regenerate_physical_model(0, 0).unwrap();
    assert_eq!(editor.diagram.models[0].physical_models[0].schema.tables[0].columns[0].data_type, "bigint");
    for columnar in [false, true] {
        editor.ensure_physical_editor(0, 0, columnar);
        assert_eq!(editor.physical_editor_mut(0, 0, columnar).unwrap().dbms_type_mappings[&Dbms::SqlServer]["INTEGER"], "bigint");
    }
}

#[test]
fn logical_pastes_use_updated_mappings_in_open_physical_views() {
    for columnar in [false, true] {
        let (_dir, mut editor) = fixture();
        let source = editor.diagram.tables[0].id;
        editor.apply_selection(HashSet::from([source]));
        let text = editor.copy_selected_tables().unwrap().unwrap();
        if columnar { editor.open_physical_columnar(0, 0); } else { editor.open_physical(0, 0); }
        editor.dbms_type_mappings.insert(Dbms::SqlServer, [("INTEGER".into(), "bigint".into())].into_iter().collect());
        let ctx = egui::Context::default();
        crate::editor::test_frame(&ctx, egui::RawInput {
            events: vec![egui::Event::Paste(text)], ..Default::default()
        }, |root| editor.diagram_clipboard_shortcuts(root.ctx()));
        assert!(editor.error.is_none(), "{:?}", editor.error);
        assert_eq!(editor.diagram.models[0].physical_models[0].schema.tables.last().unwrap().columns[0].data_type, "bigint");
    }
}

#[test]
fn composite_connector_preference_syncs_between_physical_views_and_undo() {
    let (_dir, mut editor) = fixture();
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    let id = diagram.id();
    let mut key = diagram.tables[0].columns[0].clone();
    key.id = id;
    key.name = "tenant_id".into();
    diagram.tables[0].columns.push(key);
    diagram.link_tables(child, parent).unwrap();
    let relationship = diagram.relationships[0].id;
    let schema = &mut editor.diagram.models[0].physical_models[0].schema;
    schema.tables = diagram.tables;
    schema.relationships = diagram.relationships;
    editor.open_physical(0, 0);
    editor.open_physical_columnar(0, 0);
    editor.reset_history();
    let active = editor.physical_editor_mut(0, 0, true).unwrap();
    er_diagrams::test_support::editor::table_details::TableEdit::SetMultipleConnectors {
        relationship, enabled: true,
    }.apply(&mut active.diagram, child, "TEXT").unwrap();
    editor.sync_physical_editor(0, 0, true);
    editor.record_history(None);
    assert!(editor.diagram.models[0].physical_models[0].schema.relationships.iter()
        .all(|link| link.foreign_key.as_ref().unwrap().show_multiple_connectors));
    assert!(editor.physical_editor_mut(0, 0, false).unwrap().diagram.relationships.iter()
        .all(|link| link.foreign_key.as_ref().unwrap().show_multiple_connectors));
    editor.undo();
    assert!(editor.diagram.models[0].physical_models[0].schema.relationships.iter()
        .all(|link| !link.foreign_key.as_ref().unwrap().show_multiple_connectors));
    editor.redo();
    assert!(editor.diagram.models[0].physical_models[0].schema.relationships.iter()
        .all(|link| link.foreign_key.as_ref().unwrap().show_multiple_connectors));
}

#[test]
fn command_strip_adds_native_physical_tables_and_records_undo() {
    for columnar in [false, true] {
        let (_dir, mut editor) = fixture();
        editor.set_tool(Tool::Hand);
        editor.open_physical(0, 0);
        editor.open_physical_columnar(0, 0);
        if columnar {
            editor.open_physical_columnar(0, 0);
        } else {
            editor.open_physical(0, 0);
        }
        editor.reset_history();
        let initial_count = editor.diagram.models[0].physical_models[0].schema.tables.len();
        let ctx = egui::Context::default();
        crate::editor::tests::click_command(&mut editor, &ctx, 2);
        assert!(editor.physical_editor_mut(0, 0, columnar).unwrap().tool == Tool::Link);
        assert!(editor.tool == Tool::Hand);
        crate::editor::tests::click_command(&mut editor, &ctx, 4);
        let tables = &editor.diagram.models[0].physical_models[0].schema.tables;
        assert_eq!(tables.len(), initial_count + 1);
        assert_eq!(tables.last().unwrap().columns[0].data_type, "int");
        let id = tables.last().unwrap().id;
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        assert_eq!(child.selected, Some(id));
        assert!(child.tool == Tool::Select);
        assert_eq!(editor.physical_editor_mut(0, 0, !columnar).unwrap().diagram.tables.len(), initial_count + 1);
        editor.undo();
        assert_eq!(editor.diagram.models[0].physical_models[0].schema.tables.len(), initial_count);
        editor.redo();
        assert_eq!(editor.diagram.models[0].physical_models[0].schema.tables.len(), initial_count + 1);
    }
}

#[test]
fn column_selector_targets_the_active_physical_canvas_and_inspector() {
    for columnar in [false, true] {
        let (_dir, mut editor) = fixture();
        editor.diagram.models[0].physical_models[0].schema.tables[1].x = 500.0;
        if columnar { editor.open_physical_columnar(0, 0); } else { editor.open_physical(0, 0); }
        let ctx = egui::Context::default();
        crate::editor::tests::click_command(&mut editor, &ctx, 1);
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
            events, ..Default::default()
        }, |root| editor.show_active_tab(root));
        frame(&mut editor, vec![]);
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        let table = &child.diagram.tables[0];
        let table_id = table.id;
        let column_id = table.columns[0].id;
        let position = if columnar {
            Vec2::from(child.diagram.columnar_positions[&table_id])
        } else {
            Vec2::new(table.x, table.y)
        };
        let pos = child.zoom.viewport_rect.min - child.zoom.offset
            + (position + Vec2::new(80.0, canvas::column_row_y(0, true))) * child.zoom.scale;
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(&mut editor, vec![button(false)]);
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        assert_eq!(child.selected_column, Some((table_id, column_id)));
        assert_eq!(child.selected, Some(table_id));
        assert!(editor.selected_column.is_none());
        let output = frame(&mut editor, vec![]);
        assert!(output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Rect(rect) if rect.fill == Color32::from_rgb(212, 233, 251)
        )));
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        let header = child.zoom.viewport_rect.min - child.zoom.offset
            + (position + Vec2::new(80.0, HEADER_HEIGHT / 2.0)) * child.zoom.scale;
        let button = |pressed| egui::Event::PointerButton {
            pos: header, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(header), button(true)]);
        frame(&mut editor, vec![button(false)]);
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        assert_eq!(child.selected, Some(table_id));
        assert!(child.selected_column.is_none());
        assert!(child.tool == Tool::ColumnSelect);
        let output = frame(&mut editor, vec![]);
        assert!(output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Text(text) if text.galley.text() == "Native type"
        )));
    }
}

#[test]
fn physical_inspector_highlights_the_active_child_column() {
    for columnar in [false, true] {
        let (_dir, mut editor) = fixture();
        if columnar { editor.open_physical_columnar(0, 0); } else { editor.open_physical(0, 0); }
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        let table = child.diagram.tables[0].id;
        let column = child.diagram.tables[0].columns[0].id;
        child.selected = Some(table);
        child.selected_tables = HashSet::from([table]);
        child.selected_column = Some((table, column));
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::light());
        let frame = |editor: &mut Editor| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
            ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| editor.inspector(ui));
        });
        let has_row = |output: &egui::FullOutput| output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Rect(rect)
                if rect.fill == Color32::from_rgb(212, 233, 251) && rect.rect.width() > 300.0
        ));
        assert!(has_row(&frame(&mut editor)));
        editor.physical_editor_mut(0, 0, columnar).unwrap().selected_column = None;
        assert!(!has_row(&frame(&mut editor)));
    }
}

#[test]
fn column_delete_updates_physical_schema_and_supports_parent_undo() {
    for columnar in [false, true] {
        for context_menu in [false, true] {
            let (_dir, mut editor) = fixture();
            editor.diagram.models[0].physical_models[0].schema.tables[1].x = 500.0;
            if columnar { editor.open_physical_columnar(0, 0); } else { editor.open_physical(0, 0); }
            editor.reset_history();
            let ctx = egui::Context::default();
            crate::editor::tests::click_command(&mut editor, &ctx, 1);
            let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
                events, ..Default::default()
            }, |root| {
                editor.show_active_tab(root);
                editor.capture_history(root.ctx());
            });
            frame(&mut editor, vec![]);
            let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
            let table = child.diagram.tables[0].id;
            let column = child.diagram.tables[0].columns[0].id;
            let position = if columnar {
                Vec2::from(child.diagram.columnar_positions[&table])
            } else {
                Vec2::new(child.diagram.tables[0].x, child.diagram.tables[0].y)
            };
            let row = child.zoom.viewport_rect.min - child.zoom.offset
                + (position + Vec2::new(80.0, canvas::column_row_y(0, true))) * child.zoom.scale;
            let button = |pos, button, pressed| egui::Event::PointerButton {
                pos, button, pressed, modifiers: egui::Modifiers::NONE,
            };
            let kind = if context_menu { egui::PointerButton::Secondary } else { egui::PointerButton::Primary };
            frame(&mut editor, vec![egui::Event::PointerMoved(row), button(row, kind, true)]);
            frame(&mut editor, vec![button(row, kind, false)]);
            assert_eq!(editor.physical_editor_mut(0, 0, columnar).unwrap().selected_column, Some((table, column)));
            if context_menu {
                let output = frame(&mut editor, vec![]);
                let pos = output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == "Delete column id" => Some(text.pos + text.galley.size() / 2.0),
                    _ => None,
                }).expect("column context menu");
                frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(pos, egui::PointerButton::Primary, true)]);
                frame(&mut editor, vec![button(pos, egui::PointerButton::Primary, false)]);
            } else {
                frame(&mut editor, vec![egui::Event::Key {
                    key: egui::Key::Delete, physical_key: None, pressed: true, repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
            let schema = &editor.diagram.models[0].physical_models[0].schema;
            assert!(!schema.tables[0].columns.iter().any(|item| item.id == column));
            assert!(schema.relationships.is_empty());
            editor.undo();
            assert!(editor.diagram.models[0].physical_models[0].schema.tables[0].columns.iter().any(|item| item.id == column));
            assert_eq!(editor.diagram.models[0].physical_models[0].schema.relationships.len(), 1);
            editor.redo();
            assert!(!editor.diagram.models[0].physical_models[0].schema.tables[0].columns.iter().any(|item| item.id == column));
        }
    }
}

#[test]
fn physical_multiselection_drag_and_delete_update_parent_history() {
    for columnar in [false, true] {
        let (_dir, mut editor) = fixture();
        let schema = &mut editor.diagram.models[0].physical_models[0].schema;
        schema.tables[1].x = 500.0;
        let key = schema.tables[0].columns[0].id;
        for id in [900, 901, 902] {
            let mut column = schema.tables[0].columns[0].clone();
            column.id = id;
            column.primary_key = false;
            schema.tables[0].columns.push(column);
        }
        if columnar { editor.open_physical_columnar(0, 0); } else { editor.open_physical(0, 0); }
        editor.reset_history();
        let ctx = egui::Context::default();
        crate::editor::tests::click_command(&mut editor, &ctx, 1);
        let frame = |editor: &mut Editor, modifiers, events: Vec<egui::Event>| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
            events: std::iter::once(egui::Event::ModifiersChanged(modifiers)).chain(events).collect(),
            ..Default::default()
        }, |root| {
            editor.show_active_tab(root);
            editor.capture_history(root.ctx());
        });
        frame(&mut editor, egui::Modifiers::NONE, vec![]);
        let point = |editor: &mut Editor, id, offset| {
            let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
            let table = &child.diagram.tables[0];
            let (row, column) = canvas::ordered_columns(table).enumerate()
                .find(|(_, column)| column.id == id).unwrap();
            let position = if columnar { Vec2::from(child.diagram.columnar_positions[&table.id]) }
                else { Vec2::new(table.x, table.y) };
            child.zoom.viewport_rect.min - child.zoom.offset
                + (position + Vec2::new(80.0, canvas::column_row_y(row, column.primary_key) + offset)) * child.zoom.scale
        };
        let click = |editor: &mut Editor, id, modifiers| {
            let pos = point(editor, id, 0.0);
            let button = |pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers,
            };
            frame(editor, modifiers, vec![egui::Event::PointerMoved(pos), button(true)]);
            frame(editor, modifiers, vec![button(false)]);
        };
        let ctrl = egui::Modifiers { ctrl: true, command: true, ..Default::default() };
        click(&mut editor, 900, egui::Modifiers::NONE);
        click(&mut editor, 902, ctrl);
        let table = editor.physical_editor_mut(0, 0, columnar).unwrap().diagram.tables[0].id;
        assert_eq!(editor.physical_editor_mut(0, 0, columnar).unwrap().selected_columns, HashSet::from([(table, 900), (table, 902)]));
        let start = point(&mut editor, 902, 0.0);
        let end = point(&mut editor, key, -6.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, egui::Modifiers::NONE, vec![egui::Event::PointerMoved(start), button(start, true)]);
        frame(&mut editor, egui::Modifiers::NONE, vec![egui::Event::PointerMoved(end)]);
        frame(&mut editor, egui::Modifiers::NONE, vec![button(end, false)]);
        let ids = |editor: &Editor| editor.diagram.models[0].physical_models[0].schema.tables[0]
            .columns.iter().map(|column| column.id).collect::<Vec<_>>();
        assert_eq!(ids(&editor), vec![900, 902, key, 901]);
        frame(&mut editor, egui::Modifiers::NONE, vec![egui::Event::Key {
            key: egui::Key::Delete, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert_eq!(ids(&editor), vec![key, 901]);
        editor.undo();
        assert_eq!(ids(&editor), vec![900, 902, key, 901]);
        editor.undo();
        assert_eq!(ids(&editor), vec![key, 900, 901, 902]);
    }
}

#[test]
fn column_drag_updates_physical_model_and_parent_history() {
    for columnar in [false, true] {
        let (_dir, mut editor) = fixture();
        let schema = &mut editor.diagram.models[0].physical_models[0].schema;
        schema.tables[1].x = 500.0;
        let key = schema.tables[0].columns[0].id;
        for (id, name) in [(900, "a"), (901, "b")] {
            let mut column = schema.tables[0].columns[0].clone();
            column.id = id;
            column.name = name.into();
            column.primary_key = false;
            schema.tables[0].columns.push(column);
        }
        editor.open_physical(0, 0);
        editor.open_physical_columnar(0, 0);
        if !columnar { editor.open_physical(0, 0); }
        editor.reset_history();
        let ctx = egui::Context::default();
        crate::editor::tests::click_command(&mut editor, &ctx, 1);
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
            events, ..Default::default()
        }, |root| {
            editor.show_active_tab(root);
            editor.capture_history(root.ctx());
        });
        frame(&mut editor, vec![]);
        let point = |editor: &mut Editor, column: u64, offset: f32| {
            let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
            let table = &child.diagram.tables[0];
            let (row, column) = canvas::ordered_columns(table).enumerate()
                .find(|(_, item)| item.id == column).unwrap();
            let position = if columnar {
                Vec2::from(child.diagram.columnar_positions[&table.id])
            } else {
                Vec2::new(table.x, table.y)
            };
            child.zoom.viewport_rect.min - child.zoom.offset
                + (position + Vec2::new(80.0, canvas::column_row_y(row, column.primary_key) + offset)) * child.zoom.scale
        };
        let drag = |editor: &mut Editor, start, end| {
            let button = |pos, pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            };
            frame(editor, vec![egui::Event::PointerMoved(start), button(start, true)]);
            frame(editor, vec![egui::Event::PointerMoved(end)]);
            assert!(editor.physical_editor_mut(0, 0, columnar).unwrap().column_drag.is_some());
            frame(editor, vec![button(end, false)]);
            assert!(editor.error.is_none());
        };
        let ids = |editor: &Editor| editor.diagram.models[0].physical_models[0].schema.tables[0]
            .columns.iter().map(|column| column.id).collect::<Vec<_>>();
        let start = point(&mut editor, 901, 0.0);
        let end = point(&mut editor, 900, -6.0);
        drag(&mut editor, start, end);
        assert_eq!(ids(&editor), vec![key, 901, 900]);
        let start = point(&mut editor, 900, 0.0);
        let end = point(&mut editor, key, -6.0);
        drag(&mut editor, start, end);
        assert_eq!(ids(&editor), vec![900, key, 901]);
        assert!(editor.diagram.models[0].physical_models[0].schema.tables[0].columns[0].primary_key);
        assert_eq!(editor.physical_editor_mut(0, 0, !columnar).unwrap().diagram.tables[0]
            .columns.iter().map(|column| column.id).collect::<Vec<_>>(), vec![900, key, 901]);
        editor.undo();
        assert_eq!(ids(&editor), vec![key, 901, 900]);
        editor.undo();
        assert_eq!(ids(&editor), vec![key, 900, 901]);
        editor.redo();
        assert_eq!(ids(&editor), vec![key, 901, 900]);
    }
}

#[test]
fn physical_header_paste_uses_shared_history_and_parent_undo() {
    for columnar in [false, true] {
        let (_dir, mut editor) = fixture();
        editor.diagram.models[0].physical_models[0].schema.tables[1].x = 300.0;
        let source = editor.diagram.tables[0].id;
        let source_column = editor.diagram.tables[0].columns[0].id;
        editor.diagram.tables[0].columns[0].name = "Reusable".into();
        editor.selected = Some(source);
        editor.selected_tables = HashSet::from([source]);
        editor.selected_column = Some((source, source_column));
        editor.remember_diagram_clipboard(editor.copy_selected_columns().unwrap().unwrap()).unwrap();
        if columnar { editor.open_physical_columnar(0, 0); } else { editor.open_physical(0, 0); }
        editor.physical_editor_mut(0, 0, columnar).unwrap().set_tool(Tool::ColumnSelect);
        editor.reset_history();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
            events, ..Default::default()
        }, |root| {
            editor.show_active_tab(root);
            editor.capture_history(root.ctx());
        });
        frame(&mut editor, vec![]);
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        let table = &child.diagram.tables[0];
        let position = if columnar { Vec2::from(child.diagram.columnar_positions[&table.id]) }
            else { Vec2::new(table.x, table.y) };
        let header = child.zoom.viewport_rect.min - child.zoom.offset
            + (position + Vec2::new(80.0, 12.0)) * child.zoom.scale;
        let button = |pos, button, pressed| egui::Event::PointerButton {
            pos, button, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(header), button(header, egui::PointerButton::Secondary, true)]);
        frame(&mut editor, vec![button(header, egui::PointerButton::Secondary, false)]);
        let output = frame(&mut editor, vec![]);
        let pos = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Paste columns" => Some(text.pos + text.galley.size() / 2.0),
            _ => None,
        }).unwrap_or_else(|| panic!("physical header paste menu, columnar={columnar}, header={header:?}"));
        frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(pos, egui::PointerButton::Primary, true)]);
        frame(&mut editor, vec![button(pos, egui::PointerButton::Primary, false)]);
        assert!(editor.error.is_none(), "{:?}", editor.error);
        assert_eq!(editor.diagram.models[0].physical_models[0].schema.tables[0].columns.last().unwrap().name, "Reusable");
        editor.undo();
        assert!(!editor.diagram.models[0].physical_models[0].schema.tables[0].columns.iter().any(|column| column.name == "Reusable"));
        editor.redo();
        assert_eq!(editor.diagram.models[0].physical_models[0].schema.tables[0].columns.last().unwrap().name, "Reusable");
    }
}

#[test]
fn logical_table_update_synchronizes_only_the_selected_table_and_preserves_compatible_types() {
    let (dir, mut editor) = fixture();
    editor.physical_model_mapping_preset = crate::storage::TypeMappingPreset::Us;
    let logical = &mut editor.diagram.models[0].logical.tables[0];
    let mut text = logical.columns[0].clone();
    text.id = 800;
    text.name = "text_value".into();
    text.data_type = "TEXT".into();
    text.length = Some(12);
    text.primary_key = false;
    text.nullable = true;
    logical.columns.push(text.clone());
    let mut incompatible = text.clone();
    incompatible.id = 801;
    incompatible.name = "retyped".into();
    incompatible.length = None;
    logical.columns.push(incompatible.clone());
    let mut sized = text.clone();
    sized.id = 803;
    sized.name = "sized".into();
    logical.columns.push(sized.clone());
    let mut added = text.clone();
    added.id = 900;
    added.name = "added".into();
    logical.columns.push(added);
    let physical = &mut editor.diagram.models[0].physical_models[0].schema;
    physical.tables[0].columns[0].data_type = "int".into();
    text.data_type = "varchar".into();
    text.length = None;
    text.nullable = false;
    physical.tables[0].columns.push(text);
    incompatible.data_type = "int".into();
    physical.tables[0].columns.push(incompatible);
    sized.data_type = "nvarchar(20)".into();
    sized.length = None;
    physical.tables[0].columns.push(sized);
    let mut extra = physical.tables[0].columns[0].clone();
    extra.id = 802;
    extra.name = "physical_only".into();
    extra.primary_key = false;
    physical.tables[0].columns.push(extra);
    physical.relationships[0].to_column = 802;
    let mut other_extra = physical.tables[1].columns[0].clone();
    other_extra.id = 900;
    other_extra.name = "other_extra".into();
    physical.tables[1].columns.push(other_extra);
    let untouched = physical.tables[1].clone();
    editor.open_physical(0, 0);
    let child = editor.physical_editor_mut(0, 0, false).unwrap();
    let id = child.diagram.tables[0].id;
    assert_eq!(child.logical_table_update_label(&child.diagram.tables[0]), ("Update from logical", true));
    child.update_table_from_logical(id).unwrap();
    let table = &child.diagram.tables[0];
    assert_eq!(table.columns.iter().find(|c| c.name == "text_value").unwrap().data_type, "varchar(12)");
    assert!(table.columns.iter().find(|c| c.name == "text_value").unwrap().nullable);
    assert_eq!(table.columns.iter().find(|c| c.name == "retyped").unwrap().data_type, "varchar(max)");
    assert_eq!(table.columns.iter().find(|c| c.name == "sized").unwrap().data_type, "nvarchar(20)");
    assert!(!table.columns.iter().any(|c| c.name == "physical_only"));
    assert_ne!(table.columns.iter().find(|c| c.name == "added").unwrap().id, 900);
    assert!(child.diagram.tables[1] == untouched);
    assert!(child.diagram.relationships.is_empty());
    assert_eq!(child.logical_table_update_label(table), ("Update from logical (match)", false));
    let before = child.diagram.clone();
    child.update_table_from_logical(id).unwrap();
    assert!(child.diagram.tables == before.tables);
    assert!(child.diagram.relationships == before.relationships);
    assert_eq!(child.diagram.next_id, before.next_id);
    editor.sync_physical_editor(0, 0, false);
    let path = dir.path().join("collision.json");
    editor.save_diagram(&path).unwrap();
    let mut reopened = Editor::new(Ok(dir.path().join("reopened-settings.json")));
    reopened.diagram = crate::storage::load_diagram(&path).unwrap();
    reopened.open_physical(0, 0);
    let child = reopened.physical_editor_mut(0, 0, false).unwrap();
    assert_eq!(child.logical_table_update_label(&child.diagram.tables[0]), ("Update from logical (match)", false));
}

#[test]
fn logical_table_update_matches_unsized_text_and_binary_when_logical_sizes_are_blank() {
    let (_dir, mut editor) = fixture();
    editor.physical_model_mapping_preset = crate::storage::TypeMappingPreset::Us;
    let model = &mut editor.diagram.models[0];
    model.physical_models[0].schema.tables[0].columns[0].data_type = "int".into();
    model.physical_models[0].schema.tables[0].columns[0].length = None;
    for column in &mut model.physical_models[0].schema.tables[1].columns {
        column.data_type = "int".into();
    }
    for (id, name, logical_type, native_type) in [
        (800, "text_value", "TEXT", "varchar"),
        (801, "binary_value", "BINARY", "varbinary"),
    ] {
        let mut column = model.logical.tables[0].columns[0].clone();
        column.id = id;
        column.name = name.into();
        column.data_type = logical_type.into();
        column.length = None;
        column.primary_key = false;
        model.logical.tables[0].columns.push(column.clone());
        column.data_type = native_type.into();
        model.physical_models[0].schema.tables[0].columns.push(column);
    }
    assert_eq!(editor.physical_model_update_label(0, 0), ("Update from logical model (match)", false));
    editor.open_physical(0, 0);
    let child = editor.physical_editor_mut(0, 0, false).unwrap();
    let table = &child.diagram.tables[0];
    assert_eq!(child.logical_table_update_label(table), ("Update from logical (match)", false));
    let id = table.id;
    child.update_table_from_logical(id).unwrap();
    assert_eq!(child.diagram.tables[0].columns[1].data_type, "varchar");
    assert_eq!(child.diagram.tables[0].columns[2].data_type, "varbinary");
    editor.diagram.models[0].logical.tables[0].columns[1].length = Some(25);
    assert_eq!(editor.physical_model_update_label(0, 0), ("Update from logical model", true));
    editor.update_physical_model_from_logical(0, 0).unwrap();
    assert_eq!(editor.diagram.models[0].physical_models[0].schema.tables[0].columns[1].data_type, "varchar(25)");
}

#[test]
fn physical_model_update_adds_tables_and_relationships_with_colliding_ids_and_is_idempotent() {
    let (dir, mut editor) = fixture();
    editor.physical_model_mapping_preset = crate::storage::TypeMappingPreset::Us;
    let model = &mut editor.diagram.models[0];
    model.physical_models[0].schema.tables[0].columns[0].data_type = "int".into();
    model.physical_models[0].schema.tables[0].columns[0].length = None;
    let mut extra = model.logical.tables[0].clone();
    extra.id = 900;
    extra.name = "PhysicalOnly".into();
    extra.columns[0].id = 901;
    extra.columns[0].data_type = "int".into();
    model.physical_models[0].schema.tables.push(extra);
    let mut added = model.logical.tables[0].clone();
    added.id = 900;
    added.name = "Added".into();
    added.columns[0].id = 902;
    added.columns[0].data_type = "TEXT".into();
    added.columns[0].length = Some(30);
    let target_table = model.logical.tables[0].id;
    let target_column = model.logical.tables[0].columns[0].id;
    model.logical.tables.push(added);
    model.logical.relationships.push(crate::diagram::Relationship {
        id: 901, from_table: 900, from_column: 902, to_table: target_table,
        to_column: target_column, foreign_key: None,
    });
    editor.open_physical(0, 0);
    editor.open_physical_columnar(0, 0);
    editor.reset_history();
    assert_eq!(editor.physical_model_update_label(0, 0), ("Update from logical model", true));
    editor.update_physical_model_from_logical(0, 0).unwrap();
    let physical = &editor.diagram.models[0].physical_models[0];
    let table = physical.schema.tables.iter().find(|table| table.name == "Added").unwrap();
    assert_ne!(table.id, 900);
    assert_eq!(physical.presentation.logical_table_sources.get(&table.id), Some(&900));
    assert!(table.columns[0].data_type.to_ascii_lowercase().starts_with("varchar"));
    let link = physical.schema.relationships.iter().find(|link| link.from_table == table.id).unwrap();
    assert_ne!(link.id, 901);
    assert_eq!(link.from_column, table.columns[0].id);
    assert!(physical.schema.tables.iter().any(|table| table.name == "PhysicalOnly"));
    assert_eq!(editor.physical_model_update_label(0, 0), ("Update from logical model (match)", false));
    let updated = physical.schema.clone();
    for columnar in [false, true] {
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        let table = child.diagram.tables.iter().find(|table| table.name == "Added").unwrap();
        assert_eq!(child.logical_table_update_label(table), ("Update from logical (match)", false));
    }
    let path = dir.path().join("model-update.json");
    editor.save_diagram(&path).unwrap();
    let mut restored = Editor::new(Ok(dir.path().join("other.json")));
    restored.load_diagram(&path).unwrap();
    assert_eq!(restored.physical_model_update_label(0, 0), ("Update from logical model (match)", false));
    editor.undo();
    assert!(!editor.diagram.models[0].physical_models[0].schema.tables.iter().any(|table| table.name == "Added"));
    editor.redo();
    assert!(editor.diagram.models[0].physical_models[0].schema == updated);
}

#[test]
fn physical_model_update_is_atomic_when_a_later_table_is_invalid() {
    let (_dir, mut editor) = fixture();
    let model = &mut editor.diagram.models[0];
    model.logical.tables[0].columns[0].data_type = "TEXT".into();
    model.logical.tables[1].columns[0].data_type = "UNSUPPORTED".into();
    let before = model.physical_models[0].clone();
    assert_eq!(editor.physical_model_update_label(0, 0), ("Update from logical model", true));
    assert!(editor.update_physical_model_from_logical(0, 0).is_err());
    assert!(editor.diagram.models[0].physical_models[0] == before);
}

#[test]
fn reverse_update_selected_tables_and_columns_is_scoped_and_undoable() {
    let (_dir, mut editor) = fixture();
    let model = &mut editor.diagram.models[0];
    let physical = &mut model.physical_models[0].schema.tables[0];
    physical.columns[0].data_type = "varchar(25)".into();
    physical.columns[0].length = None;
    let table_id = physical.id;
    let column_id = physical.columns[0].id;
    let mut extra = physical.columns[0].clone();
    extra.id = 800;
    extra.name = "extra".into();
    extra.primary_key = false;
    physical.columns.push(extra);
    let other = model.logical.tables[1].clone();
    let original_physical = model.physical_models[0].schema.clone();
    editor.reset_history();
    editor.reverse_update_columns(0, 0, HashSet::from([(table_id, column_id), (table_id, 800)])).unwrap();
    let table = &editor.diagram.models[0].logical.tables[0];
    assert_eq!(table.columns[0].data_type, "TEXT");
    assert_eq!(table.columns[0].length, Some(25));
    assert!(!table.columns.iter().any(|column| column.name == "extra"));
    assert!(editor.diagram.models[0].logical.tables[1] == other);
    assert!(editor.diagram.models[0].physical_models[0].schema == original_physical);
    editor.undo();
    assert_eq!(editor.diagram.models[0].logical.tables[0].columns[0].data_type, "INTEGER");
    editor.redo();
    editor.reverse_update_tables(0, 0, HashSet::from([table_id])).unwrap();
    assert!(editor.diagram.models[0].logical.tables[0].columns.iter().any(|column| column.name == "extra"));
    assert!(editor.diagram.models[0].logical.tables[1] == other);
}

#[test]
fn reverse_update_multiple_tables_skips_unmatched_and_is_atomic_on_error() {
    let (_dir, mut editor) = fixture();
    let model = &mut editor.diagram.models[0];
    let physical = &mut model.physical_models[0].schema;
    for table in &mut physical.tables {
        for column in &mut table.columns {
            column.data_type = "varchar(25)".into();
            column.length = None;
        }
    }
    let ids: HashSet<_> = physical.tables.iter().map(|table| table.id).collect();
    let mut unmatched = physical.tables[0].clone();
    unmatched.id = 900;
    unmatched.name = "unmatched".into();
    unmatched.columns[0].id = 901;
    physical.tables.push(unmatched);
    let mut selected = ids.clone();
    selected.insert(900);
    let before = model.logical.clone();
    physical.tables[1].columns[0].data_type = "geography".into();
    assert!(editor.reverse_update_tables(0, 0, selected.clone()).is_err());
    assert!(editor.diagram.models[0].logical == before);
    editor.diagram.models[0].physical_models[0].schema.tables[1].columns[0].data_type = "varchar(25)".into();
    editor.reset_history();
    editor.reverse_update_tables(0, 0, selected).unwrap();
    assert!(editor.diagram.models[0].logical.tables.iter()
        .all(|table| table.columns.iter().all(|column| column.data_type == "TEXT")));
    editor.undo();
    assert!(editor.diagram.models[0].logical == before);
}

#[test]
fn reverse_model_update_handles_id_collisions_relationships_and_persistence() {
    let (dir, mut editor) = fixture();
    let model = &mut editor.diagram.models[0];
    for table in &mut model.physical_models[0].schema.tables {
        for column in &mut table.columns {
            column.data_type = "int".into();
            column.length = None;
        }
    }
    let mut logical_only = model.logical.tables[0].clone();
    logical_only.id = 900;
    logical_only.name = "LogicalOnly".into();
    logical_only.columns[0].id = 901;
    model.logical.tables.push(logical_only);
    let mut added = model.physical_models[0].schema.tables[0].clone();
    added.id = 900;
    added.name = "PhysicalOnly".into();
    added.columns[0].id = 902;
    let target_table = model.physical_models[0].schema.tables[0].id;
    let target_column = model.physical_models[0].schema.tables[0].columns[0].id;
    model.physical_models[0].schema.relationships.push(crate::diagram::Relationship {
        id: 901, from_table: 900, from_column: 902, to_table: target_table,
        to_column: target_column, foreign_key: None,
    });
    model.physical_models[0].schema.tables.push(added);
    editor.reset_history();
    assert!(editor.reverse_update_model_label(0, 0).1);
    editor.reverse_update_model(0, 0).unwrap();
    let model = &editor.diagram.models[0];
    let added = model.logical.tables.iter().find(|table| table.name == "PhysicalOnly").unwrap();
    assert_ne!(added.id, 900);
    assert_eq!(model.physical_models[0].presentation.logical_table_sources.get(&900), Some(&added.id));
    assert!(model.logical.tables.iter().any(|table| table.name == "LogicalOnly"));
    assert!(model.logical.relationships.iter().any(|link| link.from_table == added.id && link.from_column == added.columns[0].id));
    assert_eq!(editor.reverse_update_model_label(0, 0), ("Update logical from physical model (match)", false));
    let path = dir.path().join("reverse.json");
    editor.save_diagram(&path).unwrap();
    let mut restored = Editor::new(Ok(dir.path().join("other.json")));
    restored.load_diagram(&path).unwrap();
    assert!(!restored.reverse_update_model_label(0, 0).1);
    editor.undo();
    assert!(!editor.diagram.models[0].logical.tables.iter().any(|table| table.name == "PhysicalOnly"));
    editor.redo();
    assert!(editor.diagram.models[0].logical.tables.iter().any(|table| table.name == "PhysicalOnly"));
}

#[test]
fn reverse_model_update_is_atomic_on_unmappable_native_type() {
    let (_dir, mut editor) = fixture();
    let physical = &mut editor.diagram.models[0].physical_models[0].schema;
    physical.tables[0].columns[0].data_type = "int".into();
    physical.tables[0].columns[0].length = None;
    physical.tables[1].columns[0].data_type = "geography".into();
    let before = editor.diagram.models[0].logical.clone();
    assert!(editor.reverse_update_model(0, 0).is_err());
    assert!(editor.diagram.models[0].logical == before);
}

#[test]
fn reverse_update_preserves_compatible_logical_types_and_fills_decimal_precision() {
    let (_dir, mut editor) = fixture();
    let model = &mut editor.diagram.models[0];
    model.physical_models[0].dbms = Some(Dbms::Sqlite);
    let logical = &mut model.logical.tables[0];
    logical.columns[0].data_type = "BOOLEAN".into();
    let mut decimal = logical.columns[0].clone();
    decimal.id = 800;
    decimal.name = "amount".into();
    decimal.data_type = "DECIMAL".into();
    decimal.primary_key = false;
    logical.columns.push(decimal.clone());
    let physical = &mut model.physical_models[0].schema.tables[0];
    physical.columns[0].data_type = "INTEGER".into();
    physical.columns[0].length = None;
    decimal.data_type = "NUMERIC(14,3)".into();
    physical.columns.push(decimal);
    let table = physical.id;
    let first = physical.columns[0].id;
    editor.reverse_update_columns(0, 0, HashSet::from([(table, first), (table, 800)])).unwrap();
    let columns = &editor.diagram.models[0].logical.tables[0].columns;
    assert_eq!(columns[0].data_type, "BOOLEAN");
    assert_eq!(columns[1].data_type, "DECIMAL(14,3)");
}

#[test]
fn reverse_update_uses_database_import_mappings_for_new_logical_types() {
    for (dbms, native, expected) in [
        (Dbms::SqlServer, "money", "DECIMAL(19,4)"),
        (Dbms::Sqlite, "INTEGER", "INTEGER"),
        (Dbms::MySql, "BIT", "TEXT"),
        (Dbms::MySql, "int unsigned", "INTEGER"),
        (Dbms::MySql, "decimal(12,2) unsigned", "DECIMAL(12,2)"),
        (Dbms::Access, "DATETIME", "DATETIME"),
        (Dbms::PostgreSql, "jsonb", "TEXT"),
        (Dbms::ClickHouse, "Int8", "INTEGER"),
    ] {
        let (_dir, mut editor) = fixture();
        let model = &mut editor.diagram.models[0];
        model.logical.tables[0].columns[0].data_type = "BINARY".into();
        let physical = &mut model.physical_models[0];
        physical.dbms = Some(dbms);
        physical.schema.tables[0].columns[0].data_type = native.into();
        physical.schema.tables[0].columns[0].length = None;
        let table = physical.schema.tables[0].id;
        let column = physical.schema.tables[0].columns[0].id;
        editor.reverse_update_columns(0, 0, HashSet::from([(table, column)])).unwrap();
        assert_eq!(editor.diagram.models[0].logical.tables[0].columns[0].data_type, expected, "{dbms:?}");
    }
}

#[test]
fn reverse_update_uses_current_native_types_and_row_version_metadata() {
    let (_dir, mut editor) = fixture();
    let model = &mut editor.diagram.models[0];
    let table = &mut model.physical_models[0].schema.tables[0];
    table.columns[0].data_type = "[dbo].[Name]".into();
    table.columns[0].length = None;
    table.native = Some(crate::ddl::metadata::TableDefinition {
        original_columns: table.columns.clone(),
        columns: [(table.columns[0].name.clone(), crate::ddl::metadata::ColumnDefinition {
            alias_base_type: Some("nvarchar(50)".into()),
            alias_length: Some(50),
            ..Default::default()
        })].into(),
        ..Default::default()
    });
    let table_id = table.id;
    let column_id = table.columns[0].id;
    editor.reverse_update_columns(0, 0, HashSet::from([(table_id, column_id)])).unwrap();
    assert_eq!(editor.diagram.models[0].logical.tables[0].columns[0].data_type, "TEXT");
    assert_eq!(editor.diagram.models[0].logical.tables[0].columns[0].length, Some(50));
    editor.diagram.models[0].physical_models[0].schema.tables[0].columns[0].data_type = "int".into();
    editor.reverse_update_columns(0, 0, HashSet::from([(table_id, column_id)])).unwrap();
    assert_eq!(editor.diagram.models[0].logical.tables[0].columns[0].data_type, "INTEGER");
    editor.diagram.models[0].physical_models[0].schema.tables[0].columns[0].primary_key = false;
    editor.diagram.models[0].physical_models[0].schema.tables[0].row_version_columns.insert(column_id);
    editor.reverse_update_columns(0, 0, HashSet::from([(table_id, column_id)])).unwrap();
    assert_eq!(editor.diagram.models[0].logical.tables[0].columns[0].data_type, "ROWVERSION");
}

#[test]
fn reverse_model_update_targets_live_design_and_preserves_other_physical_models() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.add_table();
    editor.create_physical_models_from_design(&[Dbms::SqlServer, Dbms::Sqlite]).unwrap();
    let physical = &mut editor.diagram.models[0].physical_models[0].schema.tables[0].columns[0];
    physical.data_type = "varchar(25)".into();
    physical.length = None;
    let other = editor.diagram.models[0].physical_models[1].schema.clone();
    editor.open_physical(0, 0);
    editor.open_physical_columnar(0, 0);
    editor.reset_history();
    editor.reverse_update_model(0, 0).unwrap();
    assert_eq!(editor.diagram.tables[0].columns[0].data_type, "TEXT");
    assert_eq!(editor.diagram.tables[0].columns[0].length, Some(25));
    assert!(editor.diagram.models[0].physical_models[1].schema == other);
    for columnar in [false, true] {
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        assert_eq!(child.physical_logical_tables[0].columns[0].data_type, "TEXT");
    }
    editor.undo();
    assert_eq!(editor.diagram.tables[0].columns[0].data_type, "INTEGER");
    editor.redo();
    assert_eq!(editor.diagram.tables[0].columns[0].data_type, "TEXT");
}

#[test]
fn reverse_model_update_adds_complete_composite_relationships() {
    let (_dir, mut editor) = fixture();
    let model = &mut editor.diagram.models[0];
    for (index, id) in [810, 811].into_iter().enumerate() {
        for column in &mut model.physical_models[0].schema.tables[index].columns {
            column.data_type = "int".into();
            column.length = None;
        }
        let mut column = model.logical.tables[index].columns[0].clone();
        column.id = id;
        column.name = "second".into();
        model.logical.tables[index].columns.push(column.clone());
        column.data_type = "int".into();
        model.physical_models[0].schema.tables[index].columns.push(column);
    }
    let mut first = model.physical_models[0].schema.relationships[0].clone();
    first.foreign_key = Some(crate::diagram::ForeignKeyPart {
        group: "fk_pair".into(), ordinal: 0, count: 2,
        from_table: first.from_table, from_column: first.from_column,
        to_table: first.to_table, to_column: first.to_column, show_multiple_connectors: false,
    });
    let mut second = first.clone();
    second.id = 812;
    second.from_column = model.physical_models[0].schema.tables.iter().find(|table| table.id == first.from_table).unwrap().columns.last().unwrap().id;
    second.to_column = model.physical_models[0].schema.tables.iter().find(|table| table.id == first.to_table).unwrap().columns.last().unwrap().id;
    let part = second.foreign_key.as_mut().unwrap();
    part.ordinal = 1;
    part.from_column = second.from_column;
    part.to_column = second.to_column;
    model.physical_models[0].schema.relationships = vec![first.clone(), second];
    model.logical.relationships = vec![first];
    editor.reverse_update_model(0, 0).unwrap();
    let schema = &editor.diagram.models[0].logical;
    assert_eq!(schema.relationships.len(), 2);
    assert_eq!(crate::diagram::composite_relationship_groups(&schema.tables, &schema.relationships).len(), 1);
    assert!(!editor.reverse_update_model_label(0, 0).1);
}

#[test]
fn reverse_update_table_menu_updates_the_logical_model_in_both_layouts() {
    for columnar in [false, true] {
        let (_dir, mut editor) = fixture();
        editor.diagram.models[0].physical_models[0].schema.tables[1].x = 300.0;
        editor.diagram.models[0].physical_models[0].schema.tables[0].columns[0].data_type = "varchar(25)".into();
        editor.diagram.models[0].physical_models[0].schema.tables[0].columns[0].length = None;
        if columnar { editor.open_physical_columnar(0, 0); } else { editor.open_physical(0, 0); }
        editor.reset_history();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
            events, ..Default::default()
        }, |root| editor.show_active_tab(root));
        frame(&mut editor, vec![]);
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        let table = &child.diagram.tables[0];
        let position = if columnar { Vec2::from(child.diagram.columnar_positions[&table.id]) }
            else { Vec2::new(table.x, table.y) };
        let header = child.zoom.viewport_rect.min - child.zoom.offset
            + (position + Vec2::new(80.0, 12.0)) * child.zoom.scale;
        let button = |pos, button, pressed| egui::Event::PointerButton {
            pos, button, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(header), button(header, egui::PointerButton::Secondary, true)]);
        frame(&mut editor, vec![button(header, egui::PointerButton::Secondary, false)]);
        let output = frame(&mut editor, vec![]);
        let pos = visible_canvas_text(&output, "Update logical from physical").unwrap() + Vec2::new(10.0, 5.0);
        frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(pos, egui::PointerButton::Primary, true)]);
        frame(&mut editor, vec![button(pos, egui::PointerButton::Primary, false)]);
        assert!(editor.error.is_none());
        assert_eq!(editor.diagram.models[0].logical.tables[0].columns[0].data_type, "TEXT");
        assert_eq!(editor.diagram.models[0].logical.tables[0].columns[0].length, Some(25));
        assert_eq!(editor.diagram.models[0].physical_models[0].schema.tables[0].columns[0].data_type, "varchar(25)");
        editor.undo();
        assert_eq!(editor.diagram.models[0].logical.tables[0].columns[0].data_type, "INTEGER");
    }
}

#[test]
fn reverse_update_column_menu_applies_selected_columns_and_skips_unmatched() {
    for columnar in [false, true] {
        let (_dir, mut editor) = fixture();
        let model = &mut editor.diagram.models[0];
        model.physical_models[0].schema.tables[1].x = 300.0;
        let mut column = model.logical.tables[0].columns[0].clone();
        column.id = 800;
        column.name = "amount".into();
        column.data_type = "DECIMAL".into();
        column.primary_key = false;
        model.logical.tables[0].columns.push(column.clone());
        column.data_type = "numeric(12,2)".into();
        model.physical_models[0].schema.tables[0].columns.push(column.clone());
        column.id = 801;
        column.name = "physical_only".into();
        model.physical_models[0].schema.tables[0].columns.push(column);
        if columnar { editor.open_physical_columnar(0, 0); } else { editor.open_physical(0, 0); }
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        let table_id = child.diagram.tables[0].id;
        child.set_tool(Tool::ColumnSelect);
        child.selected = Some(table_id);
        child.selected_tables = HashSet::from([table_id]);
        child.selected_column = Some((table_id, 800));
        child.selected_columns = HashSet::from([(table_id, 800), (table_id, 801)]);
        editor.reset_history();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
            events, ..Default::default()
        }, |root| editor.show_active_tab(root));
        frame(&mut editor, vec![]);
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        let table = &child.diagram.tables[0];
        let position = if columnar { Vec2::from(child.diagram.columnar_positions[&table.id]) }
            else { Vec2::new(table.x, table.y) };
        let row_index = canvas::ordered_columns(table).position(|column| column.id == 801).unwrap();
        let row = child.zoom.viewport_rect.min - child.zoom.offset
            + (position + Vec2::new(80.0, canvas::column_row_y(row_index, false))) * child.zoom.scale;
        let button = |pos, button, pressed| egui::Event::PointerButton {
            pos, button, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(row), button(row, egui::PointerButton::Secondary, true)]);
        frame(&mut editor, vec![button(row, egui::PointerButton::Secondary, false)]);
        let output = frame(&mut editor, vec![]);
        let pos = visible_canvas_text(&output, "Update logical from physical (1 skipped)").unwrap_or_else(|| {
            let texts: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(format!("{} {:?} {:?}", text.galley.text(), text.pos, shape.clip_rect)),
                _ => None,
            }).collect();
            panic!("missing reverse action, columnar={columnar}: {texts:?}");
        }) + Vec2::new(10.0, 5.0);
        frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(pos, egui::PointerButton::Primary, true)]);
        frame(&mut editor, vec![button(pos, egui::PointerButton::Primary, false)]);
        assert!(editor.error.is_none());
        let table = &editor.diagram.models[0].logical.tables[0];
        assert_eq!(table.columns.iter().find(|column| column.id == 800).unwrap().data_type, "DECIMAL(12,2)");
        assert!(!table.columns.iter().any(|column| column.id == 801));
        editor.undo();
        assert_eq!(editor.diagram.models[0].logical.tables[0].columns.iter().find(|column| column.id == 800).unwrap().data_type, "DECIMAL");
    }
}

#[test]
fn physical_model_update_removes_only_obsolete_columns_and_their_relationships() {
    let (_dir, mut editor) = fixture();
    let model = &mut editor.diagram.models[0];
    let physical = &mut model.physical_models[0].schema;
    for table in &mut physical.tables {
        for column in &mut table.columns {
            column.data_type = "int".into();
            column.length = None;
        }
    }
    let mut obsolete = physical.tables[0].columns[0].clone();
    obsolete.id = 810;
    obsolete.name = "obsolete".into();
    physical.tables[0].columns.push(obsolete);
    let mut physical_only = physical.relationships[0].clone();
    physical_only.id = 811;
    physical_only.to_column = 810;
    physical.relationships.push(physical_only);
    let original_x = physical.tables[0].x;
    let preserved_relationship = physical.relationships[0].clone();
    editor.update_physical_model_from_logical(0, 0).unwrap();
    let schema = &editor.diagram.models[0].physical_models[0].schema;
    assert!(!schema.tables[0].columns.iter().any(|column| column.id == 810));
    assert!(!schema.relationships.iter().any(|link| link.id == 811));
    assert!(schema.relationships.contains(&preserved_relationship));
    assert_eq!(schema.tables[0].x, original_x);
    assert_eq!(editor.physical_model_update_label(0, 0), ("Update from logical model (match)", false));
}

#[test]
fn physical_model_update_completes_composite_relationships_without_duplicate_parts() {
    let (_dir, mut editor) = fixture();
    let model = &mut editor.diagram.models[0];
    for (index, id) in [810, 811].into_iter().enumerate() {
        for column in &mut model.physical_models[0].schema.tables[index].columns {
            column.data_type = "int".into();
            column.length = None;
        }
        let mut column = model.logical.tables[index].columns[0].clone();
        column.id = id;
        column.name = "second".into();
        model.logical.tables[index].columns.push(column.clone());
        column.data_type = "int".into();
        model.physical_models[0].schema.tables[index].columns.push(column);
    }
    let mut first = model.logical.relationships[0].clone();
    first.foreign_key = Some(crate::diagram::ForeignKeyPart {
        group: "fk_pair".into(), ordinal: 0, count: 2,
        from_table: first.from_table, from_column: first.from_column,
        to_table: first.to_table, to_column: first.to_column, show_multiple_connectors: false,
    });
    let mut second = first.clone();
    second.id = 812;
    second.from_column = model.logical.tables.iter().find(|table| table.id == first.from_table).unwrap().columns.last().unwrap().id;
    second.to_column = model.logical.tables.iter().find(|table| table.id == first.to_table).unwrap().columns.last().unwrap().id;
    let part = second.foreign_key.as_mut().unwrap();
    part.ordinal = 1;
    part.from_column = second.from_column;
    part.to_column = second.to_column;
    model.logical.relationships = vec![first.clone(), second];
    model.physical_models[0].schema.relationships = vec![first];
    editor.update_physical_model_from_logical(0, 0).unwrap();
    let schema = &editor.diagram.models[0].physical_models[0].schema;
    assert_eq!(schema.relationships.len(), 2);
    assert_eq!(crate::diagram::composite_relationship_groups(&schema.tables, &schema.relationships).len(), 1);
    assert_eq!(editor.physical_model_update_label(0, 0), ("Update from logical model (match)", false));
}

#[test]
fn logical_table_update_menu_states_and_parent_undo() {
    for columnar in [false, true] {
        let (dir, mut editor) = fixture();
        editor.diagram.models[0].physical_models[0].schema.tables[1].x = 300.0;
        editor.diagram.models[0].physical_models[0].schema.tables[0].columns[0].data_type = "int".into();
        let mut added = editor.diagram.models[0].logical.tables[0].columns[0].clone();
        added.id = 800;
        added.name = "new_value".into();
        added.primary_key = false;
        editor.diagram.models[0].logical.tables[0].columns.push(added);
        if columnar { editor.open_physical_columnar(0, 0); } else { editor.open_physical(0, 0); }
        editor.reset_history();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
            events, ..Default::default()
        }, |root| {
            editor.show_active_tab(root);
            editor.capture_history(root.ctx());
        });
        frame(&mut editor, vec![]);
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        let table = &child.diagram.tables[0];
        let position = if columnar { Vec2::from(child.diagram.columnar_positions[&table.id]) }
            else { Vec2::new(table.x, table.y) };
        let header = child.zoom.viewport_rect.min - child.zoom.offset
            + (position + Vec2::new(80.0, 12.0)) * child.zoom.scale;
        let button = |pos, button, pressed| egui::Event::PointerButton {
            pos, button, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(header), button(header, egui::PointerButton::Secondary, true)]);
        frame(&mut editor, vec![button(header, egui::PointerButton::Secondary, false)]);
        let output = frame(&mut editor, vec![]);
        let pos = visible_canvas_text(&output, "Update from logical").unwrap() + Vec2::new(10.0, 5.0);
        frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(pos, egui::PointerButton::Primary, true)]);
        frame(&mut editor, vec![button(pos, egui::PointerButton::Primary, false)]);
        assert!(editor.error.is_none());
        assert!(editor.diagram.models[0].physical_models[0].schema.tables[0].columns.iter().any(|c| c.name == "new_value"));
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        assert_eq!(child.logical_table_update_label(&child.diagram.tables[0]), ("Update from logical (match)", false));
        let mut unrelated = child.diagram.tables[0].clone();
        unrelated.id = 9999;
        assert_eq!(child.logical_table_update_label(&unrelated), ("Update from logical (non)", false));
        let table = &child.diagram.tables[0];
        let position = if columnar { Vec2::from(child.diagram.columnar_positions[&table.id]) }
            else { Vec2::new(table.x, table.y) };
        let header = child.zoom.viewport_rect.min - child.zoom.offset
            + (position + Vec2::new(80.0, 12.0)) * child.zoom.scale;
        frame(&mut editor, vec![]);
        frame(&mut editor, vec![]);
        frame(&mut editor, vec![egui::Event::PointerMoved(header), button(header, egui::PointerButton::Secondary, true)]);
        frame(&mut editor, vec![button(header, egui::PointerButton::Secondary, false)]);
        let output = frame(&mut editor, vec![]);
        let disabled = visible_canvas_text(&output, "Update from logical (match)").unwrap_or_else(|| {
            let texts: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(format!("{} {:?}", text.galley.text(), text.pos)), _ => None,
            }).collect();
            panic!("missing match menu, columnar={columnar}, header={header:?}, texts={texts:?}");
        }) + Vec2::new(10.0, 5.0);
        frame(&mut editor, vec![egui::Event::PointerMoved(disabled), button(disabled, egui::PointerButton::Primary, true)]);
        let output = frame(&mut editor, vec![button(disabled, egui::PointerButton::Primary, false)]);
        assert!(visible_canvas_text(&output, "Update from logical (match)").is_some());
        editor.undo();
        assert!(!editor.diagram.models[0].physical_models[0].schema.tables[0].columns.iter().any(|c| c.name == "new_value"));
        editor.redo();
        assert!(editor.diagram.models[0].physical_models[0].schema.tables[0].columns.iter().any(|c| c.name == "new_value"));
        let path = dir.path().join("updated.json");
        editor.save_diagram(&path).unwrap();
        let saved = crate::storage::load_diagram(&path).unwrap();
        assert!(saved.models[0].physical_models[0].schema.tables[0].columns.iter().any(|c| c.name == "new_value"));
    }
}

#[test]
fn logical_table_update_fails_atomically_when_column_deletion_is_blocked() {
    let (_dir, mut editor) = fixture();
    let physical = &mut editor.diagram.models[0].physical_models[0].schema.tables[0];
    physical.columns[0].data_type = "int".into();
    physical.sync_key = true;
    let mut extra = physical.columns[0].clone();
    extra.id = 800;
    extra.name = "extra_key".into();
    physical.columns.push(extra);
    editor.open_physical(0, 0);
    let child = editor.physical_editor_mut(0, 0, false).unwrap();
    let before = child.diagram.tables.clone();
    let id = child.diagram.tables[0].id;
    assert!(child.update_table_from_logical(id).unwrap_err().contains("Sync key"));
    assert!(child.diagram.tables == before);
}

#[test]
fn logical_table_update_non_menu_is_disabled_without_a_counterpart() {
    for columnar in [false, true] {
        let (_dir, mut editor) = fixture();
        editor.diagram.models[0].physical_models[0].schema.tables[0].name = "physical_only".into();
        if columnar { editor.open_physical_columnar(0, 0); } else { editor.open_physical(0, 0); }
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
            events, ..Default::default()
        }, |root| editor.show_active_tab(root));
        frame(&mut editor, vec![]);
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        let table = &child.diagram.tables[0];
        let position = if columnar { Vec2::from(child.diagram.columnar_positions[&table.id]) }
            else { Vec2::new(table.x, table.y) };
        let header = child.zoom.viewport_rect.min - child.zoom.offset
            + (position + Vec2::new(80.0, 12.0)) * child.zoom.scale;
        let button = |pos, button, pressed| egui::Event::PointerButton {
            pos, button, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(header), button(header, egui::PointerButton::Secondary, true)]);
        frame(&mut editor, vec![button(header, egui::PointerButton::Secondary, false)]);
        let output = frame(&mut editor, vec![]);
        let disabled = visible_canvas_text(&output, "Update from logical (non)").unwrap() + Vec2::new(10.0, 5.0);
        frame(&mut editor, vec![egui::Event::PointerMoved(disabled), button(disabled, egui::PointerButton::Primary, true)]);
        let output = frame(&mut editor, vec![button(disabled, egui::PointerButton::Primary, false)]);
        assert!(visible_canvas_text(&output, "Update from logical (non)").is_some());
        assert!(editor.error.is_none());
    }
}

#[test]
fn logical_table_update_applies_to_selected_tables_and_undoes_together() {
    for (columnar, include_unrelated) in [(false, false), (false, true), (true, false), (true, true)] {
        let (dir, mut editor) = fixture();
        let model = &mut editor.diagram.models[0];
        for (index, id) in [800, 801].into_iter().enumerate() {
            let mut column = model.logical.tables[index].columns[0].clone();
            column.id = id;
            column.name = format!("added_{index}");
            column.primary_key = false;
            model.logical.tables[index].columns.push(column);
        }
        let physical = &mut model.physical_models[0].schema;
        physical.tables[1].x = 300.0;
        let mut unrelated = physical.tables[1].clone();
        unrelated.id = 900;
        unrelated.name = "physical_only".into();
        unrelated.x = 540.0;
        for (index, column) in unrelated.columns.iter_mut().enumerate() {
            column.id = 901 + index as u64;
        }
        physical.tables.push(unrelated.clone());
        model.physical_models[0].presentation.columnar_positions = physical.tables.iter()
            .map(|table| (table.id, [table.x, table.y])).collect();
        if columnar { editor.open_physical_columnar(0, 0); } else { editor.open_physical(0, 0); }
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        let count = if include_unrelated { 3 } else { 2 };
        let ids: HashSet<_> = child.diagram.tables[..count].iter().map(|table| table.id).collect();
        child.selected_tables = ids.clone();
        editor.reset_history();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
            events, ..Default::default()
        }, |root| {
            editor.show_active_tab(root);
            editor.capture_history(root.ctx());
        });
        frame(&mut editor, vec![]);
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        let clicked = if include_unrelated { 2 } else { 0 };
        let table = &child.diagram.tables[clicked];
        let position = if columnar { Vec2::from(child.diagram.columnar_positions[&table.id]) }
            else { Vec2::new(table.x, table.y) };
        let header = child.zoom.viewport_rect.min - child.zoom.offset
            + (position + Vec2::new(80.0, 12.0)) * child.zoom.scale;
        let button = |pos, button, pressed| egui::Event::PointerButton {
            pos, button, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(header), button(header, egui::PointerButton::Secondary, true)]);
        frame(&mut editor, vec![button(header, egui::PointerButton::Secondary, false)]);
        let output = frame(&mut editor, vec![]);
        let label = if include_unrelated { "Update from logical (1 skipped)" } else { "Update from logical" };
        let action = visible_canvas_text(&output, label).unwrap() + Vec2::new(10.0, 5.0);
        frame(&mut editor, vec![egui::Event::PointerMoved(action), button(action, egui::PointerButton::Primary, true)]);
        frame(&mut editor, vec![button(action, egui::PointerButton::Primary, false)]);
        assert!(editor.error.is_none(), "{:?}", editor.error);
        let tables = &editor.diagram.models[0].physical_models[0].schema.tables;
        for (index, table) in tables[..2].iter().enumerate() {
            assert!(table.columns.iter().any(|column| column.name == format!("added_{index}")));
        }
        assert!(tables[2] == unrelated);
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        assert_eq!(child.selected_tables, ids);
        let table = &child.diagram.tables[clicked];
        let position = if columnar { Vec2::from(child.diagram.columnar_positions[&table.id]) }
            else { Vec2::new(table.x, table.y) };
        let header = child.zoom.viewport_rect.min - child.zoom.offset
            + (position + Vec2::new(80.0, 12.0)) * child.zoom.scale;
        frame(&mut editor, vec![]);
        frame(&mut editor, vec![]);
        frame(&mut editor, vec![egui::Event::PointerMoved(header), button(header, egui::PointerButton::Secondary, true)]);
        frame(&mut editor, vec![button(header, egui::PointerButton::Secondary, false)]);
        let output = frame(&mut editor, vec![]);
        let disabled = visible_canvas_text(&output, "Update from logical (match)").unwrap() + Vec2::new(10.0, 5.0);
        frame(&mut editor, vec![egui::Event::PointerMoved(disabled), button(disabled, egui::PointerButton::Primary, true)]);
        let output = frame(&mut editor, vec![button(disabled, egui::PointerButton::Primary, false)]);
        assert!(visible_canvas_text(&output, "Update from logical (match)").is_some());
        editor.undo();
        let tables = &editor.diagram.models[0].physical_models[0].schema.tables;
        assert!(tables[..2].iter().all(|table| !table.columns.iter().any(|column| column.name.starts_with("added_"))));
        editor.redo();
        let tables = &editor.diagram.models[0].physical_models[0].schema.tables;
        assert!(tables[..2].iter().all(|table| table.columns.iter().any(|column| column.name.starts_with("added_"))));
        let path = dir.path().join("batch.json");
        editor.save_diagram(&path).unwrap();
        let saved = crate::storage::load_diagram(&path).unwrap();
        assert!(saved.models[0].physical_models[0].schema.tables[..2].iter()
            .all(|table| table.columns.iter().any(|column| column.name.starts_with("added_"))));
    }
}

#[test]
fn logical_table_update_selection_skips_nonmatching_tables_and_is_atomic_on_error() {
    let (_dir, mut editor) = fixture();
    let model = &mut editor.diagram.models[0];
    let mut added = model.logical.tables[0].columns[0].clone();
    added.id = 800;
    added.name = "added".into();
    added.primary_key = false;
    model.logical.tables[0].columns.push(added);
    let physical = &mut model.physical_models[0].schema;
    let mut unrelated = physical.tables[1].clone();
    unrelated.id = 900;
    unrelated.name = "physical_only".into();
    for (index, column) in unrelated.columns.iter_mut().enumerate() {
        column.id = 901 + index as u64;
    }
    physical.tables.push(unrelated.clone());
    physical.tables[1].sync_key = true;
    let mut extra_key = physical.tables[1].columns[0].clone();
    extra_key.id = 850;
    extra_key.name = "extra_key".into();
    physical.tables[1].columns.push(extra_key);
    editor.open_physical(0, 0);
    let child = editor.physical_editor_mut(0, 0, false).unwrap();
    let ids: HashSet<_> = child.diagram.tables.iter().map(|table| table.id).collect();
    let original = child.diagram.tables.clone();
    let relationships = child.diagram.relationships.clone();
    let next_id = child.diagram.next_id;
    let error = child.update_tables_from_logical(&ids).unwrap_err();
    assert!(error.contains("Sync key"), "{error}");
    assert!(child.diagram.tables == original);
    assert!(child.diagram.relationships == relationships);
    assert_eq!(child.diagram.next_id, next_id);
    child.diagram.tables[1].sync_key = false;
    child.update_tables_from_logical(&ids).unwrap();
    assert!(child.diagram.tables[0].columns.iter().any(|column| column.name == "added"));
    assert!(!child.diagram.tables[1].columns.iter().any(|column| column.name == "extra_key"));
    assert!(child.diagram.tables[2] == unrelated);
}

#[test]
fn logical_table_update_right_clicking_unselected_table_does_not_target_selection() {
    for columnar in [false, true] {
        let (_dir, mut editor) = fixture();
        let model = &mut editor.diagram.models[0];
        let physical = &mut model.physical_models[0];
        physical.schema.tables[1].x = 300.0;
        let mut unrelated = physical.schema.tables[1].clone();
        unrelated.id = 900;
        unrelated.name = "physical_only".into();
        unrelated.x = 540.0;
        for (index, column) in unrelated.columns.iter_mut().enumerate() {
            column.id = 901 + index as u64;
        }
        physical.schema.tables.push(unrelated);
        physical.presentation.columnar_positions = physical.schema.tables.iter()
            .map(|table| (table.id, [table.x, table.y])).collect();
        if columnar { editor.open_physical_columnar(0, 0); } else { editor.open_physical(0, 0); }
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        let selected: HashSet<_> = child.diagram.tables[..2].iter().map(|table| table.id).collect();
        child.selected_tables = selected.clone();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
            events, ..Default::default()
        }, |root| editor.show_active_tab(root));
        frame(&mut editor, vec![]);
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        let table = &child.diagram.tables[2];
        let position = if columnar { Vec2::from(child.diagram.columnar_positions[&table.id]) }
            else { Vec2::new(table.x, table.y) };
        let header = child.zoom.viewport_rect.min - child.zoom.offset
            + (position + Vec2::new(80.0, 12.0)) * child.zoom.scale;
        let button = |pressed| egui::Event::PointerButton {
            pos: header, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(header), button(true)]);
        frame(&mut editor, vec![button(false)]);
        let output = frame(&mut editor, vec![]);
        assert!(visible_canvas_text(&output, "Update from logical (non)").is_some());
        assert_eq!(editor.physical_editor_mut(0, 0, columnar).unwrap().selected_tables, selected);
    }
}

#[test]
fn logical_column_update_targets_selected_columns_and_reports_skipped() {
    for columnar in [false, true] {
        let (dir, mut editor) = fixture();
        editor.physical_model_mapping_preset = crate::storage::TypeMappingPreset::Us;
        let model = &mut editor.diagram.models[0];
        let template = model.logical.tables[0].columns[0].clone();
        for (id, name, data_type, length) in [
            (800, "alpha", "TEXT", Some(12)),
            (801, "beta", "DECIMAL(8,3)", None),
            (802, "gamma", "TEXT", Some(40)),
        ] {
            let mut column = template.clone();
            column.id = id;
            column.name = name.into();
            column.data_type = data_type.into();
            column.length = length;
            column.primary_key = false;
            model.logical.tables[0].columns.push(column.clone());
            column.data_type = if id == 801 { "numeric" } else { "varchar" }.into();
            column.length = None;
            model.physical_models[0].schema.tables[0].columns.push(column);
        }
        let physical = &mut model.physical_models[0].schema.tables[0];
        let mut extra = template;
        extra.id = 803;
        extra.name = "physical_only".into();
        extra.data_type = "int".into();
        extra.primary_key = false;
        physical.columns.push(extra);
        if columnar { editor.open_physical_columnar(0, 0); } else { editor.open_physical(0, 0); }
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        let table_id = child.diagram.tables[0].id;
        child.set_tool(Tool::ColumnSelect);
        child.selected = Some(table_id);
        child.selected_tables = HashSet::from([table_id]);
        child.selected_column = Some((table_id, 800));
        child.selected_columns = HashSet::from([(table_id, 800), (table_id, 801), (table_id, 803)]);
        editor.reset_history();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
            events, ..Default::default()
        }, |root| {
            editor.show_active_tab(root);
            editor.capture_history(root.ctx());
        });
        frame(&mut editor, vec![]);
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        let table = &child.diagram.tables[0];
        let position = if columnar { Vec2::from(child.diagram.columnar_positions[&table.id]) }
            else { Vec2::new(table.x, table.y) };
        let row_index = canvas::ordered_columns(table).position(|column| column.id == 803).unwrap();
        let row = child.zoom.viewport_rect.min - child.zoom.offset
            + (position + Vec2::new(80.0, canvas::column_row_y(row_index, false))) * child.zoom.scale;
        let button = |pos, button, pressed| egui::Event::PointerButton {
            pos, button, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(row), button(row, egui::PointerButton::Secondary, true)]);
        frame(&mut editor, vec![button(row, egui::PointerButton::Secondary, false)]);
        let output = frame(&mut editor, vec![]);
        let action = visible_canvas_text(&output, "Update from logical (1 skipped)").unwrap() + Vec2::new(10.0, 5.0);
        frame(&mut editor, vec![egui::Event::PointerMoved(action), button(action, egui::PointerButton::Primary, true)]);
        frame(&mut editor, vec![button(action, egui::PointerButton::Primary, false)]);
        assert!(editor.error.is_none(), "{:?}", editor.error);
        let table = &editor.diagram.models[0].physical_models[0].schema.tables[0];
        assert_eq!(table.columns.iter().find(|column| column.id == 800).unwrap().data_type, "varchar(12)");
        assert_eq!(table.columns.iter().find(|column| column.id == 801).unwrap().data_type, "numeric(8,3)");
        assert_eq!(table.columns.iter().find(|column| column.id == 802).unwrap().data_type, "varchar");
        assert!(table.columns.iter().any(|column| column.id == 803));
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        assert_eq!(child.selected_columns, HashSet::from([(table_id, 800), (table_id, 801), (table_id, 803)]));
        let table = &child.diagram.tables[0];
        let position = if columnar { Vec2::from(child.diagram.columnar_positions[&table.id]) }
            else { Vec2::new(table.x, table.y) };
        let row_index = canvas::ordered_columns(table).position(|column| column.id == 803).unwrap();
        let row = child.zoom.viewport_rect.min - child.zoom.offset
            + (position + Vec2::new(80.0, canvas::column_row_y(row_index, false))) * child.zoom.scale;
        frame(&mut editor, vec![]);
        frame(&mut editor, vec![]);
        frame(&mut editor, vec![egui::Event::PointerMoved(row), button(row, egui::PointerButton::Secondary, true)]);
        frame(&mut editor, vec![button(row, egui::PointerButton::Secondary, false)]);
        let output = frame(&mut editor, vec![]);
        let disabled = visible_canvas_text(&output, "Update from logical (match; 1 skipped)").unwrap()
            + Vec2::new(10.0, 5.0);
        frame(&mut editor, vec![egui::Event::PointerMoved(disabled), button(disabled, egui::PointerButton::Primary, true)]);
        let output = frame(&mut editor, vec![button(disabled, egui::PointerButton::Primary, false)]);
        assert!(visible_canvas_text(&output, "Update from logical (match; 1 skipped)").is_some());
        editor.undo();
        let table = &editor.diagram.models[0].physical_models[0].schema.tables[0];
        assert_eq!(table.columns.iter().find(|column| column.id == 800).unwrap().data_type, "varchar");
        assert_eq!(table.columns.iter().find(|column| column.id == 801).unwrap().data_type, "numeric");
        editor.redo();
        let path = dir.path().join("columns.json");
        editor.save_diagram(&path).unwrap();
        let saved = crate::storage::load_diagram(&path).unwrap();
        let table = &saved.models[0].physical_models[0].schema.tables[0];
        assert_eq!(table.columns.iter().find(|column| column.id == 800).unwrap().data_type, "varchar(12)");
        assert_eq!(table.columns.iter().find(|column| column.id == 802).unwrap().data_type, "varchar");
    }
}

#[test]
fn logical_column_update_ignores_unselected_invalid_types_and_is_atomic_on_error() {
    let (_dir, mut editor) = fixture();
    let model = &mut editor.diagram.models[0];
    let mut column = model.logical.tables[0].columns[0].clone();
    column.id = 800;
    column.name = "valid".into();
    column.data_type = "TEXT".into();
    column.length = Some(12);
    column.primary_key = false;
    model.logical.tables[0].columns.push(column.clone());
    column.data_type = "varchar".into();
    column.length = None;
    model.physical_models[0].schema.tables[0].columns.push(column.clone());
    column.id = 801;
    column.name = "invalid".into();
    column.data_type = "UNSUPPORTED".into();
    model.logical.tables[0].columns.push(column.clone());
    column.data_type = "int".into();
    model.physical_models[0].schema.tables[0].columns.push(column);
    editor.open_physical(0, 0);
    let child = editor.physical_editor_mut(0, 0, false).unwrap();
    let table = child.diagram.tables[0].id;
    let before = child.diagram.tables.clone();
    assert!(child.update_columns_from_logical(&HashSet::from([(table, 800), (table, 801)])).is_err());
    assert!(child.diagram.tables == before);
    child.update_columns_from_logical(&HashSet::from([(table, 800)])).unwrap();
    assert_eq!(child.diagram.tables[0].columns.iter().find(|column| column.id == 800).unwrap().data_type, "varchar(12)");
    assert_eq!(child.diagram.tables[0].columns.iter().find(|column| column.id == 801).unwrap().data_type, "int");
}

#[test]
fn logical_column_update_non_is_disabled_when_right_clicking_unselected_column() {
    for columnar in [false, true] {
        let (_dir, mut editor) = fixture();
        editor.diagram.models[0].physical_models[0].schema.tables[1].x = 300.0;
        let physical = &mut editor.diagram.models[0].physical_models[0].schema.tables[0];
        let mut extra = physical.columns[0].clone();
        extra.id = 800;
        extra.name = "physical_only".into();
        extra.primary_key = false;
        physical.columns.push(extra.clone());
        extra.name = "logical_only".into();
        extra.data_type = "INTEGER".into();
        extra.length = None;
        editor.diagram.models[0].logical.tables[0].columns.push(extra);
        if columnar { editor.open_physical_columnar(0, 0); } else { editor.open_physical(0, 0); }
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        child.set_tool(Tool::ColumnSelect);
        let table_id = child.diagram.tables[0].id;
        let first = child.diagram.tables[0].columns[0].id;
        child.selected = Some(table_id);
        child.selected_tables = HashSet::from([table_id]);
        child.selected_column = Some((table_id, first));
        child.selected_columns = HashSet::from([(table_id, first)]);
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
            events, ..Default::default()
        }, |root| editor.show_active_tab(root));
        frame(&mut editor, vec![]);
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        let table = &child.diagram.tables[0];
        let position = if columnar { Vec2::from(child.diagram.columnar_positions[&table.id]) }
            else { Vec2::new(table.x, table.y) };
        let row_index = canvas::ordered_columns(table).position(|column| column.id == 800).unwrap();
        let row = child.zoom.viewport_rect.min - child.zoom.offset
            + (position + Vec2::new(80.0, canvas::column_row_y(row_index, false))) * child.zoom.scale;
        let button = |pos, button, pressed| egui::Event::PointerButton {
            pos, button, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(row), button(row, egui::PointerButton::Secondary, true)]);
        frame(&mut editor, vec![button(row, egui::PointerButton::Secondary, false)]);
        let output = frame(&mut editor, vec![]);
        let disabled = visible_canvas_text(&output, "Update from logical (non)").unwrap_or_else(|| {
            let texts: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(format!("{} {:?}", text.galley.text(), text.pos)), _ => None,
            }).collect();
            panic!("missing column menu, columnar={columnar}, row={row:?}, texts={texts:?}");
        }) + Vec2::new(10.0, 5.0);
        assert_eq!(editor.physical_editor_mut(0, 0, columnar).unwrap().selected_columns, HashSet::from([(table_id, 800)]));
        frame(&mut editor, vec![egui::Event::PointerMoved(disabled), button(disabled, egui::PointerButton::Primary, true)]);
        let output = frame(&mut editor, vec![button(disabled, egui::PointerButton::Primary, false)]);
        assert!(visible_canvas_text(&output, "Update from logical (non)").is_some());
        assert!(editor.error.is_none());
    }
}

#[test]
fn logical_column_update_single_column_does_not_update_other_columns() {
    let (_dir, mut editor) = fixture();
    let model = &mut editor.diagram.models[0];
    model.physical_models[0].schema.tables[1].x = 300.0;
    for (id, name) in [(800, "selected"), (801, "unselected")] {
        let mut column = model.logical.tables[0].columns[0].clone();
        column.id = id;
        column.name = name.into();
        column.data_type = "TEXT".into();
        column.length = Some(25);
        column.primary_key = false;
        model.logical.tables[0].columns.push(column.clone());
        column.data_type = "varchar".into();
        column.length = None;
        model.physical_models[0].schema.tables[0].columns.push(column);
    }
    editor.open_physical(0, 0);
    let child = editor.physical_editor_mut(0, 0, false).unwrap();
    child.set_tool(Tool::ColumnSelect);
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
        events, ..Default::default()
    }, |root| editor.show_active_tab(root));
    frame(&mut editor, vec![]);
    let child = editor.physical_editor_mut(0, 0, false).unwrap();
    let table = &child.diagram.tables[0];
    let row_index = canvas::ordered_columns(table).position(|column| column.id == 800).unwrap();
    let row = child.zoom.viewport_rect.min - child.zoom.offset
        + (Vec2::new(table.x, table.y) + Vec2::new(80.0, canvas::column_row_y(row_index, false))) * child.zoom.scale;
    let button = |pos, button, pressed| egui::Event::PointerButton {
        pos, button, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut editor, vec![egui::Event::PointerMoved(row), button(row, egui::PointerButton::Secondary, true)]);
    frame(&mut editor, vec![button(row, egui::PointerButton::Secondary, false)]);
    let output = frame(&mut editor, vec![]);
    let action = visible_canvas_text(&output, "Update from logical").unwrap() + Vec2::new(10.0, 5.0);
    frame(&mut editor, vec![egui::Event::PointerMoved(action), button(action, egui::PointerButton::Primary, true)]);
    frame(&mut editor, vec![button(action, egui::PointerButton::Primary, false)]);
    let table = &editor.diagram.models[0].physical_models[0].schema.tables[0];
    assert_eq!(table.columns.iter().find(|column| column.id == 800).unwrap().data_type, "varchar(25)");
    assert_eq!(table.columns.iter().find(|column| column.id == 801).unwrap().data_type, "varchar");
}

#[test]
fn logical_column_update_does_not_create_multiple_native_row_versions() {
    let (_dir, mut editor) = fixture();
    let model = &mut editor.diagram.models[0];
    let mut column = model.logical.tables[0].columns[0].clone();
    column.id = 800;
    column.name = "version".into();
    column.data_type = "ROWVERSION".into();
    column.primary_key = false;
    model.logical.tables[0].columns.push(column.clone());
    column.data_type = "int".into();
    model.physical_models[0].schema.tables[0].columns.push(column.clone());
    column.id = 801;
    column.name = "physical_version".into();
    column.data_type = "rowversion".into();
    model.physical_models[0].schema.tables[0].columns.push(column);
    editor.open_physical(0, 0);
    let child = editor.physical_editor_mut(0, 0, false).unwrap();
    let table = child.diagram.tables[0].id;
    let before = child.diagram.tables.clone();
    let error = child.update_columns_from_logical(&HashSet::from([(table, 800)])).unwrap_err();
    assert!(error.contains("ROWVERSION"), "{error}");
    assert!(child.diagram.tables == before);
}

#[test]
fn logical_column_update_never_changes_an_unselected_duplicate_name() {
    let (_dir, mut editor) = fixture();
    let model = &mut editor.diagram.models[0];
    let mut column = model.logical.tables[0].columns[0].clone();
    column.id = 800;
    column.name = "duplicate".into();
    column.data_type = "TEXT".into();
    column.length = Some(12);
    column.primary_key = false;
    model.logical.tables[0].columns.push(column.clone());
    column.data_type = "varchar".into();
    column.length = None;
    model.physical_models[0].schema.tables[0].columns.push(column.clone());
    column.id = 801;
    model.physical_models[0].schema.tables[0].columns.push(column);
    editor.open_physical(0, 0);
    let child = editor.physical_editor_mut(0, 0, false).unwrap();
    let table = child.diagram.tables[0].id;
    child.update_columns_from_logical(&HashSet::from([(table, 801)])).unwrap();
    assert_eq!(child.diagram.tables[0].columns.iter().find(|column| column.id == 800).unwrap().data_type, "varchar");
    assert_eq!(child.diagram.tables[0].columns.iter().find(|column| column.id == 801).unwrap().data_type, "varchar(12)");
}

#[test]
fn logical_table_update_removes_name_mismatches_and_their_lookup_values() {
    let (_dir, mut editor) = fixture();
    let logical = &mut editor.diagram.models[0].logical.tables[0];
    let mut added = logical.columns[0].clone();
    added.id = 800;
    added.name = "logical_column".into();
    added.primary_key = false;
    logical.columns.push(added.clone());
    let table = &mut editor.diagram.models[0].physical_models[0].schema.tables[0];
    table.columns[0].data_type = "int".into();
    added.name = "unrelated_column".into();
    added.data_type = "int".into();
    table.columns.push(added);
    table.is_lookup = true;
    table.specified_values = true;
    table.lookup_rows.push(vec![Some("key".into()), Some("old value".into())]);
    editor.open_physical(0, 0);
    let child = editor.physical_editor_mut(0, 0, false).unwrap();
    let id = child.diagram.tables[0].id;
    child.update_table_from_logical(id).unwrap();
    let table = &child.diagram.tables[0];
    assert_eq!(table.columns[1].name, "logical_column");
    assert_eq!(table.columns[1].id, 800);
    assert_eq!(table.lookup_rows[0], vec![Some("key".into()), None]);
}

#[test]
fn logical_table_update_fills_missing_precision_without_overwriting_existing_values() {
    for (dbms, default, missing, expected) in [
        (Dbms::SqlServer, "datetime2(4)", "datetime2", "datetime2(4)"),
        (Dbms::PostgreSql, "timestamp(3) with time zone", "timestamp with time zone", "timestamp(3) with time zone"),
        (Dbms::MySql, "datetime(2)", "datetime", "datetime(2)"),
    ] {
        let (_dir, mut editor) = fixture();
        let logical = &mut editor.diagram.models[0].logical.tables[0].columns[0];
        logical.data_type = "DATETIME".into();
        logical.primary_key = false;
        let physical = &mut editor.diagram.models[0].physical_models[0];
        physical.dbms = Some(dbms);
        physical.schema.tables[0].columns[0].data_type = missing.into();
        physical.schema.tables[0].columns[0].length = None;
        physical.schema.tables[0].columns[0].primary_key = false;
        editor.type_mapping_profiles.insert("Test".into(), [(dbms,
            [("DATETIME".into(), default.into())].into_iter().collect()
        )].into_iter().collect());
        editor.physical_model_mapping_preset = crate::storage::TypeMappingPreset::Custom("Test".into());
        editor.open_physical(0, 0);
        let child = editor.physical_editor_mut(0, 0, false).unwrap();
        let id = child.diagram.tables[0].id;
        child.update_table_from_logical(id).unwrap();
        assert_eq!(child.diagram.tables[0].columns[0].data_type, expected);
        assert_eq!(child.logical_table_update_label(&child.diagram.tables[0]), ("Update from logical (match)", false));
        child.diagram.tables[0].columns[0].data_type = expected.replace("(4)", "(1)").replace("(3)", "(1)").replace("(2)", "(1)");
        child.update_table_from_logical(id).unwrap();
        assert!(child.diagram.tables[0].columns[0].data_type.contains("(1)"));
    }
}

#[test]
fn logical_table_update_fills_decimal_precision_and_scale() {
    let (_dir, mut editor) = fixture();
    let logical = &mut editor.diagram.models[0].logical.tables[0].columns[0];
    logical.data_type = "DECIMAL(8,3)".into();
    logical.primary_key = false;
    let physical = &mut editor.diagram.models[0].physical_models[0].schema.tables[0].columns[0];
    physical.data_type = "numeric".into();
    physical.length = None;
    physical.primary_key = false;
    editor.open_physical(0, 0);
    let child = editor.physical_editor_mut(0, 0, false).unwrap();
    let id = child.diagram.tables[0].id;
    child.update_table_from_logical(id).unwrap();
    assert_eq!(child.diagram.tables[0].columns[0].data_type, "numeric(8,3)");
    assert_eq!(child.logical_table_update_label(&child.diagram.tables[0]), ("Update from logical (match)", false));
}

#[test]
fn column_clipboard_converts_logical_types_and_undoes_in_physical_models() {
    for columnar in [false, true] {
        let (_dir, mut editor) = fixture();
        let source = editor.diagram.tables[0].id;
        let column = editor.diagram.tables[0].columns[0].id;
        editor.diagram.tables[0].identity_overrides.insert(column, true);
        editor.selected = Some(source);
        editor.selected_tables = HashSet::from([source]);
        editor.selected_column = Some((source, column));
        let text = editor.copy_selected_columns().unwrap().unwrap();
        if columnar { editor.open_physical_columnar(0, 0); } else { editor.open_physical(0, 0); }
        let child = editor.physical_editor_mut(0, 0, columnar).unwrap();
        let destination = child.diagram.tables[1].id;
        child.click_table(destination);
        editor.reset_history();
        let ctx = egui::Context::default();
        crate::editor::test_frame(&ctx, egui::RawInput {
            events: vec![egui::Event::Paste(text.clone())], ..Default::default()
        }, |root| editor.diagram_clipboard_shortcuts(root.ctx()));
        assert!(editor.error.is_none(), "{:?}", editor.error);
        let table = &editor.diagram.models[0].physical_models[0].schema.tables[1];
        let pasted = table.columns.last().unwrap();
        assert_eq!(pasted.data_type, "int");
        assert!(!pasted.primary_key);
        assert!(table.column_is_identity(pasted));
        let count = table.columns.len();
        editor.undo();
        assert_eq!(editor.diagram.models[0].physical_models[0].schema.tables[1].columns.len(), count - 1);
        editor.redo();
        assert_eq!(editor.diagram.models[0].physical_models[0].schema.tables[1].columns.len(), count);
    }
}

#[test]
fn column_clipboard_rejects_sqlite_identity_without_changing_the_model() {
    let (_dir, mut editor) = fixture();
    let source = editor.diagram.tables[0].id;
    let column = editor.diagram.tables[0].columns[0].id;
    editor.diagram.tables[0].identity_overrides.insert(column, true);
    editor.selected = Some(source);
    editor.selected_tables = HashSet::from([source]);
    editor.selected_column = Some((source, column));
    let text = editor.copy_selected_columns().unwrap().unwrap();
    editor.open_physical(0, 1);
    let child = editor.physical_editor_mut(0, 1, false).unwrap();
    child.click_table(child.diagram.tables[0].id);
    let before = serde_json::to_string(&child.diagram).unwrap();
    assert!(child.paste_columns(&text).unwrap_err().contains("primary keys"));
    assert_eq!(serde_json::to_string(&child.diagram).unwrap(), before);
}

#[test]
fn clipboard_preview_shows_imported_identity_in_native_column_grid() {
    let (_dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    let child = editor.physical_editor_mut(0, 0, false).unwrap();
    let table = &mut child.diagram.tables[0];
    table.columns[0].data_type = "int".into();
    table.columns[0].length = None;
    let column = table.columns[0].clone();
    let mut native = crate::ddl::metadata::TableDefinition {
        original_name: table.name.clone(), original_columns: vec![column.clone()], ..Default::default()
    };
    native.columns.insert(column.name.clone(), crate::ddl::metadata::ColumnDefinition {
        identity: Some("IDENTITY(5,2)".into()), ..Default::default()
    });
    table.native = Some(native);
    let table_id = table.id;
    child.selected = Some(table_id);
    child.selected_tables = HashSet::from([table_id]);
    child.selected_column = Some((table_id, column.id));
    child.remember_diagram_clipboard(child.copy_selected_columns().unwrap().unwrap()).unwrap();
    let ctx = egui::Context::default();
    let output = crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
        ..Default::default()
    }, |root| {
        egui::CentralPanel::default().show(root, |ui| child.show_clipboard_history(ui));
    });
    let labels: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) => Some((text.galley.text(), text.pos)),
        _ => None,
    }).collect();
    assert!(labels.iter().any(|(label, _)| *label == "Native type"));
    let identity = labels.iter().find(|(label, _)| *label == "Identity").unwrap().1;
    assert!(labels.iter().any(|(label, pos)| *label == "Yes" && (pos.x - identity.x).abs() < 5.0 && pos.y > identity.y));
}

#[test]
fn column_clipboard_preserves_imported_identity_and_blocks_unsafe_metadata() {
    let (_dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    let child = editor.physical_editor_mut(0, 0, false).unwrap();
    let source = child.diagram.tables[0].id;
    let destination = child.diagram.tables[1].id;
    let table = &mut child.diagram.tables[0];
    table.columns[0].data_type = "int".into();
    table.columns[0].length = None;
    let column = table.columns[0].clone();
    let mut native = crate::ddl::metadata::TableDefinition {
        original_name: table.name.clone(), original_columns: vec![column.clone()], ..Default::default()
    };
    native.columns.insert(column.name.clone(), crate::ddl::metadata::ColumnDefinition {
        identity: Some("IDENTITY(5,2)".into()), ..Default::default()
    });
    table.native = Some(native);
    child.selected = Some(source);
    child.selected_tables = HashSet::from([source]);
    child.selected_column = Some((source, column.id));
    let text = child.copy_selected_columns().unwrap().unwrap();
    child.click_table(destination);
    child.paste_columns(&text).unwrap();
    let pasted = child.diagram.tables[1].columns.last().unwrap();
    assert!(!pasted.primary_key);
    assert_eq!(child.diagram.tables[1].imported_column_metadata(pasted).unwrap().identity.as_deref(), Some("IDENTITY(5,2)"));
    let schema = Schema {
        tables: vec![child.diagram.tables[1].clone()], relationships: Vec::new(), procedures: Vec::new(),
        functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(),
        views: Vec::new(), refresh_baseline: None, island_names: Vec::new(),
    };
    let sql = crate::ddl::script_tables(&schema, child.registry.get(Dbms::SqlServer), Default::default()).unwrap();
    assert!(sql.contains("IDENTITY(5,2)"));
    let before = serde_json::to_string(&child.diagram).unwrap();
    assert!(child.paste_columns(&text).unwrap_err().contains("more than one identity"));
    assert_eq!(serde_json::to_string(&child.diagram).unwrap(), before);
    child.click_table(source);
    child.selected_column = Some((source, column.id));
    child.diagram.tables[0].identity_overrides.insert(column.id, false);
    let no_identity = child.copy_selected_columns().unwrap().unwrap();
    child.click_table(destination);
    child.paste_columns(&no_identity).unwrap();
    let table = &child.diagram.tables[1];
    assert!(!table.column_is_identity(table.columns.last().unwrap()));
    assert!(!table.identity_overrides.contains_key(&table.columns.last().unwrap().id));
    child.click_table(source);
    child.selected_column = Some((source, column.id));
    child.diagram.tables[0].native.as_mut().unwrap().columns.get_mut(&column.name).unwrap().computed = Some("x + 1".into());
    let unsafe_text = child.copy_selected_columns().unwrap().unwrap();
    child.click_table(destination);
    let before = serde_json::to_string(&child.diagram).unwrap();
    assert!(child.paste_columns(&unsafe_text).unwrap_err().contains("computed"));
    assert_eq!(serde_json::to_string(&child.diagram).unwrap(), before);
    editor.open_physical(0, 1);
    let child = editor.physical_editor_mut(0, 1, false).unwrap();
    child.click_table(child.diagram.tables[0].id);
    assert!(child.paste_columns(&text).unwrap_err().contains("same DBMS"));
}

#[test]
fn clipboard_converts_logical_types_and_physical_paste_is_undoable() {
    let (_dir, mut editor) = fixture();
    let id = editor.diagram.tables[0].id;
    editor.apply_selection(HashSet::from([id]));
    let text = editor.copy_selected_tables().unwrap().unwrap();
    editor.open_physical(0, 0);
    let count = editor.diagram.models[0].physical_models[0].schema.tables.len();
    let ctx = egui::Context::default();
    let _ = crate::editor::test_frame(&ctx, egui::RawInput {
        events: vec![egui::Event::Paste(text)], ..Default::default()
    }, |root| editor.diagram_clipboard_shortcuts(root.ctx()));
    assert!(editor.error.is_none(), "{:?}", editor.error);
    let target = &editor.diagram.models[0].physical_models[0].schema.tables;
    assert_eq!(target.len(), count + 1);
    assert_eq!(target.last().unwrap().name, "table_1_1");
    assert_eq!(target.last().unwrap().columns[0].data_type, "int");
    editor.undo();
    assert_eq!(editor.diagram.models[0].physical_models[0].schema.tables.len(), count);
    editor.redo();
    assert_eq!(editor.diagram.models[0].physical_models[0].schema.tables.len(), count + 1);
}

#[test]
fn clipboard_blocks_incompatible_native_models_without_partial_changes() {
    let (_dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    let child = editor.physical_editors.get_mut(&(0, 0)).unwrap();
    child.diagram.tables[0].columns[0].length = None;
    child.apply_selection(HashSet::from([child.diagram.tables[0].id]));
    let text = child.copy_selected_tables().unwrap().unwrap();
    editor.open_physical(0, 1);
    let before = serde_json::to_string(&editor.diagram.models[0].physical_models[1].schema).unwrap();
    let ctx = egui::Context::default();
    let _ = crate::editor::test_frame(&ctx, egui::RawInput {
        events: vec![egui::Event::Paste(text)], ..Default::default()
    }, |root| editor.diagram_clipboard_shortcuts(root.ctx()));
    assert!(editor.error.as_deref().unwrap().contains("same DBMS"));
    assert_eq!(serde_json::to_string(&editor.diagram.models[0].physical_models[1].schema).unwrap(), before);
}

#[test]
fn clipboard_preserves_native_column_metadata_and_rejects_unsafe_rename() {
    let (_dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    let child = editor.physical_editors.get_mut(&(0, 0)).unwrap();
    child.diagram.tables[0].columns[0].length = None;
    let table = &mut child.diagram.tables[0];
    table.native = Some(crate::ddl::metadata::TableDefinition {
        original_name: table.name.clone(),
        original_columns: table.columns.clone(),
        ..Default::default()
    });
    child.apply_selection(HashSet::from([child.diagram.tables[0].id]));
    let text = child.copy_selected_tables().unwrap().unwrap();
    child.paste_tables(&text).unwrap();
    let renamed = child.diagram.tables.last().unwrap();
    assert_eq!(renamed.name, "table_1_1");
    assert_eq!(renamed.native.as_ref().unwrap().original_columns[0].id, renamed.columns[0].id);

    child.diagram.tables[0].native.as_mut().unwrap().definition = Some("opaque native DDL".into());
    child.apply_selection(HashSet::from([child.diagram.tables[0].id]));
    let unsafe_text = child.copy_selected_tables().unwrap().unwrap();
    let before = serde_json::to_string(&child.diagram).unwrap();
    assert!(child.paste_tables(&unsafe_text).unwrap_err().contains("native table metadata"));
    assert_eq!(serde_json::to_string(&child.diagram).unwrap(), before);

    let mut target = Editor::new(Ok(_dir.path().join("other.json")));
    target.native_types = true;
    target.physical_dbms = Some(Dbms::SqlServer);
    target.paste_tables(&text).unwrap();
    let table = &target.diagram.tables[0];
    assert_eq!(table.native.as_ref().unwrap().original_columns[0].id, table.columns[0].id);
    target.diagram.validate_with_types(true).unwrap();
}

#[test]
fn clipboard_excludes_native_foreign_keys_to_unselected_tables() {
    let (dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    let child = editor.physical_editors.get_mut(&(0, 0)).unwrap();
    let link = &mut child.diagram.relationships[0];
    link.foreign_key = Some(crate::diagram::ForeignKeyPart {
        group: "external_fk".into(), ordinal: 0, count: 1,
        from_table: link.from_table, from_column: link.from_column,
        to_table: link.to_table, to_column: link.to_column,
        show_multiple_connectors: false,
    });
    let table = child.diagram.tables.iter_mut().find(|table| table.id == link.from_table).unwrap();
    let mut metadata = crate::ddl::metadata::TableDefinition {
        original_name: table.name.clone(), original_columns: table.columns.clone(), ..Default::default()
    };
    metadata.foreign_keys.insert("external_fk".into(), Default::default());
    table.native = Some(metadata);
    let id = table.id;
    child.apply_selection(HashSet::from([id]));
    let text = child.copy_selected_tables().unwrap().unwrap();
    child.paste_tables(&text).unwrap();
    assert!(child.diagram.tables.last().unwrap().native.as_ref().unwrap().foreign_keys.is_empty());
    let mut target = Editor::new(Ok(dir.path().join("target.json")));
    target.native_types = true;
    target.physical_dbms = Some(Dbms::SqlServer);
    target.paste_tables(&text).unwrap();
    assert!(target.diagram.relationships.is_empty());
    assert!(target.diagram.tables[0].native.as_ref().unwrap().foreign_keys.is_empty());
}

#[test]
fn isolated_editing_history_save_and_reload_with_overlapping_ids() {
    let (dir, mut editor) = fixture();
    let logical = serde_json::to_value((
        &editor.diagram.tables,
        &editor.diagram.relationships,
        &editor.diagram.models[0].logical,
    ))
    .unwrap();
    let other = editor.diagram.models[0].physical_models[1].schema.clone();
    editor.open_physical(0, 0);
    let child = editor.physical_editors.get_mut(&(0, 0)).unwrap();
    child.diagram.tables[0].name = "Edited physical".into();
    child.diagram.tables[0].x += 250.0;
    child.diagram.tables[0].columns[0].data_type = "decimal(19,4)".into();
    let id = child.diagram.add_table();
    assert!(
        id > child
            .diagram
            .relationships
            .iter()
            .map(|r| r.id)
            .max()
            .unwrap()
    );
    child
        .diagram
        .link_tables(id, child.diagram.tables[0].id)
        .unwrap();
    child.zoom.scale = 1.75;
    child.zoom.requested_offset = Some(Vec2::new(175.0, 350.0));
    editor.sync_physical(0, 0, false);
    editor.capture_toolbar_edit();
    let edited = editor.diagram.models[0].physical_models[0].schema.clone();
    assert!(editor.diagram.models[0].physical_models[1].schema == other);
    assert_eq!(
        logical,
        serde_json::to_value((
            &editor.diagram.tables,
            &editor.diagram.relationships,
            &editor.diagram.models[0].logical
        ))
        .unwrap()
    );
    editor.undo();
    assert!(editor.diagram.models[0].physical_models[0].schema != edited);
    editor.redo();
    assert!(editor.diagram.models[0].physical_models[0].schema == edited);
    editor.ensure_physical(0, 0);
    let path = dir.path().join("physical.json");
    editor.save_diagram(&path).unwrap();
    let saved = crate::storage::load_diagram(&path).unwrap();
    let physical = &saved.models[0].physical_models[0];
    assert!(physical.schema == edited);
    assert_eq!(physical.presentation.view.scale, 1.75);
    assert_eq!(physical.presentation.view.position, [100.0, 200.0]);
    assert_eq!(
        physical.presentation.routes.as_ref().unwrap().paths.len(),
        edited.relationships.len()
    );
    assert!(saved.models[0].physical_models[1].schema == other);
    let mut reopened = Editor::new(Ok(dir.path().join("other-settings.json")));
    reopened.open_diagram(&path).unwrap();
    reopened.open_physical(0, 0);
    let child = &reopened.physical_editors[&(0, 0)];
    assert!(child.diagram.tables == edited.tables);
    assert_eq!(
        child.diagram.tables[0].columns[0].data_type,
        "decimal(19,4)"
    );
    assert_eq!(child.diagram.tables[0].columns[0].length, Some(42));
    assert_eq!(child.zoom.scale, 1.75);
    assert!(child.route_cache.has_geometry());
    assert_eq!(
        logical,
        serde_json::to_value((
            &reopened.diagram.tables,
            &reopened.diagram.relationships,
            &reopened.diagram.models[0].logical
        ))
        .unwrap()
    );
}

#[test]
fn native_editor_does_not_clear_native_type_or_length() {
    let (_dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    let child = editor.physical_editors.get_mut(&(0, 0)).unwrap();
    child.click_table(child.diagram.tables[0].id);
    let original = child.diagram.tables[0].columns[0].clone();
    let ctx = egui::Context::default();
    let _ = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
        egui::CentralPanel::default().show(root, |ui| child.inspector(ui));
    });
    assert!(child.diagram.tables[0].columns[0] == original);
    child.diagram.validate_with_types(true).unwrap();
    assert!(child.diagram.validate().is_err());
}

#[test]
fn sql_server_native_length_is_displayed_separately_from_its_type() {
    let (_dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    let child = editor.physical_editors.get_mut(&(0, 0)).unwrap();
    child.click_table(child.diagram.tables[0].id);
    let ctx = egui::Context::default();
    let output = crate::editor::test_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
            ..Default::default()
        },
        |root| {
            egui::CentralPanel::default().show(root, |ui| child.inspector(ui));
        },
    );
    fn contains_text(shape: &egui::Shape, value: &str) -> bool {
        match shape {
            egui::Shape::Text(text) => text.galley.text() == value,
            egui::Shape::Vec(shapes) => shapes.iter().any(|shape| contains_text(shape, value)),
            _ => false,
        }
    }
    assert!(output.shapes.iter().any(|shape| contains_text(&shape.shape, "nvarchar")));
    assert!(output.shapes.iter().any(|shape| contains_text(&shape.shape, "max")));
    assert!(!output.shapes.iter().any(|shape| contains_text(&shape.shape, "nvarchar(max)")));
}

#[test]
fn invalid_physical_types_are_marked_and_clear_after_correction() {
    let (_dir, mut editor) = fixture();
    editor.diagram.models[0].physical_models[0].schema.tables[0].columns[0].data_type =
        "nvarchar".into();
    editor.diagram.models[0].physical_models[0].schema.tables[0].columns[0].length = None;
    editor.open_physical(0, 0);
    let child = editor.physical_editors.get_mut(&(0, 0)).unwrap();
    let id = child.diagram.tables[0].id;
    child.click_table(id);
    let ctx = egui::Context::default();
    let frame = |child: &mut Editor| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
                ..Default::default()
            },
            |root| child.show_logical_design(root),
        )
    };
    let invalid = frame(child);
    let header_color = Color32::from_rgb(235, 115, 115);
    assert!(invalid.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Rect(rect) if rect.fill == header_color
    )));
    assert!(invalid.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Text(text)
            if text.galley.text().contains("Specify an explicit length")
    )));
    child.diagram.tables[0].columns[0].data_type = "nvarchar(25)".into();
    child.diagram.tables[0].columns[0].length = None;
    let corrected = frame(child);
    assert!(!corrected.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Rect(rect) if rect.fill == header_color
    )));
}

#[test]
fn physical_canvas_renders_native_inspector_without_changing_logical() {
    let (_dir, mut editor) = fixture();
    let logical = editor.diagram.tables.clone();
    editor.open_physical(0, 0);
    let child = editor.physical_editors.get_mut(&(0, 0)).unwrap();
    child.click_table(child.diagram.tables[0].id);
    let ctx = egui::Context::default();
    let output = crate::editor::test_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
            ..Default::default()
        },
        |root| editor.show_physical(root, 0, 0, false),
    );
    fn contains_text(shape: &egui::Shape, value: &str) -> bool {
        match shape {
            egui::Shape::Text(text) => text.galley.text() == value,
            egui::Shape::Vec(shapes) => shapes.iter().any(|shape| contains_text(shape, value)),
            _ => false,
        }
    }
    assert!(
        output
            .shapes
            .iter()
            .any(|shape| contains_text(&shape.shape, "Native type"))
    );
    assert!(editor.diagram.tables == logical);
}

#[test]
fn tab_strip_position_is_stable_across_open_and_closed_tabs() {
    let (_dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    let query = editor
        .queries
        .open(crate::diagram::models::DatabaseSource::Sqlite {
            path: "test.db".into(),
        });
    for width in [600.0, 1000.0, 1800.0] {
        let ctx = egui::Context::default();
        let mut positions = Vec::new();
        for tab in [
            DesignTab::Logical,
            DesignTab::Physical(0, 0),
            DesignTab::Query(query),
            DesignTab::Grid,
            DesignTab::None,
        ] {
            editor.active_tab = tab;
            let mut top = 0.0;
            let output = crate::editor::test_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 800.0))),
                    ..Default::default()
                },
                |root| {
                    egui::Panel::top("toolbar").show(root, |ui| editor.show_toolbar(ui));
                    let panel = egui::Panel::top("test_tabs").show(root, |ui| {
                        let _ = tabs::tab_strip(
                            ui,
                            &mut editor.active_tab,
                            &editor.open_design_tabs,
                            &editor.queries,
                            &[(DesignTab::Physical(0, 0), "physical".to_owned())],
                            &[],
                            &[],
                        );
                    });
                    top = panel.response.rect.top();
                    egui::CentralPanel::default().show(root, |_| {});
                },
            );
            if matches!(tab, DesignTab::Physical(_, _)) {
                assert!(!output.shapes.iter().any(|shape| matches!(
                        &shape.shape, egui::Shape::Text(text)
                            if text.galley.text() == "Physical design only; edits are not applied to any database."
                    )));
            }
            positions.push(top);
        }
        assert!(
            positions
                .iter()
                .all(|top| (*top - positions[0]).abs() < 0.1),
            "tab strip moved at width {width}: {positions:?}"
        );
    }
}

#[test]
fn header_color_selection_does_not_move_the_toolbar() {
    for tab in [
        DesignTab::Logical,
        DesignTab::Columnar,
        DesignTab::Physical(0, 0),
        DesignTab::PhysicalColumnar(0, 0),
    ] {
        let (_dir, mut editor) = fixture();
        editor.active_tab = tab;
        if let Some((model, physical, columnar)) = tab.physical() {
            editor.ensure_physical_editor(model, physical, columnar);
        }
        for width in [450.0, 1200.0] {
            let ctx = egui::Context::default();
            let mut bottoms = Vec::new();
            for color in std::iter::once([1, 2, 3])
                .chain(crate::editor::HEADER_PALETTE.into_iter().map(|(_, color)| color))
            {
                let target = if let Some((model, physical, columnar)) = tab.physical() {
                    editor.physical_editor_mut(model, physical, columnar).unwrap()
                } else {
                    &mut editor
                };
                target.diagram.tables[0].header_color = color;
                target.selected_tables.clear();
                target.selected_tables.insert(target.diagram.tables[0].id);
                let mut bottom = 0.0;
                crate::editor::test_frame(&ctx, egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 800.0))),
                    ..Default::default()
                }, |root| {
                    bottom = egui::Panel::top("toolbar").show(root, |ui| editor.show_toolbar(ui)).response.rect.bottom();
                    egui::CentralPanel::default().show(root, |_| {});
                });
                bottoms.push(bottom);
            }
            assert!(bottoms.iter().all(|bottom| (*bottom - bottoms[0]).abs() < 0.1),
                "toolbar moved for {tab:?} at width {width}: {bottoms:?}");
        }
    }
}

#[test]
fn physical_toolbar_undo_restores_the_physical_snapshot() {
    let (_dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    let original = editor.diagram.models[0].physical_models[0].schema.tables[0]
        .name
        .clone();
    editor
        .physical_editors
        .get_mut(&(0, 0))
        .unwrap()
        .diagram
        .tables[0]
        .name = "Edited".into();
    editor.sync_physical(0, 0, false);
    editor.capture_toolbar_edit();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| editor.show_toolbar(ui));
            },
        )
    };
    let output = frame(&mut editor, vec![]);
    let pos = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Undo" => {
                Some(text.pos + text.galley.size() / 2.0)
            }
            _ => None,
        })
        .unwrap();
    let pointer = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = frame(
        &mut editor,
        vec![egui::Event::PointerMoved(pos), pointer(true)],
    );
    let _ = frame(&mut editor, vec![pointer(false)]);
    assert_eq!(
        editor.diagram.models[0].physical_models[0].schema.tables[0].name,
        original
    );
    editor.ensure_physical(0, 0);
    assert_eq!(
        editor.physical_editors[&(0, 0)].diagram.tables[0].name,
        original
    );
}

#[test]
fn regeneration_refreshes_open_child_and_is_undoable() {
    let (_dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    editor
        .physical_editors
        .get_mut(&(0, 0))
        .unwrap()
        .diagram
        .tables[0]
        .name = "physical edit".into();
    editor.sync_physical(0, 0, false);
    editor.capture_toolbar_edit();
    let before = editor.diagram.models[0].physical_models[0].schema.clone();
    editor.regenerate_physical_model(0, 0).unwrap();
    let generated = editor.diagram.models[0].physical_models[0].schema.clone();
    assert!(before != generated);
    editor.ensure_physical(0, 0);
    assert!(editor.physical_editors[&(0, 0)].diagram.tables == generated.tables);
    editor.undo();
    editor.ensure_physical(0, 0);
    assert!(editor.physical_editors[&(0, 0)].diagram.tables == before.tables);
    editor.redo();
    editor.ensure_physical(0, 0);
    assert!(editor.physical_editors[&(0, 0)].diagram.tables == generated.tables);
}

#[test]
fn regenerating_identical_schema_discards_old_route_cache() {
    let (_dir, mut editor) = fixture();
    editor.regenerate_physical_model(0, 0).unwrap();
    editor.open_physical(0, 0);
    editor.sync_physical(0, 0, true);
    assert!(editor.physical_editors[&(0, 0)].route_cache.has_geometry());
    editor.regenerate_physical_model(0, 0).unwrap();
    assert_eq!(editor.active_tab, DesignTab::Physical(0, 0));
    assert!(!editor.physical_editors[&(0, 0)].route_cache.has_geometry());
}

#[test]
fn physical_tabs_close_reopen_restore_and_legacy_load() {
    let (dir, mut editor) = fixture();
    editor.open_physical(0, 0);
    editor.open_physical(0, 1);
    editor.close_design_tab(DesignTab::Physical(0, 0));
    assert!(!editor.physical_editors.contains_key(&(0, 0)));
    assert_eq!(editor.active_tab, DesignTab::Physical(0, 1));
    editor.open_physical(0, 0);
    let path = dir.path().join("workspace.json");
    editor.save_diagram(&path).unwrap();
    editor.save_workspace().unwrap();
    let restored = Editor::new(Ok(dir.path().join("settings.json")));
    assert_eq!(restored.active_tab, DesignTab::Physical(0, 0));
    assert_eq!(restored.physical_editors.len(), 2);
    let mut json = serde_json::to_value(&restored.diagram).unwrap();
    json["models"][0]["physical_models"][0]
        .as_object_mut()
        .unwrap()
        .remove("presentation");
    let legacy: Diagram = serde_json::from_value(json).unwrap();
    legacy.validate().unwrap();
    assert!(
        legacy.models[0].physical_models[0]
            .presentation
            .next_id
            .is_none()
    );
}

#[test]
fn stacked_physical_layout_is_arranged_even_when_first_touched_outside_show_full() {
    let (_dir, mut editor) = fixture();
    for table in &mut editor.diagram.models[0].physical_models[0].schema.tables {
        (table.x, table.y) = (0.0, 0.0);
    }
    let table = editor.diagram.models[0].physical_models[0].schema.tables[0].id;
    // Selecting a physical table in the explorer shows its inspector before the diagram is ever opened.
    editor.explorer.selection = Some(explorer::Node::Schema(0, explorer::ModelKind::Physical(0), explorer::SchemaNode::Table(explorer::TableLocation::Tables, table)));
    let ctx = egui::Context::default();
    crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
        egui::CentralPanel::default().show(root, |ui| editor.inspector(ui));
    });
    let stored = &editor.diagram.models[0].physical_models[0];
    assert!(stored.presentation.next_id.is_some(), "the inspector initialises the physical presentation");
    let positions = |editor: &Editor| editor.diagram.models[0].physical_models[0].schema.tables.iter()
        .map(|table| (table.x.to_bits(), table.y.to_bits())).collect::<std::collections::HashSet<_>>();
    assert_eq!(positions(&editor).len(), 2, "tables are no longer stacked after the first touch");
    editor.physical_editors.clear();
    editor.open_physical(0, 0);
    assert_eq!(positions(&editor).len(), 2);

    // Files saved by the old code (stacked, but already initialised) are repaired on Show full.
    for table in &mut editor.diagram.models[0].physical_models[0].schema.tables {
        (table.x, table.y) = (0.0, 0.0);
    }
    editor.physical_editors.clear();
    editor.open_physical(0, 0);
    assert_eq!(positions(&editor).len(), 2);
    let child = &editor.physical_editors[&(0, 0)].diagram;
    assert!(child.tables == editor.diagram.models[0].physical_models[0].schema.tables, "the arranged layout is saved to the model");
}

#[test]
fn physical_columnar_has_its_own_lane_layout_and_stays_in_sync_with_full_view() {
    let (dir, mut editor) = fixture();
    let physical = |editor: &Editor| editor.diagram.models[0].physical_models[0].clone();
    let before = physical(&editor).schema.tables;
    editor.open_physical(0, 0);
    editor.open_physical_columnar(0, 0);
    assert_eq!(editor.active_tab, DesignTab::PhysicalColumnar(0, 0));
    let stored = physical(&editor);
    assert_eq!(stored.presentation.columnar_positions.len(), 2, "every table gets a columnar position");
    let [parent, child] = [stored.schema.tables[0].id, stored.schema.tables[1].id];
    assert!(
        stored.presentation.columnar_positions[&parent][0] < stored.presentation.columnar_positions[&child][0],
        "the referenced table is in an earlier lane"
    );
    assert!(stored.schema.tables.iter().zip(&before).all(|(a, b)| (a.x, a.y) == (b.x, b.y)), "the full layout is untouched");

    // A rename in Columnar reaches the full physical editor, which must not overwrite it afterwards.
    editor.physical_columnar_editors.get_mut(&(0, 0)).unwrap().diagram.tables[0].name = "dbo.Renamed".into();
    editor.sync_physical_columnar(0, 0);
    assert_eq!(editor.physical_editors[&(0, 0)].diagram.tables[0].name, "dbo.Renamed");
    editor.sync_physical(0, 0, false);
    assert_eq!(physical(&editor).schema.tables[0].name, "dbo.Renamed");

    // And the other way round.
    editor.physical_editors.get_mut(&(0, 0)).unwrap().diagram.tables[1].name = "dbo.Other".into();
    editor.sync_physical(0, 0, false);
    assert_eq!(editor.physical_columnar_editors[&(0, 0)].diagram.tables[1].name, "dbo.Other");
    editor.sync_physical_columnar(0, 0);
    assert_eq!(physical(&editor).schema.tables[1].name, "dbo.Other");

    let path = dir.path().join("columnar.json");
    editor.save_diagram(&path).unwrap();
    editor.save_workspace().unwrap();
    let restored = Editor::new(Ok(dir.path().join("settings.json")));
    assert_eq!(restored.active_tab, DesignTab::PhysicalColumnar(0, 0));
    assert!(restored.physical_columnar_editors.contains_key(&(0, 0)));
    assert!(restored.physical_editors.contains_key(&(0, 0)));
    assert_eq!(
        restored.diagram.models[0].physical_models[0].presentation.columnar_positions,
        physical(&editor).presentation.columnar_positions
    );

    editor.close_design_tab(DesignTab::PhysicalColumnar(0, 0));
    assert!(!editor.physical_columnar_editors.contains_key(&(0, 0)));
    assert_eq!(editor.active_tab, DesignTab::Logical);
}
