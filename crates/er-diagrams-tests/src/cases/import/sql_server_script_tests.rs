use super::*;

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
    for catalog in ["sys.indexes", "sys.index_columns", "sys.spatial_index_tessellations",
        "sys.fulltext_indexes", "sys.fulltext_index_columns"] {
        assert!(sql.contains(catalog), "Missing {catalog}");
    }

    assert!(sql.contains("ic.key_ordinal,ic.index_column_id"));
    assert!(!sql.contains("@P"), "There must not be a per-table parameter");
    let sets = indexes::result_sets((0..5).map(|_| vec![]).collect()).unwrap();
    assert!(sets.iter().all(Vec::is_empty));
    for count in [0, 1, 4, 6] {
        assert!(indexes::result_sets((0..count).map(|_| vec![]).collect()).is_err());
    }
}

#[test]
fn metadata_boundaries_preserve_empty_middle_consecutive_and_trailing_sets() {
    for populated in [vec![], vec![0], vec![0, 1], vec![0, 1, 3], vec![4], vec![0, 1, 2, 3, 4]] {
        let mut results = Vec::<Vec<usize>>::new();
        for index in 0..5 {
            indexes::append_item(&mut results, None).unwrap();
            if populated.contains(&index) {
                indexes::append_item(&mut results, Some(index)).unwrap();
            }
        }
        assert_eq!(results.len(), 5);
        for (index, rows) in results.iter().enumerate() {
            assert_eq!(rows, &if populated.contains(&index) { vec![index] } else { vec![] });
        }
    }
    assert!(indexes::append_item(&mut Vec::new(), Some(1)).is_err());
}

#[test]
fn batch_index_columns_are_grouped_by_table_and_index_with_order_and_includes() {
    use crate::ddl::table_script::IndexDefinition;
    let mut definitions = std::collections::BTreeMap::from([
        ((10, 2), IndexDefinition { name: "IX_Shared".into(), ..Default::default() }),
        ((20, 2), IndexDefinition { name: "IX_Shared".into(), ..Default::default() }),
        ((10, 3), IndexDefinition { name: "IX_Other".into(), ..Default::default() }),
    ]);
    indexes::add_column(&mut definitions, 10, 2, "Amount".into(), true, false);
    indexes::add_column(&mut definitions, 20, 2, "Customer".into(), false, false);
    indexes::add_column(&mut definitions, 10, 2, "Id".into(), false, false);
    indexes::add_column(&mut definitions, 10, 2, "Notes".into(), false, true);
    indexes::add_column(&mut definitions, 10, 3, "Date".into(), true, false);
    // Columns belonging to tables not imported must not contaminate another index.
    indexes::add_column(&mut definitions, 30, 2, "Excluded".into(), false, false);
    assert_eq!(definitions[&(10, 2)].columns, vec![("Amount".into(), true), ("Id".into(), false)]);
    assert_eq!(definitions[&(10, 2)].included, vec!["Notes"]);
    assert_eq!(definitions[&(20, 2)].columns, vec![("Customer".into(), false)]);
    assert_eq!(definitions[&(10, 3)].columns, vec![("Date".into(), true)]);
    assert_eq!(definitions.len(), 3);
}

#[test]
fn imported_indexes_survive_physical_snapshot_persistence_and_scripting() {
    use crate::ddl::table_script::{IndexDefinition, TableDefinition};
    use crate::import::{csv::{InferredTable, InferredColumn}, sqlite::SqlitePreview};
    use crate::diagram::models::{Schema, Dbms};
    let table = InferredTable {
        name: "dbo.Example".into(), layout: Default::default(), json_table_prefix: None, rows: 0,
        columns: ["Id", "Amount", "Notes"].iter().map(|name| InferredColumn {
            name: (*name).into(), data_type: "INTEGER".into(), length: None,
            nullable: false, primary_key: false, json: Default::default(),
        }).collect(),
    };
    let preview = SqlitePreview {
        tables: vec![table], selected: vec![true], views: vec![], links: vec![],
        native_types: vec![vec!["int".into(); 3]], layout: Default::default(),
        table_definitions: vec![TableDefinition {
            original_name: "dbo.Example".into(),
            indexes: vec![IndexDefinition {
                name: "IX_Example".into(), kind: "NONCLUSTERED".into(), unique: true,
                columns: vec![("Amount".into(), true), ("Id".into(), false)],
                included: vec!["Notes".into()], filter: Some("[Amount] > 0".into()),
                options: " WITH (FILLFACTOR = 80)".into(), storage: " ON [PRIMARY]".into(),
                disabled: true, ..Default::default()
            }], ..Default::default()
        }],
    };
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert!(schema == restored);
    let sql = crate::ddl::script_tables(&restored, Dbms::SqlServer,
        crate::ddl::identifier_quoting::IdentifierQuoting::Always).unwrap();
    for fragment in ["CREATE UNIQUE NONCLUSTERED INDEX [IX_Example]", "[Amount] DESC, [Id] ASC",
        "INCLUDE ([Notes]) WHERE [Amount] > 0", "FILLFACTOR = 80", "ON [PRIMARY]",
        "ALTER INDEX [IX_Example] ON [dbo].[Example] DISABLE"] {
        assert!(sql.contains(fragment), "Missing {fragment} in {sql}");
    }
}
