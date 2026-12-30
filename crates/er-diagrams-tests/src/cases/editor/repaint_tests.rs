use super::*;
use crate::diagram::models::Dbms;
use er_diagrams::test_support::editor::{
    graph_cache::GraphCache, query_editor::State, query_results, query_session::ResultSet,
    table_type_cache::TableTypeCache,
};
use std::sync::Arc;

#[test]
fn database_result_errors_are_logged_once_and_do_not_panic_or_repeat_on_poll() {
    use er_diagrams::test_support::{error_log, editor::query_session::{SessionEvent, QueryResult}};
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let mut editor = Editor::new_inner(Ok(settings.clone()), false);
    editor.queries.open_tab(None, None);
    let (sender, receiver) = std::sync::mpsc::channel();
    let session = &mut editor.queries.tabs[0].session;
    session.receiver = Some(receiver);
    session.running = true;
    sender.send(SessionEvent::Result(QueryResult {
        failed: true, message: "Query failed: invalid column".into(), ..Default::default()
    })).unwrap();
    editor.poll_queries();
    assert!(editor.queries.tabs[0].messages);
    assert!(!editor.queries.tabs[0].session.running);
    let first = std::fs::read_to_string(error_log::path(&settings)).unwrap();
    assert!(first.contains("invalid column"));
    assert!(first.contains("query-session"));
    for _ in 0..100 { editor.poll_queries(); }
    assert_eq!(first, std::fs::read_to_string(error_log::path(&settings)).unwrap());
    let session = &mut editor.queries.tabs[0].session;
    let (sender, receiver) = std::sync::mpsc::channel();
    session.receiver = Some(receiver);
    session.running = true;
    sender.send(SessionEvent::Result(QueryResult {
        transaction_check_error: Some("permission denied".into()),
        message: "Transaction state is unknown: permission denied".into(), ..Default::default()
    })).unwrap();
    editor.poll_queries();
    assert_eq!(std::fs::read_to_string(error_log::path(&settings)).unwrap().lines().count(), 2);
}

#[test]
fn graph_analysis_reuses_results_on_repaint_and_invalidates_relevant_changes() {
    let ctx = egui::Context::default();
    let id = egui::Id::unique("graph-cache-test");
    let mut diagram = Diagram::new();
    let first = diagram.add_table();
    let second = diagram.add_table();
    let a = diagram.tables[0].columns[0].id;
    let b = diagram.tables[1].columns[0].id;
    diagram.relationships.push(Relationship {
        id: 100,
        from_table: second,
        from_column: b,
        to_table: first,
        to_column: a,
        foreign_key: None,
    });
    let graph = GraphCache::get(&ctx, id, &diagram.tables, &diagram.relationships);
    assert_eq!(graph.depths, diagram.dependency_depths());
    assert_eq!(graph.rows, logical_grid::rows(&diagram));
    assert_eq!(graph.islands.len(), 1);
    for _ in 0..100 {
        assert!(Arc::ptr_eq(
            &graph,
            &GraphCache::get(&ctx, id, &diagram.tables, &diagram.relationships)
        ));
    }
    diagram.tables[0].x += 200.0;
    diagram.tables[0].columns[0].data_type = "nvarchar(50)".into();
    assert!(Arc::ptr_eq(
        &graph,
        &GraphCache::get(&ctx, id, &diagram.tables, &diagram.relationships)
    ));
    diagram.tables[0].columns[0].primary_key = false;
    let changed = GraphCache::get(&ctx, id, &diagram.tables, &diagram.relationships);
    assert!(!Arc::ptr_eq(&graph, &changed));
    assert_eq!(changed.rows, logical_grid::rows(&diagram));
    diagram.tables[0].name = "Renamed".into();
    let renamed = GraphCache::get(&ctx, id, &diagram.tables, &diagram.relationships);
    assert!(!Arc::ptr_eq(&changed, &renamed));
    diagram.relationships.clear();
    let disconnected = GraphCache::get(&ctx, id, &diagram.tables, &diagram.relationships);
    assert!(!Arc::ptr_eq(&renamed, &disconnected));
    assert!(disconnected.islands.is_empty());
    assert_eq!(disconnected.disconnected.len(), 2);
    let members = vec![first, second];
    let stale = disconnected.cycle_groups(&ctx, &members);
    assert_eq!(stale.1.len(), 2);
    assert!(Arc::ptr_eq(
        &stale,
        &disconnected.cycle_groups(&ctx, &members)
    ));
}

