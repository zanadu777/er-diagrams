use super::*;
use std::collections::HashMap;

#[test]
fn procedure_metadata_query_qualifies_every_catalog_and_preserves_unavailable_definitions() {
    let sql = crate::dbms::sql_server::import::procedures_sql("[SelectedDatabase].");
    for catalog in [
        "procedures",
        "schemas",
        "sql_modules",
        "numbered_procedures",
    ] {
        assert!(
            sql.contains(&format!("[SelectedDatabase].sys.{catalog}")),
            "{sql}"
        );
    }
    assert!(sql.contains("LEFT JOIN [SelectedDatabase].sys.sql_modules"));
    assert!(sql.contains("p.is_ms_shipped=0"));
    assert!(sql.contains("n.procedure_number>1"));
    for column in [
        "is_auto_executed",
        "is_execution_replicated",
        "is_repl_serializable_only",
        "skips_repl_constraints",
    ] {
        assert!(sql.contains(&format!("p.{column}")), "{column}");
    }
    assert!(!sql.contains("DISTINCT"));
}

#[test]
fn function_metadata_query_qualifies_every_catalog_and_uses_documented_columns() {
    let sql = crate::dbms::sql_server::import::functions_sql("[SelectedDatabase].");
    for catalog in ["objects", "schemas", "sql_modules"] {
        assert!(
            sql.contains(&format!("[SelectedDatabase].sys.{catalog}")),
            "{sql}"
        );
    }
    assert!(sql.contains("LEFT JOIN [SelectedDatabase].sys.sql_modules"));
    assert!(sql.contains("o.is_ms_shipped=0") && sql.contains("'FN','IF','TF','FS','FT','AF'"));
}

#[test]
fn synonym_metadata_query_qualifies_catalogs_and_splits_targets_on_the_server() {
    let sql = crate::dbms::sql_server::import::synonyms_sql("[SelectedDatabase].");
    for catalog in ["synonyms", "schemas"] {
        assert!(
            sql.contains(&format!("[SelectedDatabase].sys.{catalog}")),
            "{sql}"
        );
    }
    for part in 1..=4 {
        assert!(
            sql.contains(&format!("PARSENAME(y.base_object_name,{part})")),
            "{sql}"
        );
    }
    assert!(sql.contains("y.is_ms_shipped=0"));
}

#[test]
fn catalog_metadata_queries_qualify_every_catalog_view() {
    use crate::dbms::sql_server::import::*;
    let prefix = "[SelectedDatabase].";
    let [types, columns, indexes, checks] = catalog_table_types_sql(prefix);
    let [functions, values, schemes] = catalog_partitions_sql(prefix);
    for (sql, catalogs) in [
        (
            catalog_schemas_sql(prefix),
            &["schemas", "database_principals"][..],
        ),
        (catalog_data_types_sql(prefix), &["types", "schemas"][..]),
        (types, &["table_types", "schemas"][..]),
        (
            columns,
            &[
                "columns",
                "table_types",
                "types",
                "identity_columns",
                "default_constraints",
                "computed_columns",
            ][..],
        ),
        (
            indexes,
            &["indexes", "hash_indexes", "index_columns", "columns"][..],
        ),
        (checks, &["check_constraints", "table_types"][..]),
        (
            catalog_database_triggers_sql(prefix),
            &["triggers", "sql_modules"][..],
        ),
        (
            functions,
            &["partition_functions", "partition_parameters", "types"][..],
        ),
        (values, &["partition_range_values"][..]),
        (
            schemes,
            &[
                "partition_schemes",
                "destination_data_spaces",
                "data_spaces",
            ][..],
        ),
    ] {
        for catalog in catalogs {
            assert!(
                sql.contains(&format!("[SelectedDatabase].sys.{catalog}")),
                "{catalog}: {sql}"
            );
        }
        assert!(
            !sql.replace("[SelectedDatabase].sys.", "").contains("sys."),
            "{sql}"
        );
    }
    assert!(catalog_schemas_sql(prefix).contains("schema_id>4 AND s.schema_id<16384"));
    assert!(catalog_database_triggers_sql(prefix).contains("parent_class=0"));
    let xml = catalog_xml_schema_collections_sql(prefix);
    assert!(
        xml.starts_with("EXEC [SelectedDatabase].sys.sp_executesql N'SELECT"),
        "{xml}"
    );
    assert!(
        catalog_xml_schema_collections_sql("").starts_with("SELECT")
            && xml.contains("xml_collection_id>65535")
    );
}

