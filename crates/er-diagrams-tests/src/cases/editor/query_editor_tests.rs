use super::*;

fn settle_analysis(state: &mut State, ctx: &egui::Context, sql: &str, schemas: &[(&str, &str, &crate::diagram::models::Schema)], database: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        state.update_analysis(ctx, sql, schemas, database);
        if state.analysis_worker.is_none() { break; }
        assert!(std::time::Instant::now() < deadline, "SQL analysis did not finish");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(state.analysis_error.is_none(), "{:?}", state.analysis_error);
}

#[test]
fn colored_sql_paints_while_analysis_is_blocked_then_adds_current_bulbs() {
    use er_diagrams::test_support::editor::query_analysis_worker::AnalysisWorker;
    use er_diagrams::test_support::editor::query_action_cache::QueryActionCache;
    let ctx = egui::Context::default();
    let mut sql = (0..1000).map(|id| format!("SELECT {id};\n")).collect::<String>();
    sql.push_str("SELECTt 1001;");
    let mut state = State::default();
    let (sender, receiver) = std::sync::mpsc::channel();
    state.analysis_worker = Some(AnalysisWorker {
        key: QueryActionCache::new(&sql, &[], "", Vec::new()), receiver,
    });
    let render = |state: &mut State, sql: &mut String| crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 500.0))),
        ..Default::default()
    }, |root| {
        egui::CentralPanel::default().show(root, |ui| show(ui, 1, sql, state, 240.0, None, "", &[], false, 100));
    });
    let output = render(&mut state, &mut sql);
    assert!(text_position(&output.shapes, &sql).is_some(), "The whole document must paint before analysis is available");
    let job = state.job.as_ref().unwrap();
    assert_eq!(job.text, sql);
    assert!(job.sections.len() > 1000, "Syntax colouring must not wait for analysis");
    assert!(state.analysis_worker.is_some());
    assert!(state.syntax.is_empty());
    assert!(state.action_cache.is_none());
    let diagnostics = crate::dbms::sql_server::syntax::check_all(&sql);
    sender.send((diagnostics, Vec::new())).unwrap();
    render(&mut state, &mut sql);
    assert_eq!(state.syntax.len(), 1);
    assert!(state.analysis_worker.is_none());
    assert!(state.action_cache.is_some());

    // Exercise the real background worker as well, not just result delivery.
    sql = "SELECTt 1;\nSELECTt 2;".into();
    state.update_analysis(&ctx, &sql, &[], "");
    assert!(state.analysis_worker.is_some());
    assert!(state.syntax.is_empty(), "An edit must clear old errors immediately");
    assert!(state.action_cache.is_none());
    settle_analysis(&mut state, &ctx, &sql, &[], "");
    assert_eq!(state.syntax.len(), 2);
    let output = render(&mut state, &mut sql);
    let bulbs = output.shapes.iter().filter(|shape| matches!(&shape.shape,
        egui::Shape::Circle(circle) if circle.radius == 5.0 && circle.stroke.width > 0.0)).count();
    assert_eq!(bulbs, 2);
}