#[test]
fn native_type_validation_is_cached_and_invalidated_by_column_edits_and_dbms() {
    let ctx = egui::Context::default();
    let id = egui::Id::unique("type-cache-test");
    let mut diagram = Diagram::new();
    diagram.add_table();
    let columns = &mut diagram.tables[0].columns;
    columns[0].data_type = "int".into();
    let cache = TableTypeCache::get(&ctx, id, columns, crate::system(Dbms::SqlServer));
    assert!(cache.errors.iter().all(Option::is_none));
    for _ in 0..100 {
        assert!(Arc::ptr_eq(
            &cache,
            &TableTypeCache::get(&ctx, id, columns, crate::system(Dbms::SqlServer))
        ));
    }
    columns[0].data_type = "nvarchar(99999)".into();
    let changed = TableTypeCache::get(&ctx, id, columns, crate::system(Dbms::SqlServer));
    assert!(!Arc::ptr_eq(&cache, &changed));
    assert!(changed.errors[0].is_some());
    let sqlite = TableTypeCache::get(&ctx, id, columns, crate::system(Dbms::Sqlite));
    assert!(!Arc::ptr_eq(&changed, &sqlite));
}

#[test]
fn referenced_database_scanning_runs_only_after_text_changes() {
    let mut state = State::default();
    let sql = "SELECT * FROM OtherDb.dbo.Customer";
    assert!(state.update_references(sql));
    assert_eq!(state.referenced_databases, ["OtherDb"]);
    for _ in 0..100 {
        assert!(!state.update_references(sql));
    }
    assert!(state.update_references("SELECT 1"));
    assert!(state.referenced_databases.is_empty());
    assert!(!state.update_references("SELECT 1"));
}

#[test]
fn large_query_results_render_only_visible_rows_and_reach_the_last_result() {
    let ctx = egui::Context::default();
    let sets = (0..3)
        .map(|set| ResultSet {
            columns: vec!["Value".into()],
            rows: (0..4000)
                .map(|row| {
                    vec![if row % 17 == 1 {
                        format!("set{set}-row{row}\nsecond line\nthird line")
                    } else {
                        format!("set{set}-row{row}")
                    }]
                })
                .collect(),
            truncated: false,
        })
        .collect::<Vec<_>>();
    let mut scroll = None;
    let mut frame = || {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 400.0))),
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    scroll = Some(query_results::show(ui, 123, &sets));
                });
            },
        )
    };
    let _ = frame();
    let output = frame();
    drop(frame);
    fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        fn collect(shape: &egui::Shape, values: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) => values.push(text.galley.text().to_owned()),
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        collect(shape, values);
                    }
                }
                _ => {}
            }
        }
        let mut values = vec![];
        for shape in shapes {
            collect(&shape.shape, &mut values);
        }
        values
    }
    let values = texts(&output.shapes);
    assert!(values.iter().any(|text| text == "set0-row0"));
    assert!(values.iter().filter(|text| text.starts_with("set")).count() < 40);
    let scroll = scroll.unwrap();
    assert!(
        scroll.content_size.y > scroll.inner_rect.height(),
        "{:?} {:?}",
        scroll.content_size,
        scroll.inner_rect
    );
    ctx.style_mut_of(ctx.theme(), |style| {
        style.spacing.scroll.kinetic.rubber_band = false
    });
    let mut values = vec![];
    for frame in 0..5 {
        let output = crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 400.0))),
                events: if frame == 0 {
                    vec![egui::Event::PointerMoved(
                        scroll.inner_rect.min + Vec2::new(25.0, 60.0),
                    )]
                } else {
                    vec![egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: Vec2::new(0.0, -250_000.0),
                        modifiers: egui::Modifiers::NONE,
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                    }]
                },
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    query_results::show(ui, 123, &sets);
                });
            },
        );
        values = texts(&output.shapes);
    }
    assert!(
        values.iter().any(|text| text == "set2-row3999"),
        "{values:?}"
    );
    assert!(values.iter().filter(|text| text.starts_with("set")).count() < 40);
}