#[test]
fn imported_procedures_survive_physical_snapshot_persistence_and_scripting() {
    use crate::ddl::metadata::ProcedureDefinition;
    use crate::diagram::models::{Dbms, Schema};
    use crate::import::{
        ImportPreview,
        csv::{InferredColumn, InferredTable},
    };
    let preview = ImportPreview { database_properties: None,
        case_sensitive_names: false,
        warnings: Vec::new(),
        tables: vec![InferredTable {
            name: "Example".into(),
            schema_name: Some("dbo".into()),
            layout: Default::default(),
            json_table_prefix: None,
            rows: 0,
            columns: vec![InferredColumn {
                name: "Id".into(),
                data_type: "INTEGER".into(),
                length: None,
                nullable: false,
                primary_key: false,
                json: Default::default(),
            }],
        }],
        selected: vec![true],
        sequences: vec![],
        synonyms: Vec::new(),
        catalog: Default::default(),
        functions: vec![],
        views: vec![],
        links: vec![],
        native_types: vec![vec!["int".into()]],
        layout: Default::default(),
        table_definitions: vec![crate::ddl::metadata::TableDefinition {
            original_name: "Example".into(),
            original_schema: Some("dbo".into()),
            ..Default::default()
        }],
        procedures: vec![ProcedureDefinition {
            schema: "dbo".into(),
            name: "Report".into(),
            mysql: None,
            sql: Some("CREATE PROC dbo.Report AS SELECT Id FROM dbo.Example;".into()),
            ansi: true,
            quoted: true,
            startup: false,
            unsupported: vec![],
        }],
    };
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert!(schema == restored);
    assert_eq!(restored.procedures.len(), 1);
    let sql =
        crate::dbms::sql_server::script::procedure::generate(&restored, None, Default::default())
            .unwrap();
    assert!(sql.contains("CREATE PROC dbo.Report AS SELECT Id FROM dbo.Example;"));
    let table_sql = crate::ddl::script_tables(
        &restored,
        crate::system(Dbms::SqlServer),
        Default::default(),
    )
    .unwrap();
    assert!(!table_sql.contains("CREATE PROC"));
}

#[test]
fn distinct_expression_dependencies_order_by_selected_values() {
    assert!(EXPRESSION_DEPENDENCIES_SQL.starts_with("SELECT DISTINCT "));
    assert!(EXPRESSION_DEPENDENCIES_SQL.ends_with("ORDER BY 1,2"));
    assert!(!EXPRESSION_DEPENDENCIES_SQL.contains("ORDER BY d.referencing_id"));
}

#[test]
fn table_expression_self_references_are_not_external_dependencies() {
    let employee = 370100359;
    let dependencies = [(employee, vec![employee; 8])].into();
    assert!(table_dependency_errors(employee, &dependencies, &HashMap::new()).is_empty());
    let dependencies = [(employee, vec![employee, 99, 99, 98])].into();
    let errors = table_dependency_errors(employee, &dependencies, &HashMap::new());
    assert_eq!(errors.len(), 2);
    assert!(errors[0].contains("98"));
    assert!(errors[1].contains("99"));
    assert!(
        errors
            .iter()
            .all(|error| !error.contains(&employee.to_string()))
    );
}

