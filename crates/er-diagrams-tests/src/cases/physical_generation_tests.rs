use super::*;
use crate::diagram::{Column, Relationship, Table};

fn sample_schema() -> Schema {
    Schema {
        tables: vec![
            Table {
                native: None,
                id: 11,
                name: "orders".into(),
                schema_name: None,
                x: 12.0,
                y: 34.0,
                header_color: [1, 2, 3],
                columns: vec![
                    Column {
                        id: 12,
                        name: "description".into(),
                        data_type: "TEXT".into(),
                        length: Some(80),
                        primary_key: false,
                        nullable: true,
                    },
                    Column {
                        id: 13,
                        name: "amount".into(),
                        data_type: "DECIMAL(18, 4)".into(),
                        length: None,
                        primary_key: false,
                        nullable: false,
                    },
                    Column {
                        id: 14,
                        name: "payload".into(),
                        data_type: "BINARY".into(),
                        length: None,
                        primary_key: false,
                        nullable: true,
                    },
                    Column {
                        id: 15,
                        name: "active".into(),
                        data_type: "BOOLEAN".into(),
                        length: None,
                        primary_key: false,
                        nullable: false,
                    },
                    Column {
                        id: 16,
                        name: "created".into(),
                        data_type: "DATETIME".into(),
                        length: None,
                        primary_key: false,
                        nullable: false,
                    },
                    Column {
                        id: 17,
                        name: "id".into(),
                        data_type: "UUID".into(),
                        length: None,
                        primary_key: true,
                        nullable: false,
                    },
                    Column {
                        id: 18,
                        name: "created_date".into(),
                        data_type: "DATE".into(),
                        length: None,
                        primary_key: false,
                        nullable: false,
                    },
                    Column {
                        id: 19,
                        name: "created_time".into(),
                        data_type: "TIME".into(),
                        length: None,
                        primary_key: false,
                        nullable: false,
                    },
                    Column {
                        id: 20,
                        name: "ratio".into(),
                        data_type: "REAL".into(),
                        length: None,
                        primary_key: false,
                        nullable: true,
                    },
                    Column {
                        id: 23,
                        name: "signature".into(),
                        data_type: "BINARY".into(),
                        length: Some(64),
                        primary_key: false,
                        nullable: true,
                    },
                ],
            },
            Table {
                native: None,
                id: 21,
                name: "items".into(),
                schema_name: None,
                x: 56.0,
                y: 78.0,
                header_color: [4, 5, 6],
                columns: vec![Column {
                    id: 22,
                    name: "order_id".into(),
                    data_type: "INTEGER".into(),
                    length: None,
                    primary_key: false,
                    nullable: false,
                }],
            },
        ],
        relationships: vec![Relationship {
            id: 31,
            from_table: 21,
            from_column: 22,
            to_table: 11,
            to_column: 17,
            foreign_key: None,
        }],
        procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    }
}

#[test]
fn maps_logical_types_to_sqlite_declarations() {
    let physical = generate(&sample_schema(), crate::system(Dbms::Sqlite)).unwrap();
    let columns = &physical.tables[0].columns;
    assert_eq!(columns[0].data_type, "VARCHAR(80)");
    assert_eq!(columns[1].data_type, "DECIMAL(18,4)");
    assert_eq!(columns[2].data_type, "BLOB");
    assert_eq!(columns[3].data_type, "INTEGER");
    assert_eq!(columns[4].data_type, "TEXT");
    assert_eq!(columns[5].data_type, "TEXT");
    assert_eq!(columns[6].data_type, "TEXT");
    assert_eq!(columns[7].data_type, "TEXT");
    assert_eq!(columns[8].data_type, "REAL");
    assert_eq!(columns[9].data_type, "BLOB(64)");
    assert_eq!(physical.tables[1].columns[0].data_type, "INTEGER");
}

#[test]
fn maps_logical_types_to_sql_server_declarations_and_uses_defaults() {
    let physical = generate(&sample_schema(), crate::system(Dbms::SqlServer)).unwrap();
    let columns = &physical.tables[0].columns;
    assert_eq!(columns[0].data_type, "nvarchar(80)");
    assert_eq!(columns[1].data_type, "decimal(18,4)");
    assert_eq!(columns[2].data_type, "varbinary(max)");
    assert_eq!(columns[3].data_type, "bit");
    assert_eq!(columns[4].data_type, "datetime2");
    assert_eq!(columns[5].data_type, "uniqueidentifier");
    assert_eq!(columns[6].data_type, "date");
    assert_eq!(columns[7].data_type, "time");
    assert_eq!(columns[8].data_type, "float");
    assert_eq!(columns[9].data_type, "varbinary(64)");
    assert_eq!(physical.tables[1].columns[0].data_type, "int");

    let mut defaults = sample_schema();
    defaults.tables[0].columns[0].length = None;
    defaults.tables[0].columns[1].data_type = "DECIMAL".into();
    let physical = generate(&defaults, crate::system(Dbms::SqlServer)).unwrap();
    assert_eq!(physical.tables[0].columns[0].data_type, "nvarchar(max)");
    assert_eq!(physical.tables[0].columns[1].data_type, "decimal");
}

#[test]
fn preserves_schema_metadata_ids_and_relationships() {
    let logical = sample_schema();
    let physical = generate(&logical, crate::system(Dbms::SqlServer)).unwrap();
    assert_eq!(physical.tables[0].id, logical.tables[0].id);
    assert_eq!(
        physical.tables[0].columns[0].id,
        logical.tables[0].columns[0].id
    );
    assert_eq!(physical.tables[0].columns[0].length, None);
    assert_eq!(
        physical.tables[0].columns[0].nullable,
        logical.tables[0].columns[0].nullable
    );
    assert_eq!(physical.tables[0].x, logical.tables[0].x);
    assert!(physical.relationships == logical.relationships);
    assert_eq!(logical.tables[0].columns[0].data_type, "TEXT");
}

#[test]
fn rejects_invalid_decimal_precision_and_reports_custom_type_location() {
    let mut schema = sample_schema();
    schema.tables[0].columns[1].data_type = "DECIMAL(39,2)".into();
    let error = generate(&schema, crate::system(Dbms::SqlServer)).err().unwrap();
    assert!(error.contains("table 'orders' column 'amount'"), "{error}");

    schema.tables[0].columns[1].data_type = "GEOGRAPHY".into();
    let error = generate(&schema, crate::system(Dbms::Sqlite)).err().unwrap();
    assert!(error.contains("GEOGRAPHY"), "{error}");
    assert!(error.contains("table 'orders' column 'amount'"), "{error}");
}

#[test]
fn decimal_precision_without_scale_uses_default_scale() {
    let mut schema = sample_schema();
    schema.tables[0].columns[1].data_type = "DECIMAL(12)".into();
    let physical = generate(&schema, crate::system(Dbms::SqlServer)).unwrap();
    assert_eq!(physical.tables[0].columns[1].data_type, "decimal(12,0)");
}

#[test]
fn maps_logical_types_to_postgres_declarations() {
    let physical = generate(&sample_schema(), crate::system(Dbms::PostgreSql)).unwrap();
    let types = physical.tables[0].columns.iter().map(|column| column.data_type.as_str()).collect::<Vec<_>>();
    assert_eq!(types, ["varchar(80)", "numeric(18,4)", "bytea", "boolean", "timestamp", "uuid", "date", "time", "double precision", "bytea"]);
    assert_eq!(physical.tables[1].columns[0].data_type, "integer");
}
