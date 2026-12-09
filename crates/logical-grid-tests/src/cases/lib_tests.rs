use super::*;
use gridcraft_engine::core::{CellRef, Value};
use serde_json::json;
use std::sync::Arc;

fn row(name: &str) -> Row {
    Row {
        id: 1,
        name: name.into(),
        foreign_keys_out: 2,
        foreign_keys_in: 3,
        columns: 4,
        tables_in_key: 0,
        articulation_level: 0,
    }
}

#[test]
fn workbook_can_be_built_without_replacing_the_grid_ui() {
    let mut grid = LogicalGrid::default();
    grid.replace_rows(&[row("Original")]).unwrap();
    let session = grid.build_session(&[row("New")]).unwrap();
    assert_eq!(
        session
            .active()
            .unwrap()
            .wb
            .sheet(0)
            .unwrap()
            .value(CellRef::new(1, 0))
            .display(),
        "New"
    );
    assert_eq!(
        grid.session
            .active()
            .unwrap()
            .wb
            .sheet(0)
            .unwrap()
            .value(CellRef::new(1, 0))
            .display(),
        "Original"
    );
}

#[test]
fn sheet_has_literal_values_and_rejects_edits() {
    let mut grid = LogicalGrid::default();
    grid.replace_rows(&[row("=not a formula")]).unwrap();
    let sheet = grid.session.active().unwrap().wb.sheet(0).unwrap();
    assert_eq!(sheet.value(CellRef::new(1, 0)).display(), "=not a formula");
    assert_eq!(sheet.value(CellRef::new(1, 1)), Value::Number(2.0));
    assert_eq!(sheet.value(CellRef::new(1, 4)), Value::Number(0.0));
    assert!(sheet.is_protected());
    assert!(!sheet.tables[0].filter_button);
    assert!(
        grid.session
            .run("cell.set", json!({"cell": "A2", "input": "changed"}))
            .is_err()
    );
    grid.replace_rows(&[row("updated")]).unwrap();
    let sheet = grid.session.active().unwrap().wb.sheet(0).unwrap();
    assert_eq!(sheet.value(CellRef::new(1, 0)).display(), "updated");
    grid.replace_rows(&[]).unwrap();
}

#[test]
fn grid_uses_banded_table_style() {
    let mut grid = LogicalGrid::default();
    grid.replace_rows(&[row("First"), row("Second")]).unwrap();
    let workbook = &grid.session.active().unwrap().wb;
    let sheet = workbook.sheet(0).unwrap();
    let table = &sheet.tables[0];
    assert_eq!(table.style, "TableStyleMedium2");
    assert!(table.header_row && table.banded_rows);
    let style =
        |row| gridcraft_engine::tables::table_cell_style(workbook, 0, table, CellRef::new(row, 0));
    assert_eq!(
        style(0).fill.fg.resolve(&workbook.theme),
        Some([0x15, 0x60, 0x82])
    );
    assert!(style(0).font.bold);
    assert_ne!(style(1).fill, style(2).fill);
}

#[test]
fn embedded_grid_renders_after_font_setup() {
    let mut grid = LogicalGrid::default();
    let ctx = egui::Context::default();
    let mut displayed = false;
    for _ in 0..3 {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 600.0),
                )),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default()
                    .show(ui, |ui| grid.show(ui, &[row("Customers")]).unwrap());
            },
        );
        assert!(!output.shapes.is_empty());
        fn contains(shape: &egui::Shape, text: &str) -> bool {
            match shape {
                egui::Shape::Text(value) => value.galley.text() == text,
                egui::Shape::Vec(shapes) => shapes.iter().any(|shape| contains(shape, text)),
                _ => false,
            }
        }
        displayed |= output
            .shapes
            .iter()
            .any(|shape| contains(&shape.shape, "Customers"));
        output.textures_delta.clear();
    }
    assert!(
        displayed,
        "the table name must be painted by the embedded grid"
    );
}