#[test]
fn required_functions_are_created_in_order_and_batch_definitions_are_escaped() {
    let child = FunctionDefinition {
        schema: "dbo".into(),
        sql: Some(
            "/* outer /* inner */ */ ALTER FUNCTION dbo.child() RETURNS int AS BEGIN RETURN 1; END"
                .into(),
        ),
        ansi: true,
        quoted: true,
        dependencies: vec!["CREATE TYPE [dbo].[Small] FROM int NOT NULL;".into()],
        unsupported: vec![],
    };
    let parent = FunctionDefinition {
        schema: "dbo".into(),
        sql: Some(
            "CREATE FUNCTION dbo.parent() RETURNS varchar(10) AS BEGIN RETURN 'test'; END".into(),
        ),
        ansi: true,
        quoted: true,
        dependencies: vec![],
        unsupported: vec![],
    };
    let functions = [(2, child), (3, parent)].into();
    let deps = [(1, vec![3]), (3, vec![2])].into();
    let mut output = Vec::new();
    visit(
        1,
        &deps,
        &functions,
        &mut HashSet::new(),
        &mut HashSet::new(),
        &mut output,
    )
    .unwrap();
    let sql = output.join("\n");
    assert!(sql.find("CREATE TYPE").unwrap() < sql.find("CREATE FUNCTION dbo.child").unwrap());
    assert!(
        sql.find("CREATE FUNCTION dbo.child").unwrap()
            < sql.find("CREATE FUNCTION dbo.parent").unwrap()
    );
    assert!(sql.contains("RETURN ''test''"));
    assert!(!sql.contains("ALTER FUNCTION"));
    let cycle = [(2, vec![3]), (3, vec![2])].into();
    assert!(
        visit(
            2,
            &cycle,
            &functions,
            &mut HashSet::new(),
            &mut HashSet::new(),
            &mut vec![]
        )
        .is_err()
    );
    let external = [(3, vec![99])].into();
    assert!(
        visit(
            3,
            &external,
            &functions,
            &mut HashSet::new(),
            &mut HashSet::new(),
            &mut vec![]
        )
        .is_err()
    );
}

#[test]
fn index_metadata_uses_one_database_wide_batch_and_requires_every_result_set() {
    let sql = indexes::METADATA_SQL;
    assert_eq!(sql.matches(';').count(), 5);
    for catalog in [
        "sys.indexes",
        "sys.index_columns",
        "sys.spatial_index_tessellations",
        "sys.fulltext_indexes",
        "sys.fulltext_index_columns",
    ] {
        assert!(sql.contains(catalog), "Missing {catalog}");
    }

    assert!(sql.contains("ic.key_ordinal,ic.index_column_id"));
    assert!(
        !sql.contains("@P"),
        "There must not be a per-table parameter"
    );
    let sets = indexes::result_sets((0..5).map(|_| vec![]).collect()).unwrap();
    assert!(sets.iter().all(Vec::is_empty));
    for count in [0, 1, 4, 6] {
        assert!(indexes::result_sets((0..count).map(|_| vec![]).collect()).is_err());
    }
}

#[test]
fn metadata_boundaries_preserve_empty_middle_consecutive_and_trailing_sets() {
    for populated in [
        vec![],
        vec![0],
        vec![0, 1],
        vec![0, 1, 3],
        vec![4],
        vec![0, 1, 2, 3, 4],
    ] {
        let mut results = Vec::<Vec<usize>>::new();
        for index in 0..5 {
            indexes::append_item(&mut results, None).unwrap();
            if populated.contains(&index) {
                indexes::append_item(&mut results, Some(index)).unwrap();
            }
        }
        assert_eq!(results.len(), 5);
        for (index, rows) in results.iter().enumerate() {
            assert_eq!(
                rows,
                &if populated.contains(&index) {
                    vec![index]
                } else {
                    vec![]
                }
            );
        }
    }
    assert!(indexes::append_item(&mut Vec::new(), Some(1)).is_err());
}

