#[test]
fn row_count_quotes_names_and_uses_bigint_on_sql_server() {
    use er_diagrams::test_support::dbms::query::{
        QueryBackend, QueryResult, ResultSet, count_table_rows,
    };
    use er_diagrams::test_support::diagram::models::Dbms;
    #[derive(Default)]
    struct Mock {
        sql: String,
        closed: bool,
    }
    impl QueryBackend for Mock {
        fn connect(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn execute(&mut self, sql: &str) -> QueryResult {
            self.sql = sql.into();
            QueryResult {
                sets: vec![ResultSet {
                    columns: vec!["count".into()],
                    rows: vec![vec!["3000000000".into()]],
                    ..Default::default()
                }],
                ..Default::default()
            }
        }
        fn close(&mut self) {
            self.closed = true;
        }
    }
    let mut backend = Mock::default();
    assert_eq!(
        count_table_rows(&mut backend, crate::system(Dbms::SqlServer), Some("dbo"), "odd]name").unwrap(),
        3_000_000_000
    );
    assert_eq!(backend.sql, "SELECT COUNT_BIG(*) FROM [dbo].[odd]]name]");
    assert!(backend.closed);
    for (schema, table, expected) in [
        ("odd.schema", "item", "SELECT COUNT_BIG(*) FROM [odd.schema].[item]"),
        ("odd", "schema.item", "SELECT COUNT_BIG(*) FROM [odd].[schema.item]"),
        ("a]b", "c]d", "SELECT COUNT_BIG(*) FROM [a]]b].[c]]d]"),
    ] {
        count_table_rows(&mut backend, crate::system(Dbms::SqlServer), Some(schema), table).unwrap();
        assert_eq!(backend.sql, expected);
    }
    count_table_rows(&mut backend, crate::system(Dbms::SqlServer), None, "dbo.item").unwrap();
    assert_eq!(backend.sql, "SELECT COUNT_BIG(*) FROM [dbo.item]");
}
