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
                is_lookup: false,
                is_subtype: false,
                is_join: false,
                sync_key: false,
                specified_values: false,
                lookup_rows: Vec::new(),
                identity_overrides: Default::default(),
                row_version_columns: Default::default(),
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
                is_lookup: false,
                is_subtype: false,
                is_join: false,
                sync_key: false,
                specified_values: false,
                lookup_rows: Vec::new(),
                identity_overrides: Default::default(),
                row_version_columns: Default::default(),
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
fn configured_types_preserve_parameters_or_report_an_error() {
    use er_diagrams::test_support::physical_generation::{generate_with_mappings, TypeMappings};
    let logical = sample_schema();
    let mut mappings = TypeMappings::new();
    mappings.insert(Dbms::SqlServer, [
        ("TEXT".into(), "varchar(max)".into()),
        ("DECIMAL".into(), "numeric(9,2)".into()),
        ("INTEGER".into(), "bigint".into()),
    ].into_iter().collect());
    let physical = generate_with_mappings(&logical, crate::system(Dbms::SqlServer), &mappings).unwrap();
    assert_eq!(physical.tables[0].columns[0].data_type, "varchar(80)");
    assert_eq!(physical.tables[0].columns[1].data_type, "numeric(18,4)");
    assert_eq!(physical.tables[1].columns[0].data_type, "bigint");
    let unchanged = generate_with_mappings(&logical, crate::system(Dbms::PostgreSql), &mappings).unwrap();
    assert!(unchanged == generate(&logical, crate::system(Dbms::PostgreSql)).unwrap());

    mappings.get_mut(&Dbms::SqlServer).unwrap().insert("TEXT".into(), "text".into());
    assert!(generate_with_mappings(&logical, crate::system(Dbms::SqlServer), &mappings)
        .err().unwrap().contains("cannot preserve a logical length"));
    mappings.get_mut(&Dbms::SqlServer).unwrap().insert("TEXT".into(), "varchar(max)".into());
    mappings.get_mut(&Dbms::SqlServer).unwrap().insert("DECIMAL".into(), "money".into());
    assert!(generate_with_mappings(&logical, crate::system(Dbms::SqlServer), &mappings)
        .err().unwrap().contains("cannot preserve decimal precision"));
    mappings.get_mut(&Dbms::SqlServer).unwrap().insert("TEXT".into(), "varchar(bob)".into());
    assert!(generate_with_mappings(&logical, crate::system(Dbms::SqlServer), &mappings).is_err());
    mappings.insert(Dbms::PostgreSql, [("TEXT".into(), "varchar(-12)".into())].into_iter().collect());
    assert!(generate_with_mappings(&logical, crate::system(Dbms::PostgreSql), &mappings).is_err());
}

#[test]
fn mapping_defaults_are_separate_and_logical_parameters_take_precedence() {
    use er_diagrams::test_support::physical_generation::{generate_with_mapping_sizes, LogicalKind, MappingParts, TypeMappings};
    let text = MappingParts::from_declaration(LogicalKind::Text, "varchar(max)");
    assert_eq!((&*text.native, &*text.size), ("varchar", "max"));
    assert_eq!(text.declaration().unwrap(), "varchar(max)");
    let decimal = MappingParts::from_declaration(LogicalKind::Decimal, "decimal(12,3)");
    assert_eq!((&*decimal.native, &*decimal.precision, &*decimal.scale), ("decimal", "12", "3"));
    assert_eq!(decimal.declaration().unwrap(), "decimal(12,3)");
    assert_eq!(MappingParts::from_declaration(LogicalKind::Uuid, "CHAR(36)").native, "CHAR(36)");
    let mut invalid = decimal.clone();
    invalid.scale = "13".into();
    assert!(invalid.declaration().is_err());
    invalid = text.clone();
    invalid.size = "0".into();
    assert!(invalid.declaration().is_err());

    let mut logical = sample_schema();
    logical.tables[0].columns.retain(|column| ["description", "amount", "active"].contains(&column.name.as_str()));
    logical.tables.truncate(1);
    logical.relationships.clear();
    logical.tables[0].columns[0].length = None;
    logical.tables[0].columns[1].data_type = "DECIMAL".into();
    let mappings: TypeMappings = [(Dbms::SqlServer, [
        ("TEXT".into(), "varchar(120)".into()),
        ("DECIMAL".into(), "decimal(12,3)".into()),
    ].into_iter().collect())].into_iter().collect();
    let dialect = crate::system(Dbms::SqlServer);
    let physical = generate_with_mapping_sizes(&logical, dialect, &mappings, true).unwrap();
    assert_eq!(physical.tables[0].columns[0].data_type, "varchar(120)");
    assert_eq!(physical.tables[0].columns[1].data_type, "decimal(12,3)");
    let physical = generate_with_mapping_sizes(&logical, dialect, &mappings, false).unwrap();
    assert_eq!(physical.tables[0].columns[0].data_type, "varchar");
    assert!(crate::ddl::column_type_error(&physical.tables[0].columns[0], dialect).is_some());
    logical.tables[0].columns[0].length = Some(42);
    logical.tables[0].columns[1].data_type = "DECIMAL(8,2)".into();
    for use_size in [true, false] {
        let physical = generate_with_mapping_sizes(&logical, dialect, &mappings, use_size).unwrap();
        assert_eq!(physical.tables[0].columns[0].data_type, "varchar(42)");
        assert_eq!(physical.tables[0].columns[1].data_type, "decimal(8,2)");
    }
    logical.tables[0].columns[1].data_type = "DECIMAL".into();
    assert_eq!(generate_with_mapping_sizes(&logical, dialect, &mappings, false).unwrap().tables[0].columns[1].data_type, "decimal");
}