#[test]
fn grid_renders_filters_and_exports() {
    let mut grid = LogicalGrid::default();
    let ctx = egui::Context::default();
    let rows = [row("Customers"), row("Orders")];
    let frame = |grid: &mut LogicalGrid, events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 600.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        grid.column_controls(ui);
                    });
                    grid.show(ui, &rows).unwrap();
                });
            },
        );
        output.textures_delta.clear();
        output
    };
    fn text(shape: &egui::Shape, label: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == label => Some(t.pos + egui::vec2(2.0, 2.0)),
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| text(s, label)),
            _ => None,
        }
    }
    let click = |grid: &mut LogicalGrid, pos| {
        let event = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(grid, vec![egui::Event::PointerMoved(pos), event(true)]);
        frame(grid, vec![event(false)])
    };
    frame(&mut grid, vec![]);
    frame(&mut grid, vec![]);
    let output = frame(&mut grid, vec![]);
    assert!(
        output
            .shapes
            .iter()
            .any(|s| text(&s.shape, "Customers").is_some())
    );
    assert!(
        output
            .shapes
            .iter()
            .any(|s| text(&s.shape, "Orders").is_some())
    );
    let selected = grid.session.active().unwrap().selection.clone();
    let filter =
        egui::containers::AreaState::load(&ctx, egui::Id::unique(("logical_grid_filter", 0_usize)))
            .unwrap()
            .rect()
            .center();
    click(&mut grid, filter);
    assert_eq!(
        grid.session.active().unwrap().selection.current(),
        selected.current()
    );
    let menu = frame(&mut grid, vec![]);
    let orders = menu
        .shapes
        .iter()
        .rev()
        .find_map(|s| text(&s.shape, "Orders"))
        .unwrap();
    click(&mut grid, orders);
    let menu = frame(&mut grid, vec![]);
    let ok = menu
        .shapes
        .iter()
        .rev()
        .find_map(|s| text(&s.shape, "OK"))
        .unwrap();
    click(&mut grid, ok);
    let filtered = frame(&mut grid, vec![]);
    assert!(grid.excluded[0].contains("Orders"));
    assert!(
        filtered
            .shapes
            .iter()
            .any(|s| text(&s.shape, "Customers").is_some())
    );
    assert!(
        !filtered
            .shapes
            .iter()
            .any(|s| text(&s.shape, "Orders").is_some())
    );
    let bytes = grid.export_xlsx(&rows).unwrap();
    let (book, _) = gridcraft_engine::io::open_bytes("export.xlsx", &bytes).unwrap();
    assert_eq!(
        book.sheet(0).unwrap().value(CellRef::new(1, 0)).display(),
        "Customers"
    );
    assert_eq!(
        book.sheet(0).unwrap().value(CellRef::new(2, 0)),
        Value::Empty
    );
}

#[test]
fn grid_wheel_scrolls_with_frozen_header() {
    let rows: Vec<_> = (0..100).map(|i| row(&format!("Table {i}"))).collect();
    let mut grid = LogicalGrid::default();
    let ctx = egui::Context::default();
    let frame = |grid: &mut LogicalGrid, events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 600.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| grid.show(ui, &rows).unwrap());
            },
        );
        output.textures_delta.clear();
        output
    };
    frame(&mut grid, vec![]);
    frame(&mut grid, vec![]);
    frame(
        &mut grid,
        vec![egui::Event::PointerMoved(egui::pos2(300.0, 250.0))],
    );
    let output = frame(
        &mut grid,
        vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -160.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(grid.scroll.y > 0.0);
    assert!(
        output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Table Name"))
    );
}