#[test]
fn background_analysis_discards_stale_results_coalesces_edits_and_surfaces_failures() {
    use er_diagrams::test_support::editor::query_analysis_worker::AnalysisWorker;
    use er_diagrams::test_support::editor::query_action_cache::QueryActionCache;
    let ctx = egui::Context::default();
    let mut state = State::default();
    let (sender, receiver) = std::sync::mpsc::channel();
    let old = "SELECTt 1;";
    state.analysis_worker = Some(AnalysisWorker {
        key: QueryActionCache::new(old, &[], "", Vec::new()), receiver,
    });
    for sql in ["SELECTt 2", "SELECTt 3", "SELECT 4;"] {
        state.update_analysis(&ctx, sql, &[], "");
        assert!(state.analysis_worker.as_ref().unwrap().key.matches(old, &[], ""),
            "Edits must reuse the in-flight worker rather than spawn more");
        assert!(state.syntax.is_empty());
    }
    sender.send((crate::dbms::sql_server::syntax::check_all(old), Vec::new())).unwrap();
    state.update_analysis(&ctx, "SELECT 4;", &[], "");
    assert!(state.syntax.is_empty(), "Stale diagnostics must never be shown");
    assert!(state.analysis_worker.as_ref().unwrap().key.matches("SELECT 4;", &[], ""));
    settle_analysis(&mut state, &ctx, "SELECT 4;", &[], "");
    assert!(state.syntax.is_empty());

    let (sender, receiver) = std::sync::mpsc::channel();
    drop(sender);
    state.action_cache = None;
    state.analysis_worker = Some(AnalysisWorker {
        key: QueryActionCache::new("SELECT 4;", &[], "", Vec::new()), receiver,
    });
    state.update_analysis(&ctx, "SELECT 4;", &[], "");
    assert!(state.analysis_error.as_ref().unwrap().contains("stopped"));
    assert!(state.analysis_worker.is_none());
    state.update_analysis(&ctx, "SELECT 4;", &[], "");
    assert!(state.analysis_error.is_some(), "A failed worker must not be reported as a successful syntax check or retry each repaint");
}

#[test]
fn background_analysis_invalidates_on_schema_names_but_not_layout_or_index_metadata() {
    use crate::diagram::{Diagram, models::Schema};
    let ctx = egui::Context::default();
    let mut diagram = Diagram::new();
    diagram.add_table();
    diagram.tables[0].schema_name = Some("dbo".into());
    diagram.tables[0].name = "Customer".into();
    diagram.tables[0].columns[0].name = "CustomerID".into();
    let mut schema = Schema {
        tables: diagram.tables, relationships: vec![], procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: vec![], refresh_baseline: None, island_names: vec![],
    };
    let mut state = State::default();
    let sql = "SELECT customerid FROM dbo.customer";
    settle_analysis(&mut state, &ctx, sql, &[("db", "db", &schema)], "db");
    assert!(state.action_cache.as_ref().unwrap().actions.iter().any(|action| action.replacement == "CustomerID"));
    schema.tables[0].x += 10.0;
    schema.tables[0].native = Some(Default::default());
    state.update_analysis(&ctx, sql, &[("db", "db", &schema)], "db");
    assert!(state.analysis_worker.is_none());
    schema.tables[0].columns[0].name = "CUSTOMERID".into();
    state.update_analysis(&ctx, sql, &[("db", "db", &schema)], "db");
    assert!(state.analysis_worker.is_some());
    assert!(state.action_cache.is_none());
    settle_analysis(&mut state, &ctx, sql, &[("db", "db", &schema)], "db");
    assert!(state.action_cache.as_ref().unwrap().actions.iter().any(|action| action.replacement == "CUSTOMERID"));
}

#[test]
fn tentative_recovery_is_visible_in_the_error_popup_and_never_changes_sql() {
    for original in [
        "SELECT 1;\n/* unclosed\nSELECTt 2;\nSELECTt 3;",
        "SELECT (\nSELECTt 2\nSELECTt 3",
        "SELECT 'unfinished\nSELECTt 2\nSELECTt 3",
    ] {
    let ctx = egui::Context::default();
    let mut sql = original.to_owned();
    let mut state = State::default();
    let frame = |sql: &mut String, state: &mut State, events| {
        settle_analysis(state, &ctx, sql, &[], "");
        crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 500.0))),
            events, ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| {
                show(ui, 1, sql, state, 240.0, None, "", &[], false, 100)
            });
        })
    };
    frame(&mut sql, &mut state, vec![]);
    let output = frame(&mut sql, &mut state, vec![]);
    assert_eq!(state.syntax.len(), 3);
    assert!(state.syntax[1..].iter().all(|error| error.tentative));
    assert!(state.action_cache.as_ref().unwrap().actions.is_empty());
    let mut bulbs = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Circle(circle) if circle.radius == 5.0 && circle.stroke.width > 0.0 =>
            Some(circle.center + Vec2::new(0.0, 3.0)),
        _ => None,
    }).collect::<Vec<_>>();
    bulbs.sort_by(|a, b| a.y.total_cmp(&b.y));
    assert_eq!(bulbs.len(), 3);
    let pos = bulbs[1];
    let pointer = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    frame(&mut sql, &mut state, vec![egui::Event::PointerMoved(pos), pointer(true)]);
    frame(&mut sql, &mut state, vec![pointer(false)]);
    let output = frame(&mut sql, &mut state, vec![]);
    assert!(text_position(&output.shapes, "Tentative finding after syntax recovery").is_some());
    assert!(text_position(&output.shapes, "Replace 'SELECTt' with 'SELECT'").is_none());
    assert_eq!(sql, original);
    assert!(!state.update_actions(&sql, &[], ""));
    }
}

