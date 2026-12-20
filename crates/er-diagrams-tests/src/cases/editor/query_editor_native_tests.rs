use er_diagrams::test_support::{
    diagram::{Diagram, models::Schema},
    editor::{
        query_editor::{State, show},
        query_editor_backend::{BackendChoice, TextEditorBackend},
        query_editor_scintilla::ScintillaBackend,
        query_completion_worker::{query_at, CompletionWorker},
    },
};
use eframe::egui;
use er_diagrams::test_support::dbms::sql_server::SQL_SERVER;
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
use std::time::{Duration, Instant};

struct Parent(HWND);

impl Parent {
    fn new() -> Self {
        let window = unsafe { CreateWindowExW(0, w("STATIC").as_ptr(), std::ptr::null(),
            WS_OVERLAPPEDWINDOW, -32000, -32000, 800, 600, std::ptr::null_mut(),
            std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null()) };
        assert!(!window.is_null());
        Self(window)
    }

    fn child(&self) -> HWND {
        unsafe {
            let host = FindWindowExW(self.0, std::ptr::null_mut(), w("ER_SQL_EDITOR_HOST").as_ptr(), std::ptr::null());
            assert!(!host.is_null());
            let child = FindWindowExW(host, std::ptr::null_mut(), w("Scintilla").as_ptr(), std::ptr::null());
            assert!(!child.is_null());
            child
        }
    }
}

impl Drop for Parent {
    fn drop(&mut self) { unsafe { DestroyWindow(self.0); } }
}

fn w(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn schema() -> Schema {
    let mut diagram = Diagram::new();
    diagram.add_table();
    diagram.tables[0].schema_name = Some("dbo".into());
    diagram.tables[0].name = "Customer".into();
    diagram.tables[0].columns[0].name = "CustomerID".into();
    Schema { tables: diagram.tables, relationships: vec![], procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: vec![],
        refresh_baseline: None, island_names: vec![] }
}

fn frame(ctx: &egui::Context, sql: &mut String, state: &mut State, schema: Option<&Schema>, time: f64) -> egui::FullOutput {
    let mut output = ctx.run_ui(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(700.0, 500.0))),
        time: Some(time), ..Default::default()
    }, |root| {
        egui::CentralPanel::default().show(root, |ui| {
            show(ui, 1, sql, state, 350.0, schema, "db", &[], false, 100);
        });
    });
    output.textures_delta.clear();
    output
}

#[test]
fn native_backend_sync_preserves_external_edits_and_detects_conflicts() {
    let parent = Parent::new();
    let ctx = egui::Context::default();
    let mut backend = ScintillaBackend::new(parent.0 as usize, &ctx, SQL_SERVER).unwrap();
    let mut sql = "SELECT '\u{1f642}';\r\n".to_owned();
    backend.synchronize(&mut sql).unwrap();
    let child = parent.child();
    let before = sql.clone();
    sql = "SELECT '\u{00e9}';\r\n".into();
    backend.synchronize(&mut sql).unwrap();
    unsafe { SendMessageW(child, 2176, 0, 0); } // SCI_UNDO
    backend.synchronize(&mut sql).unwrap();
    assert_eq!(sql, before, "External replacements must remain undoable");
    unsafe { SendMessageW(child, 2011, 0, 0); } // SCI_REDO
    backend.synchronize(&mut sql).unwrap();
    assert_eq!(sql, "SELECT '\u{00e9}';\r\n");
    unsafe { SendMessageW(child, 2176, 0, 0); }
    sql = "SELECT 123;".into();
    assert!(backend.synchronize(&mut sql).unwrap_err().contains("both"));
    assert_eq!(sql, "SELECT 123;", "Conflicts cannot overwrite either document");
}

