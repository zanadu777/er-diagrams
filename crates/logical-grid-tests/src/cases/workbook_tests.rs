use super::*;

#[test]
fn building_and_exporting_do_not_require_a_grid_ui() {
    let rows = [Row {
        id: 1,
        name: "Customers".into(),
        foreign_keys_out: 2,
        foreign_keys_in: 3,
        columns: 4,
        tables_in_key: 5,
        articulation_level: 6,
    }];
    let excluded = Default::default();
    let mut layout = Default::default();
    let session = build(&rows, &excluded, None, &[0, 1, 2, 3, 4, 5], &mut layout).unwrap();
    let bytes = export(&session).unwrap();
    let (book, warnings) = gridcraft_engine::io::open_bytes("export.xlsx", &bytes).unwrap();
    assert!(warnings.is_empty());
    let sheet = book.sheet(0).unwrap();
    assert_eq!(sheet.name, "Logical grid");
    assert_eq!(sheet.value(CellRef::new(1, 0)).display(), "Customers");
    assert_eq!(sheet.value(CellRef::new(1, 5)), Value::Number(6.0));
    assert!(sheet.tables[0].filter_button);
    assert!(!sheet.is_protected());
}