#[test]
fn repeated_syntax_errors_have_separate_bulbs_underlines_and_targeted_fixes() {
    let ctx = egui::Context::default();
    let mut sql = "SELECTt 1;\nSELECTt 2;\nSELECTt 3;".to_owned();
    let mut state = State::default();
    let frame = |sql: &mut String, state: &mut State, events| {
        settle_analysis(state, &ctx, sql, &[], "");
        crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 500.0))),
            events, ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| {
                show(ui, 1, sql, state, 240.0, None, "", &[], false, 100)
            });
        })
    };
    frame(&mut sql, &mut state, vec![]);
    let output = frame(&mut sql, &mut state, vec![]);
    assert_eq!(state.syntax.len(), 3);
    assert_eq!(state.action_cache.as_ref().unwrap().actions.len(), 3);
    let mut bulbs = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Circle(circle) if circle.radius == 5.0 && circle.stroke.width > 0.0 =>
            Some(circle.center + Vec2::new(0.0, 3.0)),
        _ => None,
    }).collect::<Vec<_>>();
    bulbs.sort_by(|a, b| a.y.total_cmp(&b.y));
    assert_eq!(bulbs.len(), 3, "Each erroneous line must have its own bulb");
    let underlines = output.shapes.iter().filter(|shape| matches!(&shape.shape,
        egui::Shape::Path(path) if path.points.len() > 3
            && path.stroke.color == eframe::epaint::ColorMode::Solid(ctx.style_of(ctx.theme()).visuals.error_fg_color))).count();
    assert_eq!(underlines, 3, "Each error must be underlined");
    let pointer = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    let pos = bulbs[1];
    frame(&mut sql, &mut state, vec![egui::Event::PointerMoved(pos), pointer(pos, true)]);
    frame(&mut sql, &mut state, vec![pointer(pos, false)]);
    let output = frame(&mut sql, &mut state, vec![]);
    let pos = text_position(&output.shapes, "Replace 'SELECTt' with 'SELECT'").unwrap() + Vec2::new(10.0, 5.0);
    frame(&mut sql, &mut state, vec![egui::Event::PointerMoved(pos), pointer(pos, true)]);
    frame(&mut sql, &mut state, vec![pointer(pos, false)]);
    assert_eq!(sql, "SELECTt 1;\nSELECT 2;\nSELECTt 3;");
    frame(&mut sql, &mut state, vec![]);
    assert_eq!(state.syntax.len(), 2);
    assert!(!state.update_actions(&sql, &[], ""), "Diagnostics/actions must remain cached on unchanged frames");
    sql = "SELECT 1;\nSELECT 2;\nSELECT 3;".into();
    frame(&mut sql, &mut state, vec![]);
    assert!(state.syntax.is_empty());
}

