use gridcraft_engine::core::CellRef;
use logical_grid::{LogicalGrid, Row};

#[test]
fn public_grid_facade_renders_and_exports_the_supplied_rows() {
    let rows = [Row {
        id: 1,
        name: "Public API".into(),
        foreign_keys_out: 2,
        foreign_keys_in: 3,
        columns: 4,
        tables_in_key: 5,
        articulation_level: 6,
    }];
    let mut grid = LogicalGrid::default();
    let context = egui::Context::default();
    let mut displayed = false;
    for _ in 0..3 {
        let mut output = context.run_ui(egui::RawInput::default(), |root| {
            egui::CentralPanel::default().show(root, |ui| {
                grid.column_controls(ui);
                grid.show(ui, &rows).unwrap();
            });
        });
        displayed |= output.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == "Public API")
        });
        output.textures_delta.clear();
    }
    assert!(displayed);
    let bytes = grid.export_xlsx(&rows).unwrap();
    let (book, warnings) = gridcraft_engine::io::open_bytes("public.xlsx", &bytes).unwrap();
    assert!(warnings.is_empty());
    assert_eq!(
        book.sheet(0).unwrap().value(CellRef::new(1, 0)).display(),
        "Public API"
    );
}
