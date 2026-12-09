use super::*;

fn infer(contents: &str) -> InferredTable {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("input.csv");
    std::fs::write(&path, contents).unwrap();
    infer_file(&path).unwrap()
}

#[test]
fn text_lengths_count_characters_across_all_rows_and_keep_whitespace() {
    let table = infer("text,mixed,empty,number\né,123,,1\n  界界界  ,word,,2\n");
    assert_eq!(table.columns[0].length, Some(7));
    assert_eq!(table.columns[1].length, Some(4));
    assert_eq!(table.columns[2].length, None);
    assert_eq!(table.columns[3].length, None);
}

#[test]
fn infers_types_nullable_id_and_embedded_json_without_splitting() {
    let table = infer(
        "\u{feff}id,title,json,release_date,amount,flag,code\n\
            1,\"Film, One\",\"[{\"\"name\"\": \"\"A\"\"}]\",12/10/2009,3.5,true,001\n\
            2,\"Two\nLines\",\"[]\",2007-05-19,,false,002\n",
    );
    assert_eq!(table.rows, 2);
    assert_eq!(table.name, "input");
    assert_eq!(
        table
            .columns
            .iter()
            .map(|c| c.data_type.as_str())
            .collect::<Vec<_>>(),
        vec![
            "INTEGER", "TEXT", "TEXT", "DATE", "DECIMAL", "BOOLEAN", "TEXT"
        ]
    );
    assert!(table.columns[0].primary_key);
    assert!(!table.columns[0].nullable);
    assert!(table.columns[4].nullable);
    assert_eq!(table.columns.len(), 7);
    assert!(table.validate().is_ok());
}

#[test]
fn conflicting_types_and_invalid_dates_are_text() {
    let table = infer("mixed,date,empty,id\n1,02/30/2020,,1\nword,2020-01-01,,1\n");
    assert_eq!(table.columns[0].data_type, "TEXT");
    assert_eq!(table.columns[1].data_type, "TEXT");
    assert_eq!(table.columns[2].data_type, "TEXT");
    assert!(table.columns[2].nullable);
    assert!(!table.columns[3].primary_key);
}

#[test]
fn no_rows_has_no_inferred_key_or_required_columns() {
    let table = infer("id,name\n");
    assert_eq!(table.rows, 0);
    assert!(!table.columns[0].primary_key);
    assert!(
        table
            .columns
            .iter()
            .all(|c| c.nullable && c.data_type == "TEXT")
    );
}

#[test]
fn malformed_records_fail_and_invalid_schema_can_be_corrected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.csv");
    std::fs::write(&path, "a,b\n1,2,3\n").unwrap();
    assert!(infer_file(&path).is_err());
    std::fs::write(&path, "a,A,\n1,2,3\n").unwrap();
    let mut table = infer_file(&path).unwrap();
    assert!(table.validate().is_err());
    table.columns[1].name = "b".into();
    table.columns[2].name = "c".into();
    assert!(table.validate().is_ok());
}

#[test]
#[ignore = "set ER_IMPORT_SAMPLE to the supplied movie CSV to run"]
fn infer_real_movie_sample() {
    let path = std::env::var_os("ER_IMPORT_SAMPLE").expect("ER_IMPORT_SAMPLE is required");
    let table = infer_file(Path::new(&path)).unwrap();
    assert_eq!(table.columns.len(), 20);
    assert_eq!(table.rows, 4803);
    let get = |name| table.columns.iter().find(|c| c.name == name).unwrap();
    assert!(get("id").primary_key);
    assert_eq!(get("id").data_type, "INTEGER");
    assert_eq!(get("genres").data_type, "TEXT");
    assert_eq!(get("production_companies").data_type, "TEXT");
    assert_eq!(get("release_date").data_type, "DATE");
    assert_eq!(get("popularity").data_type, "DECIMAL");
    assert!(table.validate().is_ok());
}