#[test]
fn workspace_saves_wait_for_idle_and_do_not_rewrite_on_repaints() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut editor = Editor::new(Ok(path.clone()));
    editor.save_workspace_if_changed().unwrap();
    let original = std::fs::read(&path).unwrap();
    let ctx = egui::Context::default();
    let mut frame = |time, width| {
        editor.explorer.width = width;
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                time: Some(time),
                ..Default::default()
            },
            |_| {
                editor.save_workspace_after_idle(&ctx).unwrap();
            },
        );
    };
    frame(0.0, 300.0);
    frame(0.1, 320.0);
    frame(0.2, 340.0);
    assert_eq!(std::fs::read(&path).unwrap(), original);
    frame(0.6, 340.0);
    let saved = std::fs::read(&path).unwrap();
    assert_ne!(saved, original);
    frame(0.7, 340.0);
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    drop(frame);
    assert!(editor.workspace_pending.is_none());
    std::fs::remove_file(&path).unwrap();
    crate::editor::test_frame(
        &ctx,
        egui::RawInput {
            time: Some(0.8),
            ..Default::default()
        },
        |_| {
            editor.save_workspace_after_idle(&ctx).unwrap();
        },
    );
    assert!(
        !path.exists(),
        "An unchanged repaint must not rewrite settings"
    );
    editor.save_workspace().unwrap();
    assert!(path.exists(), "An explicit save must write immediately");
}

#[test]
fn unchanged_physical_sync_preserves_model_allocations() {
    use crate::diagram::models::{ImportedModels, PhysicalModel, Schema};
    let mut editor = Editor::new(Err("no settings".into()));
    editor.diagram.add_table();
    let schema = Schema {
        tables: editor.diagram.tables.clone(),
        relationships: vec![],
        procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: vec![],
        refresh_baseline: None,
        island_names: vec![],
    };
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            schema,
            dbms: Some(Dbms::Sqlite),
            actuals: vec![],
            presentation: Default::default(),
        }],
    });
    editor.ensure_physical(0, 0);
    let before = editor.diagram.models[0].physical_models[0]
        .schema
        .tables
        .as_ptr();
    for _ in 0..100 {
        editor.sync_physical(0, 0, false);
    }
    assert_eq!(
        before,
        editor.diagram.models[0].physical_models[0]
            .schema
            .tables
            .as_ptr()
    );
    editor
        .physical_editors
        .get_mut(&(0, 0))
        .unwrap()
        .diagram
        .tables[0]
        .name = "Changed".into();
    editor.sync_physical(0, 0, false);
    assert_eq!(
        editor.diagram.models[0].physical_models[0].schema.tables[0].name,
        "Changed"
    );
}