#[test]
fn grid_selects_cells_and_ranges_without_editing() {
    let rows = [row("Customers"), row("Orders"), row("Products")];
    let mut grid = LogicalGrid::default();
    let ctx = egui::Context::default();
    let frame = |grid: &mut LogicalGrid, events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 600.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| grid.show(ui, &rows).unwrap());
            },
        );
        output.textures_delta.clear();
        output
    };
    frame(&mut grid, vec![]);
    let first = frame(&mut grid, vec![]);
    let position = |label: &str| {
        first
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.pos + egui::vec2(4.0, 4.0))
                }
                _ => None,
            })
            .unwrap()
    };
    let customers = position("Customers");
    let products = position("Products");
    let button = |pos, pressed, modifiers| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    };
    frame(
        &mut grid,
        vec![
            egui::Event::PointerMoved(customers),
            button(customers, true, egui::Modifiers::NONE),
        ],
    );
    frame(
        &mut grid,
        vec![button(customers, false, egui::Modifiers::NONE)],
    );
    assert_eq!(
        grid.session.active().unwrap().selection.active,
        CellRef::new(1, 0)
    );
    frame(
        &mut grid,
        vec![
            egui::Event::PointerMoved(customers),
            button(customers, true, egui::Modifiers::NONE),
        ],
    );
    frame(&mut grid, vec![egui::Event::PointerMoved(products)]);
    let output = frame(
        &mut grid,
        vec![button(products, false, egui::Modifiers::NONE)],
    );
    let selection = &grid.session.active().unwrap().selection;
    assert_eq!(
        selection.current(),
        gridcraft_engine::core::RangeRef::new(CellRef::new(1, 0), CellRef::new(3, 0))
    );
    assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == egui::Color32::from_rgba_unmultiplied(16, 124, 65, 28))));
    frame(
        &mut grid,
        vec![egui::Event::Key {
            key: egui::Key::ArrowRight,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(
        grid.session.active().unwrap().selection.active,
        CellRef::new(1, 1)
    );
    frame(
        &mut grid,
        vec![egui::Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::SHIFT,
        }],
    );
    assert_eq!(
        grid.session.active().unwrap().selection.current(),
        gridcraft_engine::core::RangeRef::new(CellRef::new(1, 1), CellRef::new(2, 1))
    );
    frame(&mut grid, vec![egui::Event::Text("Changed".into())]);
    assert_eq!(
        grid.session
            .active()
            .unwrap()
            .wb
            .sheet(0)
            .unwrap()
            .value(CellRef::new(1, 0))
            .display(),
        "Customers"
    );
}

#[test]
fn adapted_text_clips_scrolled_cells_and_formats_narrow_numbers() {
    let mut grid = LogicalGrid::default();
    let mut first = row("München 東京");
    first.foreign_keys_out = 123456789;
    grid.replace_rows(&[first, row("Second")]).unwrap();
    let doc = grid.session.active_mut().unwrap();
    let sheet = Arc::make_mut(&mut doc.wb).sheet_mut(0).unwrap();
    sheet.cols.get_mut(&1).unwrap().size = Some(20.0);
    let workbook = &grid.session.active().unwrap().wb;
    let sheet = workbook.sheet(0).unwrap();
    let cells = egui::Rect::from_min_size(egui::pos2(36.0, 75.0), egui::vec2(350.0, 80.0));
    let view = viewport::Viewport::new(sheet, cells, 0.8, egui::vec2(0.0, 10.0));
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900.0, 600.0),
            )),
            ..Default::default()
        },
        |ui| {
            cell_paint::paint_table_text(ui.painter(), &view, workbook, sheet, 0, |_, _, _| {
                egui::FontFamily::Proportional
            });
        },
    );
    output.textures_delta.clear();
    let cell = CellRef::new(1, 0);
    let clip = view.cell_rect(sheet, cell).intersect(view.pane_clip(cell));
    assert_eq!(clip.top(), cells.top() + 16.0);
    assert!(output.shapes.iter().any(|shape| matches!(
        &shape.shape,
        egui::Shape::Text(text)
            if text.galley.text() == "München 東京" && shape.clip_rect == clip
    )));
    let numeric_clip = view
        .cell_rect(sheet, CellRef::new(1, 1))
        .intersect(view.pane_clip(CellRef::new(1, 1)));
    assert!(output.shapes.iter().any(|shape| matches!(
        &shape.shape,
        egui::Shape::Text(text)
            if !text.galley.text().is_empty()
                && text.galley.text().chars().all(|ch| ch == '#')
                && shape.clip_rect == numeric_clip
    )));
}