#[test]
fn sql_action_analysis_is_reused_until_text_or_name_metadata_changes() {
    use crate::diagram::{Diagram, models::Schema};
    let mut diagram = Diagram::new();
    diagram.add_table();
    diagram.tables[0].schema_name = Some("dbo".into());
    diagram.tables[0].name = "Customer".into();
    diagram.tables[0].columns[0].name = "CustomerID".into();
    let mut schema = Schema {
        tables: diagram.tables, relationships: vec![], procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: vec![],
        refresh_baseline: None, island_names: vec![],
    };
    let sql = "SELECT customerid FROM dbo.customer";
    let mut state = State::default();
    assert!(state.update_actions(sql, &[("Example", "Example", &schema)], "Example"));
    let replacements = |state: &State| state.action_cache.as_ref().unwrap().actions.iter()
        .map(|action| action.replacement.clone()).collect::<Vec<_>>();
    assert!(replacements(&state).contains(&"CustomerID".to_owned()));
    assert!(replacements(&state).contains(&"Customer".to_owned()));
    for _ in 0..100 {
        assert!(!state.update_actions(sql, &[("Example", "Example", &schema)], "Example"));
    }
    // Layout and unrelated column metadata do not affect name resolution.
    schema.tables[0].x += 40.0;
    schema.tables[0].columns[0].nullable = !schema.tables[0].columns[0].nullable;
    assert!(!state.update_actions(sql, &[("Example", "Example", &schema)], "Example"));
    schema.tables[0].columns[0].name = "CUSTOMERID".into();
    assert!(state.update_actions(sql, &[("Example", "Example", &schema)], "Example"));
    assert!(replacements(&state).contains(&"CUSTOMERID".to_owned()));
    schema.tables[0].name = "CUSTOMER".into();
    assert!(state.update_actions(sql, &[("Example", "Example", &schema)], "Example"));
    assert!(replacements(&state).contains(&"CUSTOMER".to_owned()));
    assert!(state.update_actions(sql, &[("Example", "RenamedDatabase", &schema)], "Example"));
    assert!(state.update_actions(sql, &[("NewLookup", "RenamedDatabase", &schema)], "Example"));
    assert!(state.update_actions(sql, &[("NewLookup", "RenamedDatabase", &schema)], "NewLookup"));
    assert!(state.update_actions("SELECT 1", &[("NewLookup", "RenamedDatabase", &schema)], "NewLookup"));
    assert!(replacements(&state).is_empty());
    assert!(state.update_actions(sql, &[], "NewLookup"));
    assert!(replacements(&state).is_empty());
    assert!(!state.update_actions(sql, &[], "NewLookup"));
}

#[test]
fn sql_action_cache_retains_keyword_fixes_without_schema_and_refreshes_errors() {
    let mut state = State::default();
    assert!(state.update_actions("select 1", &[], ""));
    assert!(state.action_cache.as_ref().unwrap().actions.iter()
        .any(|action| action.replacement == "SELECT"));
    assert!(!state.update_actions("select 1", &[], ""));
    assert!(state.update_actions("SELEC 1", &[], ""));
    assert!(!state.syntax.is_empty());
    assert!(state.action_cache.as_ref().unwrap().actions.iter()
        .any(|action| action.replacement == "SELECT"));
    assert!(!state.update_actions("SELEC 1", &[], ""));
    assert!(state.update_actions("SELECT 1", &[], ""));
    assert!(state.syntax.is_empty());
    assert!(state.action_cache.as_ref().unwrap().actions.is_empty());
}

#[test]
fn light_sql_colors_match_ssms_for_creation_scripts() {
    let text = "CREATE TABLE [dbo].[Example] ([id] tinyint NOT NULL, [name] nvarchar(25), [stamp] datetime);\nSELECT N'it''s red', COUNT(*) FROM [Example]; -- green\n/* outer /* nested */ comment */";
    let job = highlight(text, &FontId::monospace(14.0), false).unwrap();
    assert_eq!(job.text, text);
    let color = |word: &str| {
        let offset = text.find(word).unwrap();
        job.sections
            .iter()
            .find(|part| part.byte_range.start.0 <= offset && offset < part.byte_range.end.0)
            .unwrap()
            .format
            .color
    };
    for keyword in [
        "CREATE", "TABLE", "tinyint", "nvarchar", "datetime", "SELECT", "FROM",
    ] {
        assert_eq!(color(keyword), Color32::BLUE, "{keyword}");
    }
    for identifier in ["dbo", "Example", "id", "25"] {
        assert_eq!(color(identifier), Color32::BLACK, "{identifier}");
    }
    assert_eq!(color("NOT"), Color32::from_rgb(128, 128, 128));
    assert_eq!(color("NULL"), Color32::from_rgb(128, 128, 128));
    assert_eq!(color("it''s"), Color32::RED);
    assert_eq!(color("COUNT"), Color32::from_rgb(255, 0, 255));
    assert_eq!(color("--"), Color32::from_rgb(0, 128, 0));
    assert_eq!(color("nested"), Color32::from_rgb(0, 128, 0));
}