#[test]
fn native_query_ui_paints_without_full_document_galleys_and_hides_on_other_tabs() {
    let parent = Parent::new();
    let ctx = egui::Context::default();
    let mut sql = (0..60_000).map(|id| format!("SELECT {id};\r\n")).collect::<String>();
    let original = sql.clone();
    let backend = ScintillaBackend::new(parent.0 as usize, &ctx, SQL_SERVER).unwrap();
    let mut state = State { backend_choice: BackendChoice::Scintilla, backend: Some(Box::new(backend)), ..Default::default() };
    let start = Instant::now();
    let output = frame(&ctx, &mut sql, &mut state, None, 0.0);
    eprintln!("Integrated 60K first frame: {:?}", start.elapsed());
    assert!(state.error.is_none(), "{:?}", state.error);
    assert!(state.job.is_none(), "Native backend cannot build a whole-document egui galley");
    assert!(output.shapes.len() < 200);
    assert_eq!(sql, original);
    let child = parent.child();
    let host = unsafe { GetParent(child) };
    assert_ne!(unsafe { GetWindowLongW(host, GWL_STYLE) } as u32 & WS_VISIBLE, 0);
    er_diagrams::test_support::editor::query_editor_backend::hide(&state);
    assert_eq!(unsafe { GetWindowLongW(host, GWL_STYLE) } as u32 & WS_VISIBLE, 0);
    frame(&ctx, &mut sql, &mut state, None, 0.1);
    assert_ne!(unsafe { GetWindowLongW(host, GWL_STYLE) } as u32 & WS_VISIBLE, 0);
    unsafe { SendMessageW(child, WM_KEYDOWN, 0x74, 0); } // VK_F5
    frame(&ctx, &mut sql, &mut state, None, 0.2);
    assert!(state.execute_requested, "F5 in the native child must reach the query tab");
}

