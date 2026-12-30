use er_diagrams::test_support::diagram::models::Dbms;
use er_diagrams::test_support::editor::explorer::physical_schema;
use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use rusqlite::Connection;

#[test]
fn turso_database_creation_scripts_new_utf8_file() {
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Turso);
    assert!(system.database_creation_note().unwrap().contains("UTF-8"));
    let mut diagram = er_diagrams::test_support::diagram::Diagram::new();
    diagram.add_table();
    let mut schema: er_diagrams::test_support::diagram::models::Schema =
        serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.tables = diagram.tables;
    let objects = er_diagrams::test_support::ddl::generate(&schema, system, IdentifierQuoting::WhenNeeded).unwrap();
    let sql = system.database_creation_script("example", &Default::default(), &schema, &objects).unwrap().unwrap();
    assert!(sql.contains("new local Turso database file"), "{sql}");
    assert!(sql.contains("-- CREATE TABLE"), "{sql}");
    assert!(!sql.lines().any(|line| line.starts_with("CREATE TABLE")));
    assert!(system.database_creation_script("example", &[("encoding".into(), "UTF-16be".into())].into_iter().collect(), &schema, "").is_err());
    let start = sql.find("-- CREATE TABLE").unwrap();
    let executable = sql[start..].lines().map(|line| line.strip_prefix("-- ").unwrap()).collect::<Vec<_>>().join("\n");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("created.turso");
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        let db = turso::Builder::new_local(path.to_str().unwrap()).build().await.unwrap();
        let conn = db.connect().unwrap();
        conn.execute(&executable, ()).await.unwrap();
        let mut rows = conn.query("PRAGMA encoding", ()).await.unwrap();
        let row = rows.next().await.unwrap().expect("encoding missing");
        assert_eq!(row.get::<String>(0).unwrap(), "UTF-8");
    });
    schema.tables[0].schema_name = Some("other".into());
    assert!(system.database_creation_script("example", &Default::default(), &schema, "").unwrap_err().contains("attached database"));
    schema.tables[0].schema_name = None;
    schema.tables[0].native = Some(Default::default());
    assert!(system.database_creation_script("example", &Default::default(), &schema, "").unwrap_err().contains("imported tables"));
}

