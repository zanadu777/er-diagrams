use er_diagrams::test_support::dbms::sqlite::import::metadata::parse::*;
#[test]
fn reads_names_expressions_and_references() {
    let table = create_table(
        "CREATE TABLE \"order\" (id INTEGER CONSTRAINT pk_order PRIMARY KEY AUTOINCREMENT, \
         qty INT NOT NULL CHECK (qty > 0), name TEXT COLLATE NOCASE UNIQUE, \
         total AS (qty * 2) STORED, customer INT REFERENCES customer(id) ON DELETE SET NULL DEFERRABLE INITIALLY DEFERRED, \
         CONSTRAINT ck_name CHECK (length(name, ',') < 10), \
         CONSTRAINT fk_x FOREIGN KEY (qty, name) REFERENCES other (a, b) ON UPDATE NO ACTION)",
    ).unwrap();
    assert_eq!(table.primary_name.as_deref(), Some("pk_order"));
    assert!(table.columns[0].autoincrement);
    assert_eq!(
        table.checks,
        vec![
            (None, "qty > 0".to_owned()),
            (Some("ck_name".into()), "length(name, ',') < 10".into())
        ]
    );
    assert_eq!(table.columns[2].collation.as_deref(), Some("NOCASE"));
    assert_eq!(table.columns[2].unique_names, vec![None]);
    assert_eq!(table.columns[3].generated.as_deref(), Some("qty * 2"));
    assert_eq!(table.references.len(), 2);
    assert_eq!(table.references[0].columns, vec!["customer"]);
    assert_eq!(table.references[0].targets, vec!["id"]);
    assert_eq!(
        table.references[0].deferrable,
        "DEFERRABLE INITIALLY DEFERRED"
    );
    assert_eq!(table.references[1].name.as_deref(), Some("fk_x"));
    assert_eq!(table.references[1].columns, vec!["qty", "name"]);
    assert_eq!(table.references[1].table, "other");
    assert_eq!(table.references[1].targets, vec!["a", "b"]);
}

#[test]
fn finds_index_filters_and_literals() {
    assert_eq!(
        index_filter("CREATE INDEX i ON t (a) WHERE a > (1) AND b IS NULL").as_deref(),
        Some("a > (1) AND b IS NULL")
    );
    assert_eq!(index_filter("CREATE INDEX i ON t (a)"), None);
    for literal in [
        "0",
        "-1",
        "1.5",
        "'x'",
        "NULL",
        "CURRENT_TIMESTAMP",
        "X'00'",
        "1e5",
    ] {
        assert!(literal_default(literal), "{literal}");
    }
    for expression in ["1 + 2", "datetime('now')", "(1)"] {
        assert!(!literal_default(expression), "{expression}");
    }
}
