use super::*;

#[test]
fn declared_types_are_mapped_to_logical_types_without_losing_native_declarations() {
    let (_dir, path) = database(
        "CREATE TABLE example (name VARCHAR(42), amount DECIMAL(18,4), flag BOOLEAN, payload BLOB(12), custom GEOGRAPHY);",
    );
    let preview = infer_file(&path).unwrap();
    let columns = &preview.tables[0].columns;
    assert_eq!(
        (&columns[0].data_type, columns[0].length),
        (&"TEXT".to_owned(), Some(42))
    );
    assert_eq!(columns[1].data_type, "DECIMAL(18,4)");
    assert_eq!(columns[2].data_type, "BOOLEAN");
    assert_eq!(
        (&columns[3].data_type, columns[3].length),
        (&"BINARY".to_owned(), Some(12))
    );
    assert_eq!(columns[4].data_type, "GEOGRAPHY");
    assert_eq!(
        preview.native_types[0],
        [
            "VARCHAR(42)",
            "DECIMAL(18,4)",
            "BOOLEAN",
            "BLOB(12)",
            "GEOGRAPHY"
        ]
    );
}

fn database(sql: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("schema.db");
    let connection = Connection::open(&path).unwrap();
    connection.execute_batch(sql).unwrap();
    drop(connection);
    (dir, path)
}

#[test]
fn suggests_longest_observed_text_lengths_without_changing_database() {
    let (_dir, path) = database(
        r#"
            CREATE TABLE "odd""name" ("quoted""column" TEXT, empty TEXT, mixed TEXT, custom VARCHAR(50));
            INSERT INTO "odd""name" VALUES ('é', NULL, x'11223344', 'first');
            INSERT INTO "odd""name" VALUES ('  界界  ', '', 'a' || char(0) || 'bc', 'second');
            "#,
    );
    let preview = infer_file(&path).unwrap();
    let columns = &preview.tables[0].columns;
    assert_eq!(columns[0].length, Some(6));
    assert_eq!(columns[1].length, None);
    assert_eq!(columns[2].length, Some(4));
    assert_eq!(columns[3].data_type, "TEXT");
    assert_eq!(columns[3].length, Some(50));
    assert_eq!(preview.plan().unwrap().tables[0].columns[0].length, Some(6));
    let connection = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(
        connection
            .query_row("SELECT count(*) FROM \"odd\"\"name\"", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        2
    );
}

#[test]
fn imports_declared_columns_and_explicit_implicit_and_composite_relationships() {
    let (_dir, path) = database(
        r#"
            CREATE TABLE "parent's table" ("part a" TEXT NOT NULL, b INTEGER NOT NULL,
                label VARCHAR(50), PRIMARY KEY ("part a", b)) WITHOUT ROWID;
            CREATE TABLE child (a TEXT, b INTEGER, raw, computed INTEGER GENERATED ALWAYS AS (b + 1) VIRTUAL,
                FOREIGN KEY (a, b) REFERENCES "parent's table");
            CREATE TABLE self_ref (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES self_ref(id));
            CREATE VIEW ignored AS SELECT * FROM child;
            "#,
    );
    let preview = infer_file(&path).unwrap();
    assert_eq!(preview.tables.len(), 3);
    let table_index = |name| preview.tables.iter().position(|t| t.name == name).unwrap();
    let parent = table_index("parent's table");
    let child = table_index("child");
    let self_ref = table_index("self_ref");
    let parent_columns = &preview.tables[parent].columns;
    assert!(parent_columns[0].primary_key);
    assert!(parent_columns[1].primary_key);
    assert_eq!(parent_columns[2].data_type, "TEXT");
    assert_eq!(parent_columns[2].length, Some(50));
    assert!(parent_columns[2].nullable);
    assert_eq!(preview.tables[child].columns[2].data_type, "BINARY");
    assert_eq!(preview.tables[child].columns[3].name, "computed");
    let links: Vec<_> = preview.links.iter().filter(|l| l.child == child).collect();
    assert_eq!(links.len(), 2);
    assert_eq!(
        (links[0].foreign_key, links[0].parent, links[0].primary_key),
        (0, parent, 0)
    );
    assert_eq!(
        (links[1].foreign_key, links[1].parent, links[1].primary_key),
        (1, parent, 1)
    );
    assert!(
        preview
            .links
            .iter()
            .any(|l| l.child == self_ref && l.parent == self_ref)
    );
    assert_eq!(preview.plan().unwrap().links.len(), 3);
}

#[test]
fn selection_and_edits_preserve_links_and_validate_names() {
    let (_dir, path) = database(
        "CREATE TABLE parent (id INTEGER PRIMARY KEY); \
             CREATE TABLE child (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES parent(id));",
    );
    let mut preview = infer_file(&path).unwrap();
    let parent = preview
        .tables
        .iter()
        .position(|t| t.name == "parent")
        .unwrap();
    let child = preview
        .tables
        .iter()
        .position(|t| t.name == "child")
        .unwrap();
    preview.tables[parent].name = "renamed".into();
    preview.tables[child].columns[1].name = "reference".into();
    let plan = preview.plan().unwrap();
    let link = &plan.links[0];
    assert_eq!(plan.tables[link.parent].name, "renamed");
    assert_eq!(
        plan.tables[link.child].columns[link.foreign_key].name,
        "reference"
    );
    preview.selected[parent] = false;
    let plan = preview.plan().unwrap();
    assert_eq!(plan.tables.len(), 1);
    assert!(plan.links.is_empty());
    preview.selected[child] = false;
    assert!(preview.plan().is_err());
    preview.selected.fill(true);
    preview.tables[parent].name = "CHILD".into();
    assert!(preview.plan().is_err());
}

#[test]
fn nonunique_and_partial_indexes_do_not_claim_referenced_uniqueness() {
    let (_dir, path) = database(
        "CREATE TABLE parent (id INTEGER PRIMARY KEY, code INTEGER);
             CREATE UNIQUE INDEX filtered ON parent(code) WHERE code IS NOT NULL;
             CREATE TABLE child (code INTEGER REFERENCES parent(code));",
    );
    let preview = infer_file(&path).unwrap();
    assert!(preview.links[0].foreign_key_group.is_none());
    let schema = crate::diagram::models::Schema::from_plan(&preview.plan().unwrap());
    assert!(
        crate::ddl::generate(
            &schema,
            crate::system(crate::diagram::models::Dbms::Sqlite),
            Default::default()
        )
        .is_err()
    );
}

#[test]
fn reports_bad_files_empty_databases_and_dangling_foreign_keys() {
    let (dir, path) = database("CREATE TABLE child (id INTEGER REFERENCES missing(id));");
    assert!(infer_file(&path).err().unwrap().contains("missing table"));
    let empty = dir.path().join("empty.db");
    drop(Connection::open(&empty).unwrap());
    assert!(infer_file(&empty).err().unwrap().contains("no user tables"));
    let missing = dir.path().join("missing.db");
    assert!(infer_file(&missing).is_err());
    assert!(!missing.exists());
    let invalid = dir.path().join("invalid.db");
    std::fs::write(&invalid, "not a database").unwrap();
    assert!(infer_file(&invalid).is_err());
    let (_dir, mismatch) = database(
        "CREATE TABLE parent (a INTEGER, b INTEGER, PRIMARY KEY (a, b)); \
             CREATE TABLE child (a INTEGER REFERENCES parent);",
    );
    assert!(
        infer_file(&mismatch)
            .err()
            .unwrap()
            .contains("does not match")
    );
}
#[test]
fn sqlite_missing_virtual_module_warns_without_discarding_other_tables() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("missing_module.sqlite");
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE ordinary (id INTEGER PRIMARY KEY);
         PRAGMA writable_schema=ON;
         INSERT INTO sqlite_schema(type, name, tbl_name, rootpage, sql)
         VALUES ('table', 'external_table', 'external_table', 0,
                 'CREATE VIRTUAL TABLE external_table USING absent_module()');
         PRAGMA writable_schema=OFF;",
        )
        .unwrap();
    drop(connection);
    let preview = infer_file(&path).unwrap();
    assert_eq!(preview.tables.len(), 1);
    assert_eq!(preview.tables[0].name, "ordinary");
    assert_eq!(preview.warnings.len(), 1);
    assert!(preview.warnings[0].contains("external_table"));
    assert!(preview.warnings[0].contains("absent_module"));
    assert!(
        preview
            .require_complete()
            .unwrap_err()
            .contains("external_table")
    );
    assert!(preview.plan().is_ok());
}