#[test]
fn viewport_handles_hidden_columns_frozen_panes_and_scroll() {
    let mut grid = LogicalGrid::default();
    grid.replace_rows(&[row("First"), row("Second")]).unwrap();
    let sheet = Arc::make_mut(&mut grid.session.active_mut().unwrap().wb)
        .sheet_mut(0)
        .unwrap();
    sheet.cols.get_mut(&1).unwrap().hidden = true;
    sheet.freeze = Some((1, 1));
    let cells = egui::Rect::from_min_size(egui::pos2(36.0, 75.0), egui::vec2(500.0, 200.0));
    let view = viewport::Viewport::new(sheet, cells, 0.8, egui::vec2(20.0, 10.0));
    let frozen = view.cell_rect(sheet, CellRef::new(0, 0));
    let scrolled = view.cell_rect(sheet, CellRef::new(1, 2));
    assert_eq!(frozen.min, egui::pos2(36.0, 75.0));
    assert_eq!(frozen.max, egui::pos2(220.0, 91.0));
    assert_eq!(scrolled.min, egui::pos2(204.0, 83.0));
    assert_eq!(view.pane_clip(CellRef::new(1, 2)).min, frozen.max);
    assert_eq!(
        view.cell_at(egui::pos2(225.0, 95.0)),
        Some(CellRef::new(1, 2))
    );
    assert!(!view.visible_columns().any(|column| column == 1));
}

#[test]
fn refresh_retains_scroll_and_clears_obsolete_rows() {
    let mut grid = LogicalGrid::default();
    grid.replace_rows(&[row("First"), row("Second")]).unwrap();
    grid.scroll = egui::vec2(12.0, 30.0);
    grid.replace_rows(&[row("Renamed")]).unwrap();
    assert_eq!(grid.scroll, egui::vec2(12.0, 30.0));
    let sheet = grid.session.active().unwrap().wb.sheet(0).unwrap();
    assert_eq!(sheet.value(CellRef::new(1, 0)).display(), "Renamed");
    assert_eq!(sheet.value(CellRef::new(2, 0)), Value::Empty);
}