#[test]
fn ssms_highlighting_handles_unfinished_and_escaped_tokens() {
    for text in [
        "SELECT [odd]]name], \"quoted\"\"name\", 'é界'",
        "SELECT 'unfinished",
        "/* unfinished",
        "SELECT [unfinished",
        "SELECT N'",
    ] {
        let job = highlight(text, &FontId::monospace(14.0), false).unwrap();
        assert_eq!(job.text, text);
    }
}

#[test]
fn sql_highlighting_preserves_text_and_colors_tokens() {
    let text = "SELECT [Name], 'hello'\n-- comment\nFROM [Person]";
    for dark in [false, true] {
        let job = highlight(text, &FontId::monospace(14.0), dark).unwrap();
        assert_eq!(job.text, text);
        let color = |word: &str| {
            let offset = text.find(word).unwrap();
            job.sections
                .iter()
                .find(|s| s.byte_range.start.0 <= offset && offset < s.byte_range.end.0)
                .unwrap()
                .format
                .color
        };
        assert_ne!(color("SELECT"), color("hello"));
        assert_ne!(color("SELECT"), color("--"));
    }
}

fn text_position(shapes: &[egui::epaint::ClippedShape], text: &str) -> Option<Pos2> {
    fn find(shape: &egui::Shape, text: &str) -> Option<Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == text => Some(t.pos),
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, text)),
            _ => None,
        }
    }
    shapes.iter().find_map(|s| find(&s.shape, text))
}

#[test]
fn editor_shows_line_numbers_and_accepts_input() {
    let ctx = egui::Context::default();
    let mut sql = "SELECT 1\nFROM table_name\n".to_owned();
    let mut state = State::default();
    let frame = |sql: &mut String, state: &mut State, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(700.0, 500.0),
                )),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    show(ui, 1, sql, state, 200.0, None, "", &[], false, 100)
                });
            },
        )
    };
    let output = frame(&mut sql, &mut state, vec![]);
    let one = text_position(&output.shapes, "1").unwrap();
    let two = text_position(&output.shapes, "2").unwrap();
    let three = text_position(&output.shapes, "3").unwrap();
    assert!(one.y < two.y && two.y < three.y);
    let sql_pos = text_position(&output.shapes, &sql).unwrap();
    assert!((sql_pos.y - one.y).abs() < 2.0);
    let pos = sql_pos + Vec2::new(3.0, 3.0);
    let pointer = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = frame(
        &mut sql,
        &mut state,
        vec![egui::Event::PointerMoved(pos), pointer(true)],
    );
    let _ = frame(&mut sql, &mut state, vec![pointer(false)]);
    let _ = frame(&mut sql, &mut state, vec![egui::Event::Text("X".into())]);
    assert!(sql.contains("XSELECT"), "{sql}");
    assert!(state.error.is_none());
}

#[test]
fn gutter_scrolls_with_sql_lines() {
    let ctx = egui::Context::default();
    let mut sql = (1..=100)
        .map(|i| format!("SELECT {i};\n"))
        .collect::<String>();
    let mut state = State::default();
    let frame = |sql: &mut String, state: &mut State, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(700.0, 500.0),
                )),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    show(ui, 1, sql, state, 150.0, None, "", &[], false, 100)
                });
            },
        )
    };
    let before = frame(&mut sql, &mut state, vec![]);
    let sql_y = text_position(&before.shapes, &sql).unwrap().y;
    let scroll = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, -180.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = frame(
        &mut sql,
        &mut state,
        vec![egui::Event::PointerMoved(Pos2::new(100.0, 70.0)), scroll],
    );
    let after = frame(&mut sql, &mut state, vec![]);
    let after_y = text_position(&after.shapes, &sql).unwrap().y;
    assert!(after_y < sql_y, "SQL did not scroll");
    let number = (2..=100)
        .find_map(|i| text_position(&after.shapes, &i.to_string()).map(|pos| (i, pos)))
        .unwrap();
    let expected = after_y
        + (number.0 - 1) as f32 * ctx.fonts_mut(|f| f.row_height(state.font.as_ref().unwrap()));
    assert!(
        (number.1.y - expected).abs() < 3.0,
        "line number and SQL are misaligned"
    );
}

