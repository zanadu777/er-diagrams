use er_diagrams::test_support::diagram::models::Dbms;
use er_diagrams::test_support::editor::explorer::physical_schema;

#[test]
fn gluesql_redb_import_and_source_persistence() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.redb");
    let storage = gluesql::prelude::RedbStorage::new(&path).unwrap();
    let mut glue = gluesql::prelude::Glue::new(storage);
    glue.execute(
        "CREATE TABLE parent (id INT CONSTRAINT pk_parent PRIMARY KEY, label TEXT NOT NULL)",
    )
    .unwrap();
    glue.execute("CREATE TABLE child (id INT PRIMARY KEY, parent_id INT, CONSTRAINT fk_parent FOREIGN KEY (parent_id) REFERENCES parent (id))").unwrap();
    glue.execute("INSERT INTO parent VALUES (1, 'sample')")
        .unwrap();
    drop(glue);

    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = registry
        .get(Dbms::GlueSql)
        .file_source(path.clone())
        .unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    assert!(
        preview
            .warnings
            .iter()
            .any(|warning| warning.contains("declared name") && warning.contains("parent.id"))
    );
    assert!(preview.require_complete().is_err());
    assert_eq!(preview.tables.len(), 2);
    assert_eq!(preview.links.len(), 1);
    let parent = preview
        .tables
        .iter()
        .find(|table| table.name == "parent")
        .unwrap();
    assert!(parent.columns[0].primary_key);
    assert!(!parent.columns[1].nullable);
    let physical = physical_schema(&preview).unwrap();
    assert_eq!(physical.tables.len(), 2);
    let child = physical
        .tables
        .iter()
        .find(|table| table.name == "child")
        .unwrap();
    let key = &child.native.as_ref().unwrap().foreign_keys["fk_parent"];
    assert_eq!(key.name, "fk_parent");
    assert_eq!(key.delete_action, "NO_ACTION");
    assert_eq!(key.update_action, "NO_ACTION");
    let saved = serde_json::to_string(&source).unwrap();
    assert_eq!(
        serde_json::from_str::<er_diagrams::test_support::diagram::models::DatabaseSource>(&saved)
            .unwrap(),
        source
    );
    let system = registry.get(Dbms::GlueSql);
    let mut count = system.row_count_backend(&source, None).unwrap();
    assert_eq!(
        er_diagrams::test_support::dbms::query::count_table_rows(count.as_mut(), system, None, "parent")
            .unwrap(),
        1
    );
    assert_eq!(
        er_diagrams::test_support::dbms::query::count_table_rows(count.as_mut(), system, None, "child")
            .unwrap(),
        0
    );
    let mut query = system.query_backend(&source, None).unwrap();
    query.connect().unwrap();
    let rows = query.execute("SELECT   *  FROM \"parent\";");
    assert!(!rows.failed, "{}", rows.message);
    assert_eq!(rows.sets[0].columns, vec!["id", "label"]);
    assert_eq!(rows.sets[0].rows, vec![vec!["1", "sample"]]);
    let rows = query.execute("SELECT label FROM parent WHERE id = 1");
    assert!(!rows.failed, "{}", rows.message);
    assert_eq!(rows.sets[0].rows, vec![vec!["sample"]]);
    assert_eq!(registry.read_source(&source, None).unwrap().tables.len(), 2);
    query.close();

    let storage = gluesql::prelude::RedbStorage::new(&path).unwrap();
    let mut glue = gluesql::prelude::Glue::new(storage);
    glue.execute("CREATE INDEX parent_label ON parent (label DESC)")
        .unwrap();
    glue.execute("CREATE TABLE defaults (label TEXT DEFAULT 'can''t', code TEXT UNIQUE)")
        .unwrap();
    drop(glue);
    let preview = registry.read_source(&source, None).unwrap();
    assert!(
        preview
            .warnings
            .iter()
            .any(|warning| warning.contains("parent_label") && warning.contains("sort direction"))
    );
    assert!(
        !preview
            .warnings
            .iter()
            .any(|warning| warning.contains("default for 'defaults.label'"))
    );
    assert!(
        !preview
            .warnings
            .iter()
            .any(|warning| warning.contains("unique constraint for 'defaults.code'"))
    );
    let physical = physical_schema(&preview).unwrap();
    let parent = physical
        .tables
        .iter()
        .find(|table| table.name == "parent")
        .unwrap()
        .native
        .as_ref()
        .unwrap();
    let index = parent
        .indexes
        .iter()
        .find(|index| index.name == "parent_label")
        .unwrap();
    assert_eq!(index.columns, vec![("label".into(), false)]);
    assert_eq!(index.options, "GlueSQL index order: BOTH");
    let defaults = physical
        .tables
        .iter()
        .find(|table| table.name == "defaults")
        .unwrap()
        .native
        .as_ref()
        .unwrap();
    assert_eq!(
        defaults.columns["label"].default.as_ref().unwrap().1,
        "'can''t'"
    );
    let unique = defaults
        .indexes
        .iter()
        .find(|index| !index.primary)
        .unwrap();
    assert!(unique.unique && unique.constraint && unique.unnamed);
    assert_eq!(unique.columns, vec![("code".into(), false)]);
    assert!(preview.require_complete().is_err());

    {
        use gluesql::core::{
            ast::Expr,
            store::{Store, StoreMut, Transaction},
        };
        let mut storage = gluesql::prelude::RedbStorage::new(&path).unwrap();
        let mut schema = storage.fetch_schema("parent").unwrap().unwrap();
        schema.indexes[0].expr = Expr::Nested(Box::new(Expr::Identifier("label".into())));
        storage.begin(false).unwrap();
        storage.insert_schema(&schema).unwrap();
        storage.commit().unwrap();
    }
    let preview = registry.read_source(&source, None).unwrap();
    assert!(
        preview
            .warnings
            .iter()
            .any(|warning| warning.contains("parent_label") && warning.contains("not imported"))
    );
    assert!(preview.require_complete().is_err());

    let missing = dir.path().join("missing.redb");
    let missing_source = registry
        .get(Dbms::GlueSql)
        .file_source(missing.clone())
        .unwrap();
    assert!(registry.read_source(&missing_source, None).is_err());
    assert!(!missing.exists());
    let invalid = dir.path().join("invalid.redb");
    std::fs::write(&invalid, b"not a database").unwrap();
    let invalid_source = system.file_source(invalid.clone()).unwrap();
    assert!(registry.read_source(&invalid_source, None).is_err());
    assert_eq!(std::fs::read(invalid).unwrap(), b"not a database");
}
#[test]
fn gluesql_literal_defaults_can_be_refreshed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("literal.redb");
    let mut glue = gluesql::prelude::Glue::new(gluesql::prelude::RedbStorage::new(&path).unwrap());
    glue.execute("CREATE TABLE sample (label TEXT DEFAULT 'can''t', amount INT DEFAULT 42)")
        .unwrap();
    drop(glue);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = registry.get(Dbms::GlueSql).file_source(path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    let native = schema.tables[0].native.as_ref().unwrap();
    assert_eq!(
        native.columns["label"].default.as_ref().unwrap().1,
        "'can''t'"
    );
    assert_eq!(native.columns["amount"].default.as_ref().unwrap().1, "42");
}
#[test]
fn gluesql_warns_when_foreign_key_name_may_be_generated() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("unnamed.redb");
    let mut glue = gluesql::prelude::Glue::new(gluesql::prelude::RedbStorage::new(&path).unwrap());
    glue.execute("CREATE TABLE parent (id INT PRIMARY KEY)")
        .unwrap();
    glue.execute(
        "CREATE TABLE child (parent_id INT, FOREIGN KEY (parent_id) REFERENCES parent (id))",
    )
    .unwrap();
    drop(glue);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = registry.get(Dbms::GlueSql).file_source(path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    assert!(
        preview
            .warnings
            .iter()
            .any(|warning| warning.contains("FK_parent_id-parent_id")
                && warning.contains("ambiguous"))
    );
    assert!(preview.require_complete().is_err());
    let schema = physical_schema(&preview).unwrap();
    let child = schema
        .tables
        .iter()
        .find(|table| table.name == "child")
        .unwrap();
    assert!(
        child
            .native
            .as_ref()
            .unwrap()
            .foreign_keys
            .contains_key("FK_parent_id-parent_id")
    );
}
#[test]
fn gluesql_query_limits_and_quoted_names() {
    use gluesql::core::{
        data::Value,
        store::{StoreMut, Transaction},
    };

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("limits.redb");
    let mut glue = gluesql::prelude::Glue::new(gluesql::prelude::RedbStorage::new(&path).unwrap());
    glue.execute("CREATE TABLE \"odd name\" (id INT, text_value TEXT)")
        .unwrap();
    glue.execute("CREATE TABLE \"a\"\"b\" (id INT)").unwrap();
    let rows = (0..10001)
        .map(|id| vec![Value::I64(id), Value::Str("x".into())])
        .collect();
    glue.storage.begin(false).unwrap();
    glue.storage.append_data("odd name", rows).unwrap();
    glue.storage.commit().unwrap();
    drop(glue);

    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::GlueSql);
    let source = system.file_source(path).unwrap();
    let mut query = system.query_backend(&source, None).unwrap();
    query.connect().unwrap();
    let result = query.execute("SELECT * FROM \"odd name\"");
    assert!(!result.failed, "{}", result.message);
    assert!(result.truncated);
    assert_eq!(
        result.sets[0].rows.len(),
        er_diagrams::test_support::dbms::query::MAX_ROWS
    );
    let result = query.execute("SELECT COUNT(*) FROM \"odd name\"");
    assert_eq!(result.sets[0].rows, vec![vec!["10001"]]);
    let result = query.execute("SELECT * FROM \"a\"\"b\"");
    assert!(!result.failed, "{}", result.message);
    let filtered = query.execute("SELECT * FROM \"odd name\" WHERE id = 1");
    assert!(!filtered.failed, "{}", filtered.message);
    assert_eq!(filtered.sets[0].rows.len(), 1);
    let multiple = query
        .execute("SELECT id FROM \"odd name\" WHERE id = 1; SELECT COUNT(*) FROM \"odd name\"");
    assert!(!multiple.failed, "{}", multiple.message);
    assert_eq!(multiple.sets.len(), 2);
    query.close();
}
#[test]
fn gluesql_query_executes_writes_and_scoped_transactions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("writes.redb");
    let mut glue = gluesql::prelude::Glue::new(gluesql::prelude::RedbStorage::new(&path).unwrap());
    glue.execute("CREATE TABLE item (id INT, label TEXT)")
        .unwrap();
    drop(glue);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::GlueSql);
    let source = system.file_source(path.clone()).unwrap();
    let mut query = system.query_backend(&source, None).unwrap();
    query.connect().unwrap();
    let result = query.execute(
        "BEGIN; INSERT INTO item VALUES (1, 'one'); COMMIT; SELECT label FROM item WHERE id = 1",
    );
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows, vec![vec!["one"]]);
    let result = query.execute("BEGIN; INSERT INTO item VALUES (2, 'two')");
    assert!(
        result.failed && result.message.contains("rolled back"),
        "{}",
        result.message
    );
    let result = query.execute("SELECT COUNT(*) FROM item");
    assert_eq!(result.sets[0].rows, vec![vec!["1"]]);
    let result = query.execute("INSERT INTO item VALUES (3, 'three'); SELECT * FROM missing_table");
    assert!(
        result.failed
            && result
                .message
                .contains("Earlier statements may have committed"),
        "{}",
        result.message
    );
    let result = query.execute("SELECT COUNT(*) FROM item");
    assert_eq!(result.sets[0].rows, vec![vec!["2"]]);
    let result =
        query.execute("BEGIN; INSERT INTO item VALUES (4, 'four'); SELECT * FROM missing_table");
    assert!(
        result.failed && result.message.contains("rolled back"),
        "{}",
        result.message
    );
    let result = query.execute("SELECT COUNT(*) FROM item");
    assert_eq!(result.sets[0].rows, vec![vec!["2"]]);
    query.close();
    let mut glue = gluesql::prelude::Glue::new(gluesql::prelude::RedbStorage::new(&path).unwrap());
    assert_eq!(glue.execute("SELECT COUNT(*) FROM item").unwrap().len(), 1);
}