#[test]
fn result_layout_reuses_data_and_preserves_multiline_row_heights() {
    use er_diagrams::test_support::editor::query_result_layout::QueryResultLayout;
    let ctx = egui::Context::default();
    let id = egui::Id::unique("result-layout-test");
    let mut sets = vec![ResultSet {
        columns: vec!["Name".into()],
        rows: vec![vec!["one\ntwo\nthree".into()], vec!["last".into()]],
        truncated: false,
    }];
    let layout = QueryResultLayout::get(&ctx, id, &sets);
    // Title and header occupy one line each; the first value occupies three.
    assert_eq!(layout.offset(3, 10.0, 2.0), 56.0);
    for _ in 0..100 {
        assert!(Arc::ptr_eq(
            &layout,
            &QueryResultLayout::get(&ctx, id, &sets)
        ));
    }
    let visible = layout.visible(
        Rect::from_min_max(Pos2::new(0.0, 25.0), Pos2::new(200.0, 54.0)),
        10.0,
        2.0,
    );
    assert!(visible.contains(&2));
    sets[0].rows[0][0] = "single line".into();
    let changed = QueryResultLayout::get(&ctx, id, &sets);
    assert!(!Arc::ptr_eq(&layout, &changed));
    assert_eq!(changed.offset(3, 10.0, 2.0), 36.0);
}

#[test]
fn import_preview_analysis_is_reused_and_updates_errors_after_edits() {
    use er_diagrams::test_support::editor::import_preview_cache::ImportPreviewCache;
    let ctx = egui::Context::default();
    let mut table = crate::import::csv::InferredTable {
        layout: Default::default(),
        name: "Example".into(),
        schema_name: None,
        json_table_prefix: None,
        columns: vec![crate::import::csv::InferredColumn {
            name: "Id".into(),
            data_type: "INTEGER".into(),
            length: None,
            nullable: false,
            primary_key: true,
            json: Default::default(),
        }],
        rows: 10,
    };
    let cache = ImportPreviewCache::table(&ctx, &table);
    assert_eq!(cache.summary, Ok((1, 0)));
    for _ in 0..100 {
        assert!(Arc::ptr_eq(
            &cache,
            &ImportPreviewCache::table(&ctx, &table)
        ));
    }
    table.columns[0].name.clear();
    let invalid = ImportPreviewCache::table(&ctx, &table);
    assert!(!Arc::ptr_eq(&cache, &invalid));
    assert!(invalid.summary.is_err());
    table.columns[0].name = "Id".into();
    let mut preview = crate::import::ImportPreview { database_properties: None,
        case_sensitive_names: false,
        warnings: Vec::new(),
        procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: vec![],
        table_definitions: vec![],
        native_types: vec![],
        tables: vec![table],
        selected: vec![true],
        links: vec![],
        layout: Default::default(),
    };
    let database = ImportPreviewCache::database(&ctx, &preview);
    assert_eq!(database.summary, Ok((1, 0)));
    assert!(Arc::ptr_eq(
        &database,
        &ImportPreviewCache::database(&ctx, &preview)
    ));
    preview.tables[0].schema_name = Some("odd.schema".into());
    let updated = ImportPreviewCache::database(&ctx, &preview);
    assert!(!Arc::ptr_eq(&database, &updated));
    assert_eq!(updated.summary, Ok((1, 0)));
    preview.case_sensitive_names = true;
    let policy_changed = ImportPreviewCache::database(&ctx, &preview);
    assert!(!Arc::ptr_eq(&updated, &policy_changed));
    assert_eq!(policy_changed.summary, Ok((1, 0)));
    preview.tables[0].schema_name = Some(String::new());
    assert!(ImportPreviewCache::database(&ctx, &preview).summary.is_err());
    preview.tables[0].schema_name = Some("odd.schema".into());
    preview.selected[0] = false;
    assert!(
        ImportPreviewCache::database(&ctx, &preview)
            .summary
            .is_err()
    );
}