#[test]
#[ignore = "requires ER_DIAGRAMS_SQLITE_FIXTURE pointing to a real SQLite database"]
fn sqlite_external_database_import() {
    let path =
        std::env::var_os("ER_DIAGRAMS_SQLITE_FIXTURE").expect("set ER_DIAGRAMS_SQLITE_FIXTURE");
    let preview = infer_file(std::path::Path::new(&path)).unwrap();
    assert!(!preview.tables.is_empty());
    preview.plan().unwrap();
    er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        use er_diagrams::test_support::dbms::query::QueryBackend;
        let mut backend =
            er_diagrams::test_support::dbms::sqlite::query::SqliteBackend::new(path.into());
        backend.connect().unwrap();
        let result = backend.execute("SELECT AsText(Shape) FROM Fires LIMIT 1");
        assert!(!result.failed, "{}", result.message);
        assert!(result.sets[0].rows[0][0].starts_with("POINT("));
        assert!(preview.warnings.is_empty(), "{:?}", preview.warnings);
        for name in ["ElementaryGeometries", "KNN", "SpatialIndex", "Fires"] {
            assert!(
                preview.tables.iter().any(|table| table.name == name),
                "{name}"
            );
        }
    }
    eprintln!(
        "Imported {} tables and {} views; {} unavailable objects.",
        preview.tables.len(),
        preview.views.len(),
        preview.warnings.len()
    );
}

#[test]
#[ignore = "requires ER_DIAGRAMS_SQLITE_FIXTURE pointing to the Kaggle wildfire database"]
fn sqlite_external_wildfire_row_count() {
    let path =
        std::env::var_os("ER_DIAGRAMS_SQLITE_FIXTURE").expect("set ER_DIAGRAMS_SQLITE_FIXTURE");
    let mut backend =
        er_diagrams::test_support::dbms::sqlite::query::SqliteBackend::read_only(path.into());
    let count = er_diagrams::test_support::dbms::query::count_table_rows(
        &mut backend,
        crate::system(crate::diagram::models::Dbms::Sqlite),
        None,
        "Fires",
    )
    .unwrap();
    assert_eq!(count, 1_880_465);
}