#[test]
fn sql_server_single_precision_mappings_round_trip_and_follow_use_size() {
    use er_diagrams::test_support::physical_generation::{mapped_column_type, LogicalKind, MappingParts, TypeMappings};
    let dialect = crate::system(Dbms::SqlServer);
    for (kind, native, base, precision) in [
        (LogicalKind::Time, "time(0)", "time", "0"),
        (LogicalKind::DateTime, "datetime2(7)", "datetime2", "7"),
        (LogicalKind::DateTime, "datetimeoffset(3)", "datetimeoffset", "3"),
        (LogicalKind::Real, "float(53)", "float", "53"),
    ] {
        let parts = MappingParts::from_declaration_for_dialect(kind, native, dialect);
        assert_eq!((&*parts.native, &*parts.precision), (base, precision));
        assert_eq!(parts.declaration_for_dialect(dialect).unwrap(), native);
        let mappings: TypeMappings = [(Dbms::SqlServer, [(kind.name().into(), native.into())].into_iter().collect())]
            .into_iter().collect();
        let mut column = sample_schema().tables[0].columns[0].clone();
        column.data_type = kind.name().into();
        column.length = None;
        assert_eq!(mapped_column_type(&column, dialect, &mappings, true).unwrap(), native);
        assert_eq!(mapped_column_type(&column, dialect, &mappings, false).unwrap(), base);
    }
    let invalid = MappingParts::from_declaration_for_dialect(LogicalKind::DateTime, "datetime2(8)", dialect);
    assert!(invalid.declaration_for_dialect(dialect).is_err());
    let invalid = MappingParts::from_declaration_for_dialect(LogicalKind::Real, "float(0)", dialect);
    assert!(invalid.declaration_for_dialect(dialect).is_err());
    let clickhouse = MappingParts::from_declaration_for_dialect(
        LogicalKind::DateTime, "DateTime64(3)", crate::system(Dbms::ClickHouse),
    );
    assert_eq!(clickhouse.native, "DateTime64(3)");
}