#[test]
fn editing_through_grid_is_refused() {
    let mut grid = LogicalGrid::default();
    let ctx = egui::Context::default();
    let frame = |grid: &mut LogicalGrid, events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 600.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default()
                    .show(ui, |ui| grid.show(ui, &[row("Customers")]).unwrap());
            },
        );
        output.textures_delta.clear();
        output
    };
    let _ = frame(&mut grid, vec![]);
    let output = frame(&mut grid, vec![]);
    fn position(shape: &egui::Shape) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(text) if text.galley.text() == "Customers" => {
                Some(text.pos + egui::vec2(2.0, 2.0))
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(position),
            _ => None,
        }
    }
    let pos = output
        .shapes
        .iter()
        .find_map(|shape| position(&shape.shape))
        .unwrap();
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = frame(
        &mut grid,
        vec![egui::Event::PointerMoved(pos), button(true)],
    );
    let _ = frame(&mut grid, vec![button(false)]);
    assert_eq!(
        grid.session.active().unwrap().selection.active,
        CellRef::new(1, 0)
    );
    let _ = frame(
        &mut grid,
        vec![egui::Event::Key {
            key: egui::Key::F2,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    let _ = frame(&mut grid, vec![egui::Event::Text("Changed".into())]);
    let _ = frame(
        &mut grid,
        vec![egui::Event::Key {
            key: egui::Key::Delete,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(
        grid.session
            .active()
            .unwrap()
            .wb
            .sheet(0)
            .unwrap()
            .value(CellRef::new(1, 0))
            .display(),
        "Customers"
    );
}

#[test]
fn filtering_and_numeric_sort_survive_model_refresh() {
    let mut grid = LogicalGrid::default();
    let mut first = row("First");
    first.foreign_keys_out = 10;
    let mut second = row("Second");
    second.foreign_keys_out = 2;
    second.id = 2;
    let mut third = row("Third");
    third.foreign_keys_out = 1;
    third.id = 3;
    grid.excluded[0].insert("Third".into());
    grid.sort = Some((1, false));
    grid.replace_rows(&[first.clone(), second.clone(), third.clone()])
        .unwrap();
    let sheet = grid.session.active().unwrap().wb.sheet(0).unwrap();
    assert_eq!(sheet.value(CellRef::new(1, 0)).display(), "Second");
    assert_eq!(sheet.value(CellRef::new(2, 0)).display(), "First");
    assert_eq!(sheet.value(CellRef::new(3, 0)), Value::Empty);
    first.foreign_keys_out = 1;
    grid.replace_rows(&[first, second, third]).unwrap();
    let sheet = grid.session.active().unwrap().wb.sheet(0).unwrap();
    assert_eq!(sheet.value(CellRef::new(1, 0)).display(), "First");
    assert_eq!(sheet.value(CellRef::new(2, 0)).display(), "Second");
    assert_eq!(sheet.value(CellRef::new(3, 0)), Value::Empty);
    assert_eq!(sheet.freeze, Some((1, 0)));
}

#[test]
fn new_columns_sort_filter_reorder_and_export_as_numbers() {
    let mut grid = LogicalGrid::default();
    let mut first = row("First");
    first.tables_in_key = 10;
    first.articulation_level = 1;
    let mut second = row("Second");
    second.id = 2;
    second.tables_in_key = 2;
    second.articulation_level = 3;
    let rows = [first, second];
    for column in [4, 5] {
        assert!(is_numeric(column));
    }
    grid.sort = Some((4, false));
    grid.replace_rows(&rows).unwrap();
    let sheet = grid.session.active().unwrap().wb.sheet(0).unwrap();
    assert_eq!(sheet.value(CellRef::new(1, 0)).display(), "Second");
    assert_eq!(sheet.value(CellRef::new(2, 0)).display(), "First");
    grid.sort = Some((5, true));
    grid.excluded[4].insert("10".into());
    grid.column_order.swap(0, 5);
    grid.column_layout[4] = Some(gridcraft_engine::model::LineInfo {
        hidden: true,
        ..Default::default()
    });
    grid.view_changed = true;
    let bytes = grid.export_xlsx(&rows).unwrap();
    let (book, _) = gridcraft_engine::io::open_bytes("export.xlsx", &bytes).unwrap();
    let sheet = book.sheet(0).unwrap();
    assert_eq!(
        sheet.value(CellRef::new(0, 0)).display(),
        "Articulation level"
    );
    assert_eq!(sheet.value(CellRef::new(1, 0)), Value::Number(3.0));
    assert_eq!(sheet.value(CellRef::new(1, 4)), Value::Number(2.0));
    assert_eq!(sheet.value(CellRef::new(1, 5)).display(), "Second");
    assert_eq!(sheet.value(CellRef::new(2, 0)), Value::Empty);
    assert!(sheet.cols[&4].hidden);
}

#[test]
fn column_layout_survives_refresh_filter_sort_and_export() {
    let mut grid = LogicalGrid::default();
    let mut second = row("Second");
    second.id = 2;
    second.foreign_keys_out = 8;
    let rows = [row("First"), second];
    grid.replace_rows(&rows).unwrap();
    grid.column_layout[1].as_mut().unwrap().hidden = true;
    grid.column_layout[0].as_mut().unwrap().size = Some(300.0);
    grid.replace_rows(&rows).unwrap();
    assert!(grid.session.active().unwrap().wb.sheet(0).unwrap().cols[&1].hidden);
    assert!(
        grid.session
            .run("cell.set", json!({"cell": "A2", "input": "changed"}))
            .is_err()
    );
    grid.column_order.swap(0, 1);
    grid.sort = Some((1, true));
    grid.excluded[0].insert("First".into());
    grid.view_changed = true;
    let bytes = grid.export_xlsx(&rows).unwrap();
    let (export, _) = gridcraft_engine::io::open_bytes("export.xlsx", &bytes).unwrap();
    for sheet in [
        grid.session.active().unwrap().wb.sheet(0).unwrap(),
        export.sheet(0).unwrap(),
    ] {
        assert_eq!(
            sheet.value(CellRef::new(0, 0)).display(),
            "Foreign keys out"
        );
        assert_eq!(sheet.value(CellRef::new(0, 1)).display(), "Table Name");
        assert_eq!(sheet.value(CellRef::new(1, 0)), Value::Number(8.0));
        assert_eq!(sheet.value(CellRef::new(1, 1)).display(), "Second");
        assert_eq!(sheet.value(CellRef::new(2, 1)), Value::Empty);
        assert!(sheet.cols[&0].hidden);
        assert_eq!(sheet.cols[&1].size, Some(300.0));
    }
    grid.excluded[0].clear();
    grid.replace_rows(&rows).unwrap();
    let sheet = grid.session.active().unwrap().wb.sheet(0).unwrap();
    assert_eq!(sheet.value(CellRef::new(1, 1)).display(), "Second");
    assert_eq!(sheet.value(CellRef::new(2, 1)).display(), "First");
    assert!(sheet.cols[&0].hidden);
}

#[test]
fn column_controls_reorder_hide_and_restore() {
    let mut grid = LogicalGrid::default();
    let ctx = egui::Context::default();
    let frame = |grid: &mut LogicalGrid, events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 600.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    grid.column_controls(ui);
                    grid.show(ui, &[row("First")]).unwrap();
                });
            },
        );
        output.textures_delta.clear();
        output
    };
    fn text(shape: &egui::Shape, value: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == value => Some(t.pos + egui::vec2(2.0, 2.0)),
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| text(s, value)),
            _ => None,
        }
    }
    let click = |grid: &mut LogicalGrid, pos| {
        let event = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(grid, vec![egui::Event::PointerMoved(pos), event(true)]);
        frame(grid, vec![event(false)])
    };
    let _ = frame(&mut grid, vec![]);
    let output = frame(&mut grid, vec![]);
    let columns = output
        .shapes
        .iter()
        .find_map(|s| text(&s.shape, "Columns"))
        .unwrap();
    let _ = click(&mut grid, columns);
    let output = frame(&mut grid, vec![]);
    let header = output
        .shapes
        .iter()
        .rev()
        .find_map(|s| text(&s.shape, "Table Name"))
        .unwrap();
    let _ = click(&mut grid, header);
    let _ = frame(&mut grid, vec![]);
    assert!(grid.column_layout[0].unwrap().hidden);
    assert!(grid.session.active().unwrap().wb.sheet(0).unwrap().cols[&0].hidden);
    let output = frame(&mut grid, vec![]);
    let right = output
        .shapes
        .iter()
        .find_map(|s| text(&s.shape, ">"))
        .unwrap();
    let _ = click(&mut grid, right);
    let _ = frame(&mut grid, vec![]);
    assert_eq!(&grid.column_order[..2], &[1, 0]);
    let sheet = grid.session.active().unwrap().wb.sheet(0).unwrap();
    assert!(sheet.cols[&1].hidden);
    let output = frame(&mut grid, vec![]);
    let header = output
        .shapes
        .iter()
        .rev()
        .find_map(|s| text(&s.shape, "Table Name"))
        .unwrap();
    let _ = click(&mut grid, header);
    let _ = frame(&mut grid, vec![]);
    assert!(!grid.session.active().unwrap().wb.sheet(0).unwrap().cols[&1].hidden);
}