#[test]
fn routing_fast_path_preserves_allocations_and_invalidates_changed_geometry() {
    use er_diagrams::test_support::editor::routing::{Geometry, RouteCache};
    let ctx = egui::Context::default();
    let mut diagram = Diagram::new();
    let table = diagram.add_table();
    let mut routes = RouteCache::default();
    routes.update(&diagram, &ctx);
    let before = routes.geometry.as_ref().unwrap().tables[&table]
        .columns
        .as_ptr();
    for _ in 0..100 {
        routes.update(&diagram, &ctx);
    }
    assert_eq!(
        before,
        routes.geometry.as_ref().unwrap().tables[&table]
            .columns
            .as_ptr()
    );
    diagram.tables[0].name = "Changed name".into();
    assert!(routes.geometry.as_ref().unwrap().matches(&diagram));
    diagram.tables[0].x += 10.0;
    assert!(!routes.geometry.as_ref().unwrap().matches(&diagram));
    routes.update(&diagram, &ctx);
    assert_eq!(routes.geometry, Some(Geometry::new(&diagram)));
    diagram.tables[0].columns[0].primary_key ^= true;
    assert!(!routes.geometry.as_ref().unwrap().matches(&diagram));
}

#[test]
fn borrowed_query_snapshot_comparison_tracks_saved_fields_and_tabs() {
    let path = std::path::Path::new("example.json");
    let mut editor = Editor::new(Err("no settings".into()));
    let id = editor.queries.open_tab(None, Some(0));
    editor.queries.tabs[0].sql = "SELECT 1".into();
    let saved = editor.queries.snapshot(path.into(), DesignTab::Query(id));
    for _ in 0..100 {
        assert!(
            editor
                .queries
                .matches_snapshot(&saved, path, DesignTab::Query(id))
        );
    }
    assert!(
        !editor
            .queries
            .matches_snapshot(&saved, path, DesignTab::Logical)
    );
    assert!(!editor.queries.matches_snapshot(
        &saved,
        std::path::Path::new("different.json"),
        DesignTab::Query(id)
    ));
    editor.queries.tabs[0].sql.push_str("00");
    assert!(
        !editor
            .queries
            .matches_snapshot(&saved, path, DesignTab::Query(id))
    );
    editor.queries.tabs[0].sql = saved.tabs[0].sql.clone();
    editor.queries.tabs[0].dbms = Some(Dbms::Sqlite);
    assert!(
        !editor
            .queries
            .matches_snapshot(&saved, path, DesignTab::Query(id))
    );
    editor.queries.tabs[0].dbms = saved.tabs[0].dbms;
    editor.queries.open_tab(None, None);
    assert!(
        editor
            .queries
            .matches_snapshot(&saved, path, DesignTab::Query(id))
    );
    editor.queries.open_tab(None, Some(1));
    assert!(
        !editor
            .queries
            .matches_snapshot(&saved, path, DesignTab::Query(id))
    );
}

#[test]
fn rendered_multiline_result_positions_follow_cached_row_offsets() {
    let ctx = egui::Context::default();
    let sets = vec![ResultSet {
        columns: vec!["Header\nsecond header line".into()],
        rows: vec![vec!["one\ntwo\nthree".into()], vec!["last".into()]],
        truncated: false,
    }];
    let mut line_height = 0.0;
    let mut spacing = 0.0;
    let mut frame = || {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 400.0))),
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    line_height = ui.text_style_height(&egui::TextStyle::Body);
                    spacing = ui.spacing().item_spacing.y;
                    query_results::show(ui, 456, &sets);
                });
            },
        )
    };
    let _ = frame();
    let output = frame();
    drop(frame);
    fn collect(shape: &egui::Shape, values: &mut Vec<(String, Pos2)>) {
        match shape {
            egui::Shape::Text(text) => values.push((text.galley.text().to_owned(), text.pos)),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, values);
                }
            }
            _ => {}
        }
    }
    let mut values = vec![];
    for shape in &output.shapes {
        collect(&shape.shape, &mut values);
    }
    let y = |value: &str| values.iter().find(|(text, _)| text == value).unwrap().1.y;
    let title = y("Result 1");
    assert!(
        (y("one\ntwo\nthree") - title - (3.0 * line_height + 2.0 * spacing)).abs() <= 1.0,
        "{values:?}"
    );
    assert!(
        (y("last") - title - (6.0 * line_height + 3.0 * spacing)).abs() <= 1.0,
        "{values:?}"
    );
}