#[test]
fn postgres_and_mysql_temporal_precision_preserves_types_and_validates_ranges() {
    use er_diagrams::test_support::physical_generation::{generate_with_mapping_sizes, mapped_column_type, LogicalKind, MappingParts, TypeMappings};
    for (dbms, kind, declaration, base, precision) in [
        (Dbms::PostgreSql, LogicalKind::Time, "time(0) with time zone", "time with time zone", "0"),
        (Dbms::PostgreSql, LogicalKind::DateTime, "timestamp(6) without time zone", "timestamp without time zone", "6"),
        (Dbms::PostgreSql, LogicalKind::DateTime, "timestamptz(3)", "timestamptz", "3"),
        (Dbms::PostgreSql, LogicalKind::Time, "interval(4)", "interval", "4"),
        (Dbms::MySql, LogicalKind::Time, "TIME(0)", "TIME", "0"),
        (Dbms::MySql, LogicalKind::DateTime, "DATETIME(6)", "DATETIME", "6"),
        (Dbms::MariaDb, LogicalKind::DateTime, "TIMESTAMP(3)", "TIMESTAMP", "3"),
    ] {
        let dialect = crate::system(dbms);
        let parts = MappingParts::from_declaration_for_dialect(kind, declaration, dialect);
        assert_eq!((&*parts.native, &*parts.precision), (base, precision), "{dbms:?}");
        assert_eq!(parts.declaration_for_dialect(dialect).unwrap(), declaration);
        let mappings: TypeMappings = [(dbms, [(kind.name().into(), declaration.into())].into_iter().collect())]
            .into_iter().collect();
        let mut column = sample_schema().tables[0].columns[0].clone();
        column.data_type = kind.name().into();
        column.length = None;
        assert_eq!(mapped_column_type(&column, dialect, &mappings, true).unwrap(), declaration);
        assert_eq!(mapped_column_type(&column, dialect, &mappings, false).unwrap(), base);
        let mut logical = sample_schema();
        logical.tables.truncate(1);
        logical.tables[0].columns = vec![column.clone()];
        logical.relationships.clear();
        let physical = generate_with_mapping_sizes(&logical, dialect, &mappings, true).unwrap();
        let script = crate::ddl::script_tables(&physical, dialect, Default::default()).unwrap();
        assert!(script.contains(declaration), "{dbms:?}: {script}");
        let invalid = MappingParts { precision: "7".into(), ..parts };
        assert!(invalid.declaration_for_dialect(dialect).is_err());
        column.data_type = dialect.format_mapped_precision(base, 7);
        assert!(crate::ddl::column_type_error(&column, dialect).is_some(), "{dbms:?}: {}", column.data_type);
    }
    assert_eq!(crate::system(Dbms::PostgreSql).mapped_precision("TIMESTAMP").unwrap().1, None);
    for dbms in [Dbms::MySql, Dbms::MariaDb] {
        assert_eq!(crate::system(dbms).mapped_precision("DATETIME").unwrap().1, Some(0));
    }
}

#[test]
fn omitted_defaults_validate_required_parameters_for_each_database() {
    use er_diagrams::test_support::physical_generation::{mapped_column_type, TypeMappings};
    let mut column = sample_schema().tables[0].columns[0].clone();
    column.length = None;
    let mappings: TypeMappings = [(Dbms::MySql, [("TEXT".into(), "VARCHAR(100)".into())].into_iter().collect())]
        .into_iter().collect();
    column.data_type = mapped_column_type(&column, crate::system(Dbms::MySql), &mappings, false).unwrap();
    assert_eq!(column.data_type, "VARCHAR");
    assert!(crate::ddl::column_type_error(&column, crate::system(Dbms::MySql)).is_some());
    column.data_type = "TEXT".into();
    column.length = Some(35);
    assert_eq!(mapped_column_type(&column, crate::system(Dbms::MySql), &mappings, false).unwrap(), "VARCHAR(35)");
    column.data_type = "DECIMAL".into();
    column.length = None;
    column.data_type = mapped_column_type(&column, crate::system(Dbms::ClickHouse), &TypeMappings::new(), false).unwrap();
    assert_eq!(column.data_type, "Decimal");
    assert!(crate::ddl::column_type_error(&column, crate::system(Dbms::ClickHouse)).is_some());
    column.data_type = "DECIMAL".into();
    let incomplete: TypeMappings = [(Dbms::ClickHouse, [("DECIMAL".into(), "Decimal(12)".into())].into_iter().collect())]
        .into_iter().collect();
    assert!(mapped_column_type(&column, crate::system(Dbms::ClickHouse), &incomplete, true).is_err());
    column.data_type = "DECIMAL(12,2)".into();
    assert_eq!(mapped_column_type(&column, crate::system(Dbms::ClickHouse), &TypeMappings::new(), false).unwrap(), "Decimal(12, 2)");
}

#[test]
fn configured_mapping_uses_each_dialects_parameter_rules() {
    use er_diagrams::test_support::physical_generation::LogicalKind;
    for (dbms, native) in [
        (Dbms::SqlServer, "nvarchar(max)"),
        (Dbms::PostgreSql, "varchar(40)"),
        (Dbms::MySql, "VARCHAR(40)"),
        (Dbms::MariaDb, "VARCHAR(40)"),
        (Dbms::Firebird, "VARCHAR(40)"),
        (Dbms::Access, "TEXT(40)"),
    ] {
        let dialect = crate::system(dbms);
        let base = native.split('(').next().unwrap();
        assert_eq!(dialect.mapped_type(LogicalKind::Text, native, None, Some(80)).unwrap(), format!("{base}(80)"), "{dbms:?}");
        assert!(dialect.mapped_type(LogicalKind::Text, native, None, Some(0)).is_err(), "{dbms:?}");
    }
    for dbms in [Dbms::Sqlite, Dbms::Turso, Dbms::LibSql, Dbms::TursoRemote, Dbms::DuckDb, Dbms::ClickHouse, Dbms::GlueSql, Dbms::SurrealDb] {
        let dialect = crate::system(dbms);
        let native = dialect.native_type(LogicalKind::Text, None, None);
        assert!(dialect.mapped_type(LogicalKind::Text, &native, None, Some(80)).is_err(), "{dbms:?}");
    }
    for dbms in [Dbms::SqlServer, Dbms::PostgreSql, Dbms::MySql, Dbms::MariaDb, Dbms::Firebird, Dbms::DuckDb, Dbms::ClickHouse, Dbms::Access] {
        let dialect = crate::system(dbms);
        assert_eq!(dialect.mapped_type(LogicalKind::Decimal, "DECIMAL(9,2)", Some((18, 4)), None).unwrap(), "DECIMAL(18,4)", "{dbms:?}");
        assert!(dialect.mapped_type(LogicalKind::Decimal, "DECIMAL(9,2)", Some((39, 2)), None).is_err(), "{dbms:?}");
    }
    for dbms in [Dbms::MySql, Dbms::MariaDb] {
        assert!(crate::system(dbms).mapped_type(LogicalKind::Text, "VARCHAR", None, None).is_err());
    }
}

