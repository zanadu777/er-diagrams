use super::*;

fn infer(contents: &str) -> Result<InferredTable, String> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("report.json");
    std::fs::write(&path, contents).unwrap();
    infer_file(&path)
}

#[test]
fn infers_report_and_all_nested_rows_with_length_and_nullability() {
    let preview = infer(r#"{
          "edition": "Q3 2026",
          "bulk_file_dated": "2026-08-25",
          "minimum_complaints_per_vehicle": 10,
          "rows": [
            {"rank": 1, "vehicle": "2010 Ford Fusion", "make": "Ford", "complaints": 5126},
            {"rank": 2, "vehicle": "2011 Hyundai Sonata", "make": "Hyundai", "model": "Sonata", "complaints": 3374}
          ]
        }"#).unwrap();
    assert_eq!(preview.name, "report");
    assert_eq!(preview.rows, 1);
    let get = |table: &InferredTable, name: &str| {
        table
            .columns
            .iter()
            .find(|c| c.name == name)
            .unwrap()
            .clone()
    };
    assert_eq!(get(&preview, "bulk_file_dated").data_type, "DATE");
    assert_eq!(get(&preview, "edition").length, Some(7));
    assert_eq!(
        get(&preview, "minimum_complaints_per_vehicle").data_type,
        "INTEGER"
    );
    let rows = get(&preview, "rows");
    assert!(rows.json.expand);
    let child = rows.json.table.unwrap();
    assert_eq!(child.rows, 2);
    assert_eq!(get(&child, "vehicle").length, Some(19));
    assert_eq!(get(&child, "make").length, Some(7));
    assert!(get(&child, "model").nullable);
    assert!(!get(&child, "rank").nullable);
    let plan = preview.plan().unwrap();
    assert_eq!(plan.tables.len(), 2);
    assert_eq!(plan.links.len(), 1);
    assert_eq!(plan.tables[1].name, "report_rows");
    let link = &plan.links[0];
    assert_eq!(
        plan.tables[link.parent].columns[link.primary_key].name,
        "_row_id"
    );
    assert_eq!(
        plan.tables[link.child].columns[link.foreign_key].name,
        "report__row_id"
    );
}

#[test]
fn arrays_and_objects_handle_null_empty_nested_and_scalar_values() {
    let table =
        infer(r#"[{"name":"a","items":[1,2]}, {"name":null,"items":[3,null],"extra":true}]"#)
            .unwrap();
    assert_eq!(table.rows, 2);
    assert!(
        table
            .columns
            .iter()
            .find(|c| c.name == "name")
            .unwrap()
            .nullable
    );
    assert!(
        table
            .columns
            .iter()
            .find(|c| c.name == "extra")
            .unwrap()
            .nullable
    );
    let plan = table.plan().unwrap();
    assert_eq!(plan.tables.len(), 2);
    let value = plan.tables[1]
        .columns
        .iter()
        .find(|c| c.name == "value")
        .unwrap();
    assert_eq!(value.data_type, "INTEGER");
    assert!(value.nullable);
    let empty = infer("\u{feff}[]").unwrap();
    assert_eq!(empty.rows, 0);
    assert!(empty.plan().is_ok());
    let scalars = infer(r#"["a","abcd",null]"#).unwrap();
    let value = scalars.columns.iter().find(|c| c.name == "value").unwrap();
    assert_eq!(value.length, Some(4));
    assert!(value.nullable);
    assert_eq!(scalars.rows, 3);
}

#[test]
fn invalid_or_incompatible_json_is_reported() {
    for contents in ["{broken", "42", "null", r#"[{"x":1}, 2]"#, "[[1]]"] {
        assert!(infer(contents).is_err(), "{contents}");
    }
    let error = infer(r#"{"rows":[{"details":1},{"details":{}}]}"#).unwrap_err();
    assert!(error.contains("Field 'rows': Field 'details':"), "{error}");
}