#[test]
fn batch_index_columns_are_grouped_by_table_and_index_with_order_and_includes() {
    use crate::ddl::metadata::IndexDefinition;
    let mut definitions = std::collections::BTreeMap::from([
        (
            (10, 2),
            IndexDefinition {
                name: "IX_Shared".into(),
                ..Default::default()
            },
        ),
        (
            (20, 2),
            IndexDefinition {
                name: "IX_Shared".into(),
                ..Default::default()
            },
        ),
        (
            (10, 3),
            IndexDefinition {
                name: "IX_Other".into(),
                ..Default::default()
            },
        ),
    ]);
    indexes::add_column(&mut definitions, 10, 2, "Amount".into(), true, false);
    indexes::add_column(&mut definitions, 20, 2, "Customer".into(), false, false);
    indexes::add_column(&mut definitions, 10, 2, "Id".into(), false, false);
    indexes::add_column(&mut definitions, 10, 2, "Notes".into(), false, true);
    indexes::add_column(&mut definitions, 10, 3, "Date".into(), true, false);
    // Columns belonging to tables not imported must not contaminate another index.
    indexes::add_column(&mut definitions, 30, 2, "Excluded".into(), false, false);
    assert_eq!(
        definitions[&(10, 2)].columns,
        vec![("Amount".into(), true), ("Id".into(), false)]
    );
    assert_eq!(definitions[&(10, 2)].included, vec!["Notes"]);
    assert_eq!(
        definitions[&(20, 2)].columns,
        vec![("Customer".into(), false)]
    );
    assert_eq!(definitions[&(10, 3)].columns, vec![("Date".into(), true)]);
    assert_eq!(definitions.len(), 3);
}

#[test]
fn imported_indexes_survive_physical_snapshot_persistence_and_scripting() {
    use crate::ddl::metadata::{IndexDefinition, TableDefinition};
    use crate::diagram::models::{Dbms, Schema};
    use crate::import::{
        ImportPreview,
        csv::{InferredColumn, InferredTable},
    };
    let table = InferredTable {
        name: "Example".into(),
        schema_name: Some("dbo".into()),
        layout: Default::default(),
        json_table_prefix: None,
        rows: 0,
        columns: ["Id", "Amount", "Notes"]
            .iter()
            .map(|name| InferredColumn {
                name: (*name).into(),
                data_type: "INTEGER".into(),
                length: None,
                nullable: false,
                primary_key: false,
                json: Default::default(),
            })
            .collect(),
    };
    let preview = ImportPreview { database_properties: None,
        case_sensitive_names: false,
        warnings: Vec::new(),
        tables: vec![table],
        selected: vec![true],
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        views: vec![],
        links: vec![],
        native_types: vec![vec!["int".into(); 3]],
        layout: Default::default(),
        table_definitions: vec![TableDefinition {
            original_name: "Example".into(),
            original_schema: Some("dbo".into()),
            indexes: vec![IndexDefinition {
                name: "IX_Example".into(),
                kind: "NONCLUSTERED".into(),
                unique: true,
                columns: vec![("Amount".into(), true), ("Id".into(), false)],
                included: vec!["Notes".into()],
                filter: Some("[Amount] > 0".into()),
                options: " WITH (FILLFACTOR = 80)".into(),
                storage: " ON [PRIMARY]".into(),
                disabled: true,
                ..Default::default()
            }],
            ..Default::default()
        }],
    };
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert!(schema == restored);
    let sql = crate::ddl::script_tables(
        &restored,
        crate::system(Dbms::SqlServer),
        crate::ddl::identifier_quoting::IdentifierQuoting::Always,
    )
    .unwrap();
    for fragment in [
        "CREATE UNIQUE NONCLUSTERED INDEX [IX_Example]",
        "[Amount] DESC, [Id] ASC",
        "INCLUDE ([Notes]) WHERE [Amount] > 0",
        "FILLFACTOR = 80",
        "ON [PRIMARY]",
        "ALTER INDEX [IX_Example] ON [dbo].[Example] DISABLE",
    ] {
        assert!(sql.contains(fragment), "Missing {fragment} in {sql}");
    }
}