#[test]
fn excel_export_contains_current_view_and_is_editable() {
    let mut grid = LogicalGrid::default();
    let mut first = row("=literal");
    first.foreign_keys_out = 10;
    let mut second = row("Second");
    second.id = 2;
    second.foreign_keys_out = 2;
    let mut hidden = row("Hidden");
    hidden.id = 3;
    let rows = [first, second, hidden];
    grid.replace_rows(&rows).unwrap();
    grid.excluded[0].insert("Hidden".into());
    grid.sort = Some((1, false));
    grid.view_changed = true;
    let bytes = grid.export_xlsx(&rows).unwrap();
    let (workbook, warnings) = gridcraft_engine::io::open_bytes("export.xlsx", &bytes).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let sheet = workbook.sheet(0).unwrap();
    assert_eq!(sheet.name, "Logical grid");
    assert!(!sheet.is_protected());
    assert!(sheet.tables[0].filter_button);
    assert_eq!(sheet.tables[0].range.a1(), "A1:F3");
    for (column, header) in HEADERS.iter().enumerate() {
        assert_eq!(
            sheet.value(CellRef::new(0, column as u32)).display(),
            *header
        );
    }
    assert_eq!(sheet.freeze, Some((1, 0)));
    assert_eq!(sheet.value(CellRef::new(1, 0)).display(), "Second");
    assert_eq!(sheet.value(CellRef::new(2, 0)).display(), "=literal");
    assert!(sheet.cell(CellRef::new(2, 0)).unwrap().formula.is_none());
    assert_eq!(sheet.value(CellRef::new(2, 1)), Value::Number(10.0));
    assert_eq!(sheet.value(CellRef::new(2, 2)), Value::Number(3.0));
    assert_eq!(sheet.value(CellRef::new(2, 3)), Value::Number(4.0));
    assert_eq!(sheet.value(CellRef::new(1, 4)), Value::Number(0.0));
    assert_eq!(sheet.value(CellRef::new(3, 0)), Value::Empty);
    assert!(
        grid.session
            .active()
            .unwrap()
            .wb
            .sheet(0)
            .unwrap()
            .is_protected()
    );
    assert!(!grid.session.active().unwrap().wb.sheet(0).unwrap().tables[0].filter_button);
}