#[test]
fn native_diagnostics_convert_unicode_character_offsets_to_byte_ranges() {
    let parent = Parent::new();
    let ctx = egui::Context::default();
    let mut sql = "-- \u{4e2d}\u{1f642}\r\nSELECTt 1;\r\nSELECTt 2;".to_owned();
    let backend = ScintillaBackend::new(parent.0 as usize, &ctx, SQL_SERVER).unwrap();
    let mut state = State { backend_choice: BackendChoice::Scintilla, backend: Some(Box::new(backend)), ..Default::default() };
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut time = 0.0;
    loop {
        frame(&ctx, &mut sql, &mut state, None, time);
        assert!(state.error.is_none(), "{:?}", state.error);
        if state.analysis_worker.is_none() { break; }
        assert!(Instant::now() < deadline);
        time += 0.02;
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(state.syntax.len(), 2);
    let child = parent.child();
    let at = sql.find("SELECTt").unwrap();
    assert_ne!(unsafe { SendMessageW(child, 2507, 8, at as isize) }, 0); // SCI_INDICATORVALUEAT
    assert_eq!(unsafe { SendMessageW(child, 2046, 1, 0) }, 2, "Fixable errors show an action bulb"); // SCI_MARKERGET
    assert_eq!(unsafe { SendMessageW(child, 2046, 2, 0) }, 2);
}

#[test]
fn native_errors_without_fixes_use_an_error_marker_instead_of_a_bulb() {
    let parent = Parent::new();
    let ctx = egui::Context::default();
    let mut sql = "SELECT * FROM".to_owned();
    let backend = ScintillaBackend::new(parent.0 as usize, &ctx, SQL_SERVER).unwrap();
    let mut state = State { backend_choice: BackendChoice::Scintilla, backend: Some(Box::new(backend)), ..Default::default() };
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut time = 0.0;
    loop {
        frame(&ctx, &mut sql, &mut state, None, time);
        assert!(state.error.is_none(), "{:?}", state.error);
        if state.analysis_worker.is_none() { break; }
        assert!(Instant::now() < deadline);
        time += 0.02;
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!state.syntax.is_empty());
    assert!(state.action_cache.as_ref().unwrap().actions.is_empty());
    assert_eq!(unsafe { SendMessageW(parent.child(), 2046, 0, 0) }, 1,
        "An error without a fix must not advertise a lightbulb action");
}

#[test]
fn background_completion_retains_schema_names_quoting_and_unicode_boundaries() {
    let schema = schema();
    let sql = "-- \u{1f642}\r\nSELECT customeri FROM dbo.customer";
    let at = sql.find("customeri").unwrap() + "customeri".len();
    let query = query_at(sql, at).unwrap();
    assert_eq!(query.word, "customeri");
    assert_eq!(query.word_range.start.0, sql[..sql.find("customeri").unwrap()].chars().count());
    assert!(query_at(sql, 4).is_err());
    let worker = CompletionWorker::start_in(&egui::Context::default(), std::sync::Arc::new(er_diagrams::test_support::dbms::sql_server::SqlServer), sql, &schema, "db", true, 7, at).unwrap();
    let (prefix, items) = worker.receiver.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    assert_eq!(prefix, "customeri".len());
    assert!(items.contains(&"[CustomerID]".to_owned()), "{items:?}");
    assert_eq!(worker.revision, 7);
    assert!(worker.key.matches(sql, &[("db", "db", &schema)], "db"));
    assert!(!worker.key.matches("SELECT other", &[("db", "db", &schema)], "db"));
}

#[test]
fn native_completion_reaches_the_control_and_escape_cancels_pending_results() {
    let parent = Parent::new();
    let ctx = egui::Context::default();
    let schema = schema();
    let mut sql = "SELECT customer FROM dbo.customer".to_owned();
    let backend = ScintillaBackend::new(parent.0 as usize, &ctx, SQL_SERVER).unwrap();
    let mut state = State { backend_choice: BackendChoice::Scintilla, backend: Some(Box::new(backend)), ..Default::default() };
    frame(&ctx, &mut sql, &mut state, Some(&schema), 0.0);
    let child = parent.child();
    unsafe {
        SendMessageW(child, 2025, "SELECT customer".len(), 0); // SCI_GOTOPOS
        SendMessageW(child, WM_CHAR, b'i' as usize, 0);
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut time = 0.01;
    while unsafe { SendMessageW(child, 2102, 0, 0) } == 0 { // SCI_AUTOCACTIVE
        frame(&ctx, &mut sql, &mut state, Some(&schema), time);
        assert!(state.error.is_none(), "{:?}", state.error);
        assert!(Instant::now() < deadline, "Native completion did not appear");
        time += 0.01;
        std::thread::sleep(Duration::from_millis(1));
    }
    unsafe { SendMessageW(child, 2104, 0, 0); } // SCI_AUTOCCOMPLETE
    frame(&ctx, &mut sql, &mut state, Some(&schema), time);
    assert_eq!(sql, "SELECT CustomerID FROM dbo.customer");

    sql = "SELECT customer FROM dbo.customer".into();
    frame(&ctx, &mut sql, &mut state, Some(&schema), time + 0.01);
    unsafe {
        SendMessageW(child, 2025, "SELECT customer".len(), 0);
        SendMessageW(child, WM_CHAR, b'i' as usize, 0);
    }
    frame(&ctx, &mut sql, &mut state, Some(&schema), time + 0.02);
    unsafe { SendMessageW(child, WM_KEYDOWN, 0x1b, 0); } // VK_ESCAPE
    for step in 0..50 {
        frame(&ctx, &mut sql, &mut state, Some(&schema), time + 0.03 + step as f64 * 0.01);
        assert!(state.error.is_none(), "{:?}", state.error);
        assert_eq!(unsafe { SendMessageW(child, 2102, 0, 0) }, 0, "Escape cannot reopen a pending completion");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn switching_to_egui_flushes_native_edits_and_destroys_the_child() {
    let parent = Parent::new();
    let ctx = egui::Context::default();
    let mut sql = "SELECT '\u{1f642}';\r\n".to_owned();
    let backend = ScintillaBackend::new(parent.0 as usize, &ctx, SQL_SERVER).unwrap();
    let mut state = State { backend_choice: BackendChoice::Scintilla, backend: Some(Box::new(backend)), ..Default::default() };
    frame(&ctx, &mut sql, &mut state, None, 0.0);
    let child = parent.child();
    let suffix = "-- native edit\r\n";
    unsafe { SendMessageW(child, 2282, suffix.len(), suffix.as_ptr() as isize); } // SCI_APPENDTEXT
    er_diagrams::test_support::editor::query_editor_backend::switch(BackendChoice::Egui, &mut sql, &mut state).unwrap();
    assert_eq!(sql, format!("SELECT '\u{1f642}';\r\n{suffix}"));
    assert_eq!(unsafe { IsWindow(child) }, 0);
    frame(&ctx, &mut sql, &mut state, None, 0.1);
    assert!(state.job.is_some(), "The original egui editor must remain usable");
}

#[test]
fn workspace_save_flushes_native_edits_without_an_intervening_ui_frame() {
    use er_diagrams::test_support::{editor::Editor, diagram::models::Dbms, storage};
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let mut app = Editor::new(Ok(settings.clone()));
    app.save_diagram(&dir.path().join("diagram.json")).unwrap();
    storage::set_restore_connections(&settings, true).unwrap();
    app.restore_connections = true;
    app.queries.open_creation_text(0, "Native script".into(), "SELECT 1;".into(), Dbms::SqlServer, None, schema());
    let parent = Parent::new();
    let ctx = egui::Context::default();
    let tab = &mut app.queries.tabs[0];
    tab.editor.backend_choice = BackendChoice::Scintilla;
    tab.editor.backend = Some(Box::new(ScintillaBackend::new(parent.0 as usize, &ctx, SQL_SERVER).unwrap()));
    frame(&ctx, &mut tab.sql, &mut tab.editor, None, 0.0);
    let suffix = "\r\nSELECT '\u{1f642}';";
    unsafe { SendMessageW(parent.child(), 2282, suffix.len(), suffix.as_ptr() as isize); }
    app.save_workspace().unwrap();
    let restored = Editor::new(Ok(settings));
    assert_eq!(restored.queries.tabs[0].sql, format!("SELECT 1;{suffix}"));

    unsafe { SendMessageW(parent.child(), 2282, 1, b"x".as_ptr() as isize); }
    app.queries.tabs[0].sql = "external edit".into();
    assert!(app.save_workspace().unwrap_err().contains("both"));
}

#[test]
fn closing_a_floating_window_restores_the_native_surface() {
    use er_diagrams::test_support::editor::query_editor_backend;
    let parent = Parent::new();
    let ctx = egui::Context::default();
    let mut sql = "SELECT 1;".to_owned();
    let backend = ScintillaBackend::new(parent.0 as usize, &ctx, SQL_SERVER).unwrap();
    let mut state = State { backend_choice: BackendChoice::Scintilla, backend: Some(Box::new(backend)), ..Default::default() };
    for step in 0..8 {
        let mut output = ctx.run_ui(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(700.0, 500.0))),
            time: Some(step as f64), ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| {
                show(ui, 1, &mut sql, &mut state, 350.0, None, "", &[], false, 100);
            });
            if step == 1 { egui::Window::new("Floating test").show(root.ctx(), |ui| { ui.label("Test"); }); }
            if query_editor_backend::obscured(root.ctx()) { query_editor_backend::hide(&state); }
        });
        output.textures_delta.clear();
        let host = unsafe { GetParent(parent.child()) };
        let visible = unsafe { GetWindowLongW(host, GWL_STYLE) } as u32 & WS_VISIBLE != 0;
        if step == 1 { assert!(!visible, "Floating windows must not be covered"); }
        if step == 7 { assert!(visible, "A remembered but closed window must not hide the editor"); }
    }
}