#[test]
fn specified_lookup_values_follow_the_generated_physical_model() {
    let mut logical = sample_schema();
    logical.tables[0].is_lookup = true;
    logical.tables[0].specified_values = true;
    logical.tables[0].lookup_rows = vec![vec![Some("".into()); logical.tables[0].columns.len()]];
    logical.tables[1].identity_overrides.insert(22, true);
    let physical = generate(&logical, crate::system(Dbms::PostgreSql)).unwrap();
    assert!(physical.tables[0].specified_values);
    assert_eq!(physical.tables[0].lookup_rows, logical.tables[0].lookup_rows);
    assert!(physical.tables[1].column_is_identity(&physical.tables[1].columns[0]));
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
fn logical_rowversion_generates_sql_server_versioning_and_rejects_unsupported_databases() {
    let mut logical = sample_schema();
    logical.tables.truncate(1);
    logical.relationships.clear();
    logical.tables[0].columns[0].data_type = "ROWVERSION".into();
    logical.tables[0].columns[0].length = None;
    logical.validate().unwrap();
    let physical = generate(&logical, crate::system(Dbms::SqlServer)).unwrap();
    assert_eq!(physical.tables[0].columns[0].data_type, "rowversion");
    for sql in [
        crate::ddl::generate(&physical, crate::system(Dbms::SqlServer), Default::default()).unwrap(),
        crate::ddl::script_tables(&physical, crate::system(Dbms::SqlServer), Default::default()).unwrap(),
        crate::ddl::object_script::generate(
            &physical, crate::system(Dbms::SqlServer),
            &crate::ddl::object_script::ObjectScript::Table(physical.tables[0].id), Default::default()
        ).unwrap(),
    ] {
        assert!(sql.to_ascii_lowercase().contains("description rowversion"), "{sql}");
    }
    for dbms in Dbms::ALL {
        if !matches!(dbms, Dbms::SqlServer | Dbms::PostgreSql | Dbms::MySql | Dbms::MariaDb) {
            let error = generate(&logical, crate::system(dbms)).err().unwrap();
            assert!(error.contains("automatic versioning is not implemented"), "{error}");
        }
    }
    logical.tables[0].columns[0].length = Some(8);
    assert!(generate(&logical, crate::system(Dbms::SqlServer)).is_err());
    logical.tables[0].columns[0].length = None;
    logical.tables[0].columns[1].data_type = "ROWVERSION".into();
    assert!(generate(&logical, crate::system(Dbms::SqlServer)).err().unwrap().contains("more than one"));
    let mut invalid = physical;
    invalid.tables[0].columns[1].data_type = "timestamp".into();
    assert!(crate::ddl::generate(&invalid, crate::system(Dbms::SqlServer), Default::default())
        .err().unwrap().contains("more than one rowversion"));
}

#[test]
fn logical_rowversion_generates_postgres_trigger_and_persists_metadata() {
    let mut logical = sample_schema();
    logical.tables.truncate(1);
    logical.relationships.clear();
    let column = &mut logical.tables[0].columns[0];
    column.name = "Version".into();
    column.data_type = "ROWVERSION".into();
    column.length = None;
    let physical = generate(&logical, crate::system(Dbms::PostgreSql)).unwrap();
    let column = &physical.tables[0].columns[0];
    assert_eq!(column.data_type, "bigint");
    assert!(!column.nullable);
    assert!(physical.tables[0].row_version_columns.contains(&column.id));
    physical.validate_native().unwrap();
    let json = serde_json::to_string(&physical).unwrap();
    let physical: Schema = serde_json::from_str(&json).unwrap();
    for sql in [
        crate::ddl::generate(&physical, crate::system(Dbms::PostgreSql), Default::default()).unwrap(),
        crate::ddl::script_tables(&physical, crate::system(Dbms::PostgreSql), Default::default()).unwrap(),
        crate::ddl::object_script::generate(
            &physical, crate::system(Dbms::PostgreSql),
            &crate::ddl::object_script::ObjectScript::Table(physical.tables[0].id), Default::default()
        ).unwrap(),
    ] {
        assert!(sql.contains("\"Version\" bigint NOT NULL"), "{sql}");
        assert!(sql.contains("NEW.\"Version\" := 1;"), "{sql}");
        assert!(sql.contains("NEW.\"Version\" := OLD.\"Version\" + 1;"), "{sql}");
        assert!(sql.contains("BEFORE INSERT OR UPDATE ON orders"), "{sql}");
    }
    let error = crate::ddl::script_tables(&physical, crate::system(Dbms::Sqlite), Default::default()).err().unwrap();
    assert!(error.contains("Automatic row versioning"), "{error}");
    let mut edited = physical.clone();
    edited.tables[0].columns[0].data_type = "text".into();
    assert!(crate::ddl::script_tables(&edited, crate::system(Dbms::PostgreSql), Default::default()).is_err());
    edited = physical.clone();
    edited.tables[0].columns[0].name = "version$$".into();
    let sql = crate::ddl::script_tables(&edited, crate::system(Dbms::PostgreSql), Default::default()).unwrap();
    assert!(sql.contains("AS $er_row_version_0$"), "{sql}");
    assert!(sql.contains("NEW.\"version$$\" := 1;"), "{sql}");
    logical.tables[0].columns[0].primary_key = true;
    assert!(generate(&logical, crate::system(Dbms::PostgreSql)).err().unwrap().contains("cannot be a primary key"));
}

#[test]
fn logical_rowversion_generates_mysql_family_insert_and_update_triggers() {
    let mut logical = sample_schema();
    logical.tables.truncate(1);
    logical.relationships.clear();
    let column = &mut logical.tables[0].columns[0];
    column.name = "row version".into();
    column.data_type = "ROWVERSION".into();
    column.length = None;
    for dbms in [Dbms::MySql, Dbms::MariaDb] {
        let system = crate::system(dbms);
        let physical = generate(&logical, system).unwrap();
        let column = &physical.tables[0].columns[0];
        assert_eq!(column.data_type, "bigint");
        assert!(!column.nullable);
        assert!(physical.tables[0].row_version_columns.contains(&column.id));
        for sql in [
            crate::ddl::generate(&physical, system, Default::default()).unwrap(),
            crate::ddl::script_tables(&physical, system, Default::default()).unwrap(),
            crate::ddl::object_script::generate(
                &physical, system, &crate::ddl::object_script::ObjectScript::Table(physical.tables[0].id), Default::default()
            ).unwrap(),
        ] {
            assert!(sql.contains("`row version` bigint NOT NULL DEFAULT 1"), "{sql}");
            assert!(sql.contains("BEFORE INSERT ON orders FOR EACH ROW SET NEW.`row version` = 1"), "{sql}");
            assert!(sql.contains("BEFORE UPDATE ON orders FOR EACH ROW SET NEW.`row version` = OLD.`row version` + 1"), "{sql}");
        }
    }
}

#[test]
fn preserves_schema_metadata_ids_and_relationships() {
    let mut logical = sample_schema();
    logical.tables[0].is_lookup = true;
    logical.tables[0].sync_key = true;
    logical.tables[0].columns[5].name = "orders_Id".into();
    let physical = generate(&logical, crate::system(Dbms::SqlServer)).unwrap();
    assert!(physical.tables[0].is_lookup);
    assert!(physical.tables[0].sync_key);
    assert_eq!(physical.tables[0].columns[5].name, "orders_Id");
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
fn lookup_marking_does_not_change_generated_ddl() {
    let mut logical = sample_schema();
    logical.tables.truncate(1);
    logical.relationships.clear();
    let mut physical = generate(&logical, crate::system(Dbms::Sqlite)).unwrap();
    let before = crate::ddl::script_tables(&physical, crate::system(Dbms::Sqlite), Default::default()).unwrap();
    physical.tables[0].is_lookup = true;
    let after = crate::ddl::script_tables(&physical, crate::system(Dbms::Sqlite), Default::default()).unwrap();
    assert_eq!(before, after);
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