#[test]
fn completion_popup_inserts_table_with_enter_and_keeps_focus() {
    let ctx = egui::Context::default();
    let mut diagram = crate::diagram::Diagram::new();
    diagram.add_table();
    diagram.tables[0].schema_name = Some("dbo".into());
    diagram.tables[0].name = "Customers".into();
    let schema = crate::diagram::models::Schema {
        tables: diagram.tables,
        relationships: vec![],
        procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    };
    let mut sql = "SELECT * FROM ".to_owned();
    let mut state = State::default();
    let frame = |sql: &mut String, state: &mut State, events| {
        settle_analysis(state, &ctx, sql, &[("example", "example", &schema)], "example");
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(700.0, 500.0),
                )),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    show(
                        ui,
                        1,
                        sql,
                        state,
                        200.0,
                        Some(&schema),
                        "example",
                        &[],
                        false,
                        100,
                    )
                });
            },
        )
    };
    let output = frame(&mut sql, &mut state, vec![]);
    let text = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == sql => Some(t),
            _ => None,
        })
        .unwrap();
    let pos = text.pos + Vec2::new(text.galley.size().x + 2.0, 3.0);
    let pointer = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(
        &mut sql,
        &mut state,
        vec![egui::Event::PointerMoved(pos), pointer(true)],
    );
    frame(&mut sql, &mut state, vec![pointer(false)]);
    frame(&mut sql, &mut state, vec![egui::Event::Text("cus".into())]);
    let popup = frame(&mut sql, &mut state, vec![]);
    assert!(text_position(&popup.shapes, "dbo.Customers").is_some());
    frame(
        &mut sql,
        &mut state,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(sql, "SELECT * FROM dbo.Customers");
    frame(&mut sql, &mut state, vec![egui::Event::Text(" ".into())]);
    assert_eq!(sql, "SELECT * FROM dbo.Customers ");
    sql = "SELECTt TOP (1000) [Name] FROM dbo.Customers".into();
    let output = frame(&mut sql, &mut state, vec![]);
    assert_eq!(state.syntax.first().unwrap().range, 0..7);
    assert!(
        output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Path(path) if path.points.len() > 3))
    );
    let bulb = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Circle(circle) if circle.radius == 5.0 => {
                Some(circle.center + Vec2::new(0.0, 3.0))
            }
            _ => None,
        })
        .unwrap();
    let pointer = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(
        &mut sql,
        &mut state,
        vec![egui::Event::PointerMoved(bulb), pointer(bulb, true)],
    );
    frame(&mut sql, &mut state, vec![pointer(bulb, false)]);
    let output = frame(&mut sql, &mut state, vec![]);
    let pos = text_position(&output.shapes, "Replace 'SELECTt' with 'SELECT'").unwrap()
        + Vec2::new(10.0, 5.0);
    frame(
        &mut sql,
        &mut state,
        vec![egui::Event::PointerMoved(pos), pointer(pos, true)],
    );
    frame(&mut sql, &mut state, vec![pointer(pos, false)]);
    assert_eq!(sql, "SELECT TOP (1000) [Name] FROM dbo.Customers");
    assert!(state.syntax.is_empty());
    sql = "SELECT TOP (1000) [Name] FROM dbo.Customers".into();
    frame(&mut sql, &mut state, vec![]);
    assert!(state.syntax.is_empty());
}