#[test]
fn turso_imports_indexes_and_unique_constraints() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("indexes.turso");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let db = turso::Builder::new_local(path.to_str().unwrap()).build().await.unwrap();
        let conn = db.connect().unwrap();
        conn.execute("CREATE TABLE sample (id INTEGER PRIMARY KEY, code TEXT CONSTRAINT uq_code UNIQUE, label TEXT)", ()).await.unwrap();
        conn.execute("CREATE INDEX ix_label ON sample(label DESC)", ()).await.unwrap();
        conn.execute("CREATE UNIQUE INDEX ix_partial ON sample(label) WHERE label IS NOT NULL", ()).await.unwrap();
        let mut rows = conn.query("PRAGMA index_list(\"sample\")", ()).await.unwrap();
        let mut names = Vec::new();
        while let Some(row) = rows.next().await.unwrap() {
            names.push((row.get::<String>(1).unwrap(), row.get::<i64>(2).unwrap(), row.get::<String>(3).unwrap()));
        }
        drop(rows);
        assert!(names.iter().any(|entry| entry.0 == "ix_label" && entry.1 == 0));
        assert!(names.iter().any(|entry| entry.2 == "u"));
        let mut rows = conn.query("PRAGMA index_xinfo(\"ix_label\")", ()).await.unwrap();
        let row = rows.next().await.unwrap().expect("index column missing");
        assert_eq!(row.get::<String>(2).unwrap(), "label");
        assert_eq!(row.get::<i64>(3).unwrap(), 1);
    });
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = registry.get(Dbms::Turso).file_source(path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    let physical = physical_schema(&preview).unwrap();
    let indexes = &physical.tables[0].native.as_ref().unwrap().indexes;
    let pk = indexes.iter().find(|index| index.primary).unwrap();
    assert_eq!(pk.columns, vec![("id".into(), false)]);
    let unique = indexes
        .iter()
        .find(|index| index.name == "uq_code")
        .unwrap();
    assert!(unique.unique && unique.constraint && !unique.unnamed);
    assert_eq!(unique.columns, vec![("code".into(), false)]);
    let index = indexes
        .iter()
        .find(|index| index.name == "ix_label")
        .unwrap();
    assert_eq!(index.columns, vec![("label".into(), true)]);
    assert!(index.definition.as_ref().unwrap().contains("CREATE INDEX"));
    let partial = indexes
        .iter()
        .find(|index| index.name == "ix_partial")
        .unwrap();
    assert!(partial.unique);
    assert_eq!(partial.filter.as_deref(), Some("label IS NOT NULL"));
    assert!(
        !preview
            .warnings
            .iter()
            .any(|warning| warning.contains("ix_label"))
    );
}
#[test]
fn turso_imports_generated_columns_and_triggers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("generated.turso");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let db = turso::Builder::new_local(path.to_str().unwrap()).build().await.unwrap();
        let conn = db.connect().unwrap();
        conn.execute("CREATE TABLE sample (id INTEGER PRIMARY KEY, a INTEGER, b INTEGER GENERATED ALWAYS AS (a * 2) VIRTUAL, c INTEGER GENERATED ALWAYS AS (a + 1) STORED)", ()).await.unwrap();
        conn.execute("INSERT INTO sample (id, a) VALUES (7, 4)", ()).await.unwrap();
        conn.execute("CREATE TABLE \"odd table\" (\"input value\" INTEGER, \"twice value\" INTEGER GENERATED ALWAYS AS (\"input value\" * 2) VIRTUAL)", ()).await.unwrap();
        conn.execute("CREATE TRIGGER sample_insert AFTER INSERT ON sample BEGIN UPDATE sample SET a = 1 WHERE id = NEW.id; END", ()).await.unwrap();
        let mut rows = conn.query("PRAGMA table_xinfo(\"sample\")", ()).await.unwrap();
        let mut fields = Vec::new();
        while let Some(row) = rows.next().await.unwrap() {
            fields.push((row.get::<String>(1).unwrap(), row.get::<i64>(6).unwrap()));
        }
        assert_eq!(fields, vec![("id".into(), 0), ("a".into(), 0), ("b".into(), 2), ("c".into(), 3)]);
    });
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = registry.get(Dbms::Turso).file_source(path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    let sample = preview
        .tables
        .iter()
        .position(|table| table.name == "sample")
        .unwrap();
    assert_eq!(
        preview.tables[sample]
            .columns
            .iter()
            .map(|column| column.name.as_str())
            .collect::<Vec<_>>(),
        vec!["id", "a", "b", "c"]
    );
    assert!(
        !preview
            .warnings
            .iter()
            .any(|warning| warning.contains("sample_insert"))
    );
    let schema = physical_schema(&preview).unwrap();
    let metadata = schema
        .tables
        .iter()
        .find(|table| table.name == "sample")
        .unwrap()
        .native
        .as_ref()
        .unwrap();
    assert_eq!(metadata.columns["b"].computed.as_deref(), Some("a * 2"));
    assert!(!metadata.columns["b"].persisted);
    assert_eq!(metadata.columns["c"].computed.as_deref(), Some("a + 1"));
    assert!(metadata.columns["c"].persisted);
    assert_eq!(metadata.triggers.len(), 1);
    assert_eq!(metadata.triggers[0].name, "sample_insert");
    assert!(
        metadata.triggers[0]
            .sql
            .as_ref()
            .unwrap()
            .contains("AFTER INSERT")
    );
    let quoted = schema
        .tables
        .iter()
        .find(|table| table.name == "odd table")
        .unwrap()
        .native
        .as_ref()
        .unwrap();
    assert_eq!(
        quoted.columns["twice value"].computed.as_deref(),
        Some("\"input value\" * 2")
    );
    let mut backend = registry
        .get(Dbms::Turso)
        .query_backend(&source, None)
        .unwrap();
    backend.connect().unwrap();
    let rows = backend.execute("SELECT id, a, b, c FROM sample");
    assert!(!rows.failed, "{}", rows.message);
    assert_eq!(rows.sets[0].columns, vec!["id", "a", "b", "c"]);
    assert_eq!(rows.sets[0].rows, vec![vec!["7", "4", "8", "5"]]);
}
#[test]
fn turso_warns_about_view_triggers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("view-trigger.turso");
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE sample (id INTEGER PRIMARY KEY);
         CREATE VIEW sample_view AS SELECT id FROM sample;
         CREATE TRIGGER view_insert INSTEAD OF INSERT ON sample_view
         BEGIN INSERT INTO sample VALUES (NEW.id); END;",
        )
        .unwrap();
    drop(connection);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = registry.get(Dbms::Turso).file_source(path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    assert!(
        preview
            .warnings
            .iter()
            .any(|warning| warning.contains("view_insert") && warning.contains("sample_view"))
    );
    assert!(preview.require_complete().is_err());
}
#[test]
fn turso_imports_table_options() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("options.turso");
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch("CREATE TABLE sample (id INTEGER PRIMARY KEY) STRICT, WITHOUT ROWID;")
        .unwrap();
    drop(connection);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let db = turso::Builder::new_local(path.to_str().unwrap())
            .read_only(true)
            .build()
            .await
            .unwrap();
        let conn = db.connect().unwrap();
        let mut rows = conn.query("PRAGMA table_list", ()).await.unwrap();
        while let Some(row) = rows.next().await.unwrap() {
            if row.get::<String>(1).unwrap() == "sample" {
                assert_eq!(row.get::<i64>(4).unwrap(), 1);
                assert_eq!(row.get::<i64>(5).unwrap(), 1);
                return;
            }
        }
        panic!("sample table missing from table_list");
    });
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = registry.get(Dbms::Turso).file_source(path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    let schema = physical_schema(&preview).unwrap();
    assert_eq!(
        schema.tables[0].native.as_ref().unwrap().storage,
        "WITHOUT ROWID, STRICT"
    );
    preview.require_complete().unwrap();
}
#[test]
fn turso_local_import_and_queries() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.turso");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let db = turso::Builder::new_local(path.to_str().unwrap()).build().await.unwrap();
        let connection = db.connect().unwrap();
        connection.execute("CREATE TABLE parent (id INTEGER PRIMARY KEY, label TEXT NOT NULL DEFAULT 'fallback', CONSTRAINT ck_label CHECK (length(label) > 0))", ()).await.unwrap();
        connection.execute("INSERT INTO parent VALUES (1, 'sample')", ()).await.unwrap();
        connection.execute("CREATE VIEW parents AS SELECT id, label FROM parent", ()).await.unwrap();
    });
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Turso);
    let source = system.file_source(path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    assert_eq!(preview.tables.len(), 1);
    assert!(preview.tables[0].columns[0].primary_key);
    assert_eq!(preview.views.len(), 1);
    preview.require_complete().unwrap();
    let physical = physical_schema(&preview).unwrap();
    assert_eq!(physical.tables.len(), 1);
    let native = physical.tables[0].native.as_ref().unwrap();
    assert!(native.columns["id"].nullable_key);
    assert_eq!(
        native.columns["label"].default.as_ref().unwrap().1,
        "'fallback'"
    );
    assert_eq!(native.checks[0].name, "ck_label");
    assert_eq!(native.checks[0].expression, "length(label) > 0");
    let script = system
        .script_tables(&physical, None, IdentifierQuoting::Always)
        .unwrap();
    assert!(script.contains("CREATE TABLE parent"));
    assert!(script.contains("DEFAULT 'fallback'"));
    assert!(script.contains("CHECK (length(label) > 0)"));
    let checks = system
        .script_object(
            &physical,
            &er_diagrams::test_support::ddl::object_script::ObjectScript::Checks(None),
            IdentifierQuoting::Always,
        )
        .unwrap();
    assert!(checks.contains("CHECK (length(label) > 0)"));
    let mut edited = physical.clone();
    edited.tables[0].columns[0].name = "renamed_id".into();
    assert!(
        system
            .script_tables(&edited, None, IdentifierQuoting::Always)
            .is_err()
    );
    let saved = serde_json::to_string(&source).unwrap();
    assert_eq!(
        serde_json::from_str::<er_diagrams::test_support::diagram::models::DatabaseSource>(&saved)
            .unwrap(),
        source
    );
    let mut query = system.query_backend(&source, None).unwrap();
    query.connect().unwrap();
    let result = query.execute("SELECT id, label FROM parent");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows, vec![vec!["1", "sample"]]);
    let result = query.execute("SELECT id FROM parent NOT INDEXED");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows, vec![vec!["1"]]);
    assert!(
        query
            .execute("SELECT id FROM parent NOT INDEXED; DELETE FROM parent")
            .failed
    );
    let result = query.execute("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 10001) SELECT i FROM n");
    assert!(!result.failed, "{}", result.message);
    assert!(result.truncated);
    assert_eq!(
        result.sets[0].rows.len(),
        er_diagrams::test_support::dbms::query::MAX_ROWS
    );
    assert_eq!(registry.read_source(&source, None).unwrap().tables.len(), 1);
    assert_eq!(
        er_diagrams::test_support::dbms::query::count_table_rows(query.as_mut(), system, None, "parent")
            .unwrap(),
        1
    );
    let mut query = system.query_backend(&source, None).unwrap();
    query.connect().unwrap();
    assert!(query.execute("SELECT 1; DELETE FROM parent").failed);
    query.connect().unwrap();
    let result = query.execute("INSERT INTO parent VALUES (2, 'new')");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(false));
    let result = query.execute("BEGIN");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(true));
    let result = query.execute("DELETE FROM parent WHERE id = 1");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(true));
    let result = query.execute("ROLLBACK");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(false));
    let result = query.execute("SELECT COUNT(*) FROM parent");
    assert_eq!(result.sets[0].rows, vec![vec!["2"]]);
    let result = query.execute("BEGIN");
    assert!(!result.failed, "{}", result.message);
    let result = query.execute("DELETE FROM parent");
    assert!(!result.failed, "{}", result.message);
    query.close();
    query.connect().unwrap();
    let result = query.execute("SELECT COUNT(*) FROM parent");
    assert_eq!(result.sets[0].rows, vec![vec!["2"]]);
    query.close();
    let mut counter = system.row_count_backend(&source, None).unwrap();
    counter.connect().unwrap();
    assert!(counter.execute("DELETE FROM parent").failed);
    counter.close();
    query.connect().unwrap();
    assert!(!query.execute("BEGIN").failed);
    assert!(!query.execute("DELETE FROM parent").failed);
    assert!(query.execute("SELECT * FROM missing_table").failed);
    query.connect().unwrap();
    let result = query.execute("SELECT COUNT(*) FROM parent");
    assert_eq!(result.sets[0].rows, vec![vec!["2"]]);
    query.close();
    let missing = dir.path().join("missing.turso");
    let source = system.file_source(missing.clone()).unwrap();
    assert!(registry.read_source(&source, None).is_err());
    assert!(!missing.exists());
    let invalid = dir.path().join("invalid.turso");
    std::fs::write(&invalid, b"not a database").unwrap();
    assert!(
        registry
            .read_source(&system.file_source(invalid.clone()).unwrap(), None)
            .is_err()
    );
    assert_eq!(std::fs::read(invalid).unwrap(), b"not a database");
}
#[test]
fn turso_warns_about_conflict_clauses() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("conflict.turso");
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch("CREATE TABLE sample (id TEXT PRIMARY KEY ON CONFLICT REPLACE);")
        .unwrap();
    drop(connection);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = registry.get(Dbms::Turso).file_source(path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    assert!(
        preview
            .warnings
            .iter()
            .any(|warning| warning.contains("ON CONFLICT"))
    );
    let schema = physical_schema(&preview).unwrap();
    let native = schema.tables[0].native.as_ref().unwrap();
    assert!(native.columns["id"].nullable_key);
    assert!(native.definition.as_deref().unwrap().contains("ON CONFLICT"));
    assert!(preview.require_complete().is_err());
}
#[test]
fn turso_imports_foreign_key_relationships() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("relations.turso");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let db = turso::Builder::new_local(path.to_str().unwrap()).build().await.unwrap();
        let connection = db.connect().unwrap();
        connection.execute("CREATE TABLE parent (id INTEGER PRIMARY KEY)", ()).await.unwrap();
        connection.execute("CREATE TABLE child (id INTEGER PRIMARY KEY, parent_id INTEGER, CONSTRAINT fk_named FOREIGN KEY (parent_id) REFERENCES parent(id) ON DELETE CASCADE ON UPDATE SET NULL)", ()).await.unwrap();
        connection.execute("CREATE TABLE composite_parent (a INTEGER, b INTEGER, PRIMARY KEY (b, a))", ()).await.unwrap();
        connection.execute("CREATE TABLE composite_child (x INTEGER, y INTEGER, FOREIGN KEY (x, y) REFERENCES composite_parent)", ()).await.unwrap();
        connection.execute("CREATE TABLE unique_parent (id INTEGER PRIMARY KEY, code TEXT UNIQUE)", ()).await.unwrap();
        connection.execute("CREATE TABLE unique_child (code TEXT REFERENCES unique_parent(code) ON DELETE CASCADE)", ()).await.unwrap();
        connection.execute("CREATE TABLE multi_unique (a INTEGER, b INTEGER, CONSTRAINT uq_ab UNIQUE(a, b))", ()).await.unwrap();
        connection.execute("CREATE TABLE multi_child (x INTEGER, y INTEGER, CONSTRAINT fk_ab FOREIGN KEY(x, y) REFERENCES multi_unique(a, b))", ()).await.unwrap();
        connection.execute("CREATE TABLE ambiguous (parent_id INTEGER, CONSTRAINT fk_first FOREIGN KEY (parent_id) REFERENCES parent(id), CONSTRAINT fk_second FOREIGN KEY (parent_id) REFERENCES parent(id))", ()).await.unwrap();
        let mut rows = connection.query("PRAGMA foreign_key_list(\"child\")", ()).await.unwrap();
        let row = rows.next().await.unwrap().expect("foreign key metadata missing");
        assert_eq!(row.get::<String>(2).unwrap(), "parent");
        assert_eq!(row.get::<String>(3).unwrap(), "parent_id");
        assert_eq!(row.get::<String>(4).unwrap(), "id");
        assert!(rows.next().await.unwrap().is_none());
    });
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = registry.get(Dbms::Turso).file_source(path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    assert_eq!(preview.links.len(), 8);
    let child = preview
        .tables
        .iter()
        .position(|table| table.name == "composite_child")
        .unwrap();
    let parent = preview
        .tables
        .iter()
        .position(|table| table.name == "composite_parent")
        .unwrap();
    let links = preview
        .links
        .iter()
        .filter(|link| link.child == child)
        .collect::<Vec<_>>();
    assert_eq!(links.len(), 2);
    assert!(links.iter().all(|link| link.parent == parent));
    assert!(
        links
            .iter()
            .all(|link| link.foreign_key_group.as_ref().unwrap().count == 2)
    );
    for link in &links {
        let part = link.foreign_key_group.as_ref().unwrap();
        assert_eq!(
            preview.tables[child].columns[link.foreign_key].name,
            ["x", "y"][part.ordinal]
        );
        assert_eq!(
            preview.tables[parent].columns[link.primary_key].name,
            ["b", "a"][part.ordinal]
        );
    }
    let unique_child = preview
        .tables
        .iter()
        .position(|table| table.name == "unique_child")
        .unwrap();
    let link = preview
        .links
        .iter()
        .find(|link| link.child == unique_child)
        .unwrap();
    assert!(link.foreign_key_group.is_some());
    assert!(
        preview
            .warnings
            .iter()
            .any(|warning| warning.contains("could not be matched unambiguously"))
    );
    assert!(preview.require_complete().is_err());
    let physical = physical_schema(&preview).unwrap();
    assert_eq!(physical.relationships.len(), 8);
    assert_eq!(
        physical
            .relationships
            .iter()
            .filter(|link| link
                .foreign_key
                .as_ref()
                .is_some_and(|part| part.count == 2))
            .count(),
        4
    );
    let child = physical
        .tables
        .iter()
        .find(|table| table.name == "child")
        .unwrap();
    let foreign_key = child
        .native
        .as_ref()
        .unwrap()
        .foreign_keys
        .values()
        .next()
        .unwrap();
    assert_eq!(foreign_key.name, "fk_named");
    assert_eq!(foreign_key.delete_action, "CASCADE");
    assert_eq!(foreign_key.update_action, "SET_NULL");
    assert!(!foreign_key.unnamed);
    let composite = physical
        .tables
        .iter()
        .find(|table| table.name == "composite_child")
        .unwrap();
    let foreign_key = composite
        .native
        .as_ref()
        .unwrap()
        .foreign_keys
        .values()
        .next()
        .unwrap();
    assert!(foreign_key.default_target);
    assert!(foreign_key.unnamed);
    let unique = physical
        .tables
        .iter()
        .find(|table| table.name == "unique_child")
        .unwrap();
    assert_eq!(
        unique
            .native
            .as_ref()
            .unwrap()
            .foreign_keys
            .values()
            .next()
            .unwrap()
            .delete_action,
        "CASCADE"
    );
    let multi = physical
        .tables
        .iter()
        .find(|table| table.name == "multi_child")
        .unwrap();
    assert_eq!(
        multi
            .native
            .as_ref()
            .unwrap()
            .foreign_keys
            .values()
            .next()
            .unwrap()
            .name,
        "fk_ab"
    );
    let ambiguous = physical
        .tables
        .iter()
        .find(|table| table.name == "ambiguous")
        .unwrap();
    assert!(ambiguous.native.as_ref().unwrap().foreign_keys.is_empty());
}