#[test]
fn empty_grid_exports_an_excel_workbook() {
    let mut grid = LogicalGrid::default();
    let bytes = grid.export_xlsx(&[]).unwrap();
    let (workbook, _) = gridcraft_engine::io::open_bytes("export.xlsx", &bytes).unwrap();
    let sheet = workbook.sheet(0).unwrap();
    assert_eq!(sheet.value(CellRef::new(0, 0)).display(), "Table Name");
    assert_eq!(sheet.value(CellRef::new(1, 0)), Value::Empty);
}

#[test]
fn header_dropdown_filters_from_pointer_events() {
    let mut grid = LogicalGrid::default();
    let ctx = egui::Context::default();
    let mut other = row("Orders");
    other.id = 2;
    let rows = [row("Customers"), other];
    let frame = |grid: &mut LogicalGrid, events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 600.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| grid.show(ui, &rows).unwrap());
            },
        );
        output.textures_delta.clear();
        output
    };
    let _ = frame(&mut grid, vec![]);
    let _ = frame(&mut grid, vec![]);
    let output = frame(&mut grid, vec![]);
    let rect =
        egui::containers::AreaState::load(&ctx, egui::Id::unique(("logical_grid_filter", 0_usize)))
            .unwrap()
            .rect();
    let header = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Table Name" => Some(shape.clip_rect),
            _ => None,
        })
        .unwrap();
    assert!(rect.width() <= 17.0 && rect.height() <= 17.0);
    assert!(header.contains_rect(rect));
    fn icon(shape: &egui::Shape, bounds: egui::Rect, points: usize) -> bool {
        match shape {
            egui::Shape::Path(path) => {
                path.fill != egui::Color32::TRANSPARENT
                    && path.points.len() == points
                    && path.points.iter().all(|point| bounds.contains(*point))
            }
            egui::Shape::Vec(shapes) => shapes.iter().any(|s| icon(s, bounds, points)),
            _ => false,
        }
    }
    assert!(output.shapes.iter().any(|s| icon(&s.shape, rect, 3)));
    let click = |grid: &mut LogicalGrid, pos| {
        let event = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(grid, vec![egui::Event::PointerMoved(pos), event(true)]);
        frame(grid, vec![event(false)])
    };
    let _ = click(&mut grid, rect.center());
    let output = frame(&mut grid, vec![]);
    fn text(shape: &egui::Shape, value: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == value => Some(t.pos + egui::vec2(2.0, 2.0)),
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| text(s, value)),
            _ => None,
        }
    }
    assert!(
        output
            .shapes
            .iter()
            .any(|s| text(&s.shape, "Sort A to Z").is_some())
    );
    assert!(output.shapes.iter().any(|s| text(&s.shape, "A").is_some()));
    assert!(output.shapes.iter().any(|s| text(&s.shape, "Z").is_some()));
    let target = output
        .shapes
        .iter()
        .rev()
        .find_map(|s| text(&s.shape, "Orders"))
        .expect("filter menu shows values");
    let _ = click(&mut grid, target);
    assert!(!grid.excluded[0].contains("Orders"));
    let output = frame(&mut grid, vec![]);
    let ok = output
        .shapes
        .iter()
        .rev()
        .find_map(|s| text(&s.shape, "OK"))
        .expect("filter menu has an OK button");
    let _ = click(&mut grid, ok);
    let output = frame(&mut grid, vec![]);
    assert!(grid.excluded[0].contains("Orders"));
    assert!(output.shapes.iter().any(|s| icon(&s.shape, rect, 4)));
    let sheet = grid.session.active().unwrap().wb.sheet(0).unwrap();
    assert_eq!(sheet.value(CellRef::new(1, 0)).display(), "Customers");
    assert_eq!(sheet.value(CellRef::new(2, 0)), Value::Empty);

    let _ = click(&mut grid, rect.center());
    let output = frame(&mut grid, vec![]);
    let search = output
        .shapes
        .iter()
        .rev()
        .find_map(|s| text(&s.shape, "Search"))
        .expect("filter menu has a search field");
    let _ = click(&mut grid, search);
    let output = frame(&mut grid, vec![egui::Event::Text("ord".into())]);
    assert_eq!(grid.filter_draft.as_ref().unwrap().search, "ord");
    let target = output
        .shapes
        .iter()
        .rev()
        .find_map(|s| text(&s.shape, "Orders"))
        .expect("matching value remains visible");
    let _ = click(&mut grid, target);
    let output = frame(&mut grid, vec![]);
    let cancel = output
        .shapes
        .iter()
        .rev()
        .find_map(|s| text(&s.shape, "Cancel"))
        .expect("filter menu has a Cancel button");
    let _ = click(&mut grid, cancel);
    let _ = frame(&mut grid, vec![]);
    assert!(grid.excluded[0].contains("Orders"));
    assert!(grid.filter_draft.is_none());

    let _ = click(&mut grid, rect.center());
    let output = frame(&mut grid, vec![]);
    let clear = output
        .shapes
        .iter()
        .find_map(|s| text(&s.shape, "Clear Filter From \"Table Name\""))
        .expect("clear filter action is visible");
    let _ = click(&mut grid, clear);
    let _ = frame(&mut grid, vec![]);
    assert!(grid.excluded[0].is_empty());
    let _ = click(&mut grid, rect.center());
    let output = frame(&mut grid, vec![]);
    let descending = output
        .shapes
        .iter()
        .find_map(|s| text(&s.shape, "Sort Z to A"))
        .expect("descending sort action is visible");
    let _ = click(&mut grid, descending);
    let _ = frame(&mut grid, vec![]);
    let sheet = grid.session.active().unwrap().wb.sheet(0).unwrap();
    assert_eq!(sheet.value(CellRef::new(1, 0)).display(), "Orders");

    let numeric_rect =
        egui::containers::AreaState::load(&ctx, egui::Id::unique(("logical_grid_filter", 1_usize)))
            .unwrap()
            .rect();
    let _ = click(&mut grid, numeric_rect.center());
    let output = frame(&mut grid, vec![]);
    assert!(output.shapes.iter().any(|s| text(&s.shape, "1").is_some()));
    assert!(output.shapes.iter().any(|s| text(&s.shape, "9").is_some()));
    assert!(
        output
            .shapes
            .iter()
            .any(|s| text(&s.shape, "Sort Smallest to Largest").is_some())
    );
}
