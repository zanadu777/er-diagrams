use er_diagrams::test_support::dbms::query::QueryBackend;
use er_diagrams::test_support::dbms::sqlite::{import::*, query::SqliteBackend};
use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::{Dbms, Schema};
use er_diagrams::test_support::editor::explorer::physical_schema;
use rusqlite::{Connection, OpenFlags};

const SCHEMA: &str = r#"
    CREATE TABLE parent (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        code TEXT NOT NULL COLLATE NOCASE,
        amount REAL DEFAULT 0,
        created TEXT DEFAULT (datetime('now')),
        CONSTRAINT UQ_parent_code UNIQUE (code),
        CHECK (amount >= 0)
    );
    CREATE TABLE child (
        a INTEGER NOT NULL,
        b TEXT NOT NULL,
        parent_id INTEGER,
        total INTEGER GENERATED ALWAYS AS (a * 2) STORED,
        half INTEGER AS (a / 2),
        CONSTRAINT PK_child PRIMARY KEY (b DESC, a),
        CONSTRAINT CK_child_a CHECK (a > 0),
        CONSTRAINT FK_child_parent FOREIGN KEY (parent_id) REFERENCES parent (id)
            ON DELETE CASCADE ON UPDATE SET NULL DEFERRABLE INITIALLY DEFERRED
    ) WITHOUT ROWID;
    CREATE TABLE strict_table (id INTEGER PRIMARY KEY, ref INTEGER REFERENCES parent, value ANY) STRICT;
    CREATE INDEX IX_child_parent ON child (parent_id) WHERE parent_id IS NOT NULL;
    CREATE INDEX IX_parent_lower ON parent (lower(code));
    CREATE UNIQUE INDEX IX_parent_amount ON parent (amount DESC);
    CREATE TRIGGER TR_parent_insert AFTER INSERT ON parent BEGIN SELECT 1; END;
"#;

fn database(sql: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("schema.db");
    Connection::open(&path).unwrap().execute_batch(sql).unwrap();
    (dir, path)
}

fn import(path: &std::path::Path) -> Schema {
    physical_schema(&infer_file(path).unwrap()).unwrap()
}

fn table<'a>(schema: &'a Schema, name: &str) -> &'a er_diagrams::test_support::diagram::Table {
    schema
        .tables
        .iter()
        .find(|table| table.name == name)
        .unwrap()
}

fn shape(path: &std::path::Path) -> Vec<String> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut lines = Vec::new();
    let mut tables: Vec<(String, String, i64, i64)> = connection
        .prepare("SELECT name, type, wr, strict FROM pragma_table_list WHERE schema = 'main' AND name NOT LIKE 'sqlite_%' ORDER BY name")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    tables.sort();
    for (name, kind, wr, strict) in tables {
        lines.push(format!("table {name} {kind} wr={wr} strict={strict}"));
        let query = |sql: &str| -> Vec<String> {
            let mut statement = connection.prepare(sql).unwrap();
            let count = statement.column_count();
            statement
                .query_map([&name], |row| {
                    Ok((0..count)
                        .map(|i| format!("{:?}", row.get_ref(i).unwrap()))
                        .collect::<Vec<_>>()
                        .join(","))
                })
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        lines.extend(query(
            "SELECT name, type, \"notnull\", dflt_value, pk, hidden FROM pragma_table_xinfo(?1)",
        ));
        lines.extend(query("SELECT \"unique\", origin, partial, (SELECT group_concat(name || ':' || \"desc\" || ':' || coll) FROM pragma_index_xinfo(il.name) WHERE key) FROM pragma_index_list(?1) il ORDER BY 1, 2, 3, 4"));
        lines.extend(query("SELECT id, seq, \"table\", \"from\", \"to\", on_update, on_delete, \"match\" FROM pragma_foreign_key_list(?1)"));
    }
    lines
}

#[test]
fn sqlite_query_connection_can_set_encoding_before_initialization() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("new.sqlite");
    std::fs::File::create(&path).unwrap();
    let mut backend = SqliteBackend::new(path.clone());
    backend.connect().unwrap();
    for sql in ["PRAGMA encoding = 'UTF-16be';", "CREATE TABLE example (name TEXT);"] {
        let result = backend.execute(sql);
        assert!(!result.failed, "{}", result.message);
    }
    backend.close();
    let connection = Connection::open(&path).unwrap();
    let encoding: String = connection.query_row("PRAGMA encoding", [], |row| row.get(0)).unwrap();
    assert_eq!(encoding, "UTF-16be");
}

#[test]
fn imports_native_sqlite_metadata() {
    let (_dir, path) = database(SCHEMA);
    let schema = import(&path);
    let parent = table(&schema, "parent").native.as_ref().unwrap();
    assert_eq!(
        parent.columns["id"].identity.as_deref(),
        Some("AUTOINCREMENT")
    );
    assert_eq!(parent.columns["code"].collation.as_deref(), Some("NOCASE"));
    assert_eq!(
        parent.columns["created"].default.as_ref().unwrap().1,
        "datetime('now')"
    );
    assert_eq!(parent.indexes[0].name, "PK_parent");
    assert!(parent.indexes[0].primary);
    assert!(
        parent
            .indexes
            .iter()
            .any(|index| index.name == "UQ_parent_code" && index.constraint && !index.unnamed)
    );
    let lower = parent
        .indexes
        .iter()
        .find(|index| index.name == "IX_parent_lower")
        .unwrap();
    assert!(lower.custom);
    assert_eq!(parent.checks.len(), 1);
    assert!(parent.checks[0].unnamed);
    assert_eq!(parent.checks[0].expression, "amount >= 0");
    assert_eq!(parent.triggers.len(), 1);

    let child = table(&schema, "child").native.as_ref().unwrap();
    assert_eq!(child.storage, "WITHOUT ROWID");
    assert_eq!(child.indexes[0].name, "PK_child");
    assert_eq!(
        child.indexes[0].columns,
        vec![("b".to_owned(), true), ("a".to_owned(), false)]
    );
    assert_eq!(child.columns["total"].computed.as_deref(), Some("a * 2"));
    assert!(child.columns["total"].persisted);
    assert!(!child.columns["half"].persisted);
    assert_eq!(child.checks[0].name, "CK_child_a");
    let fk = child.foreign_keys.values().next().unwrap();
    assert_eq!(
        (
            fk.name.as_str(),
            fk.delete_action.as_str(),
            fk.update_action.as_str()
        ),
        ("FK_child_parent", "CASCADE", "SET_NULL")
    );
    assert!(fk.deferrable.contains("DEFERRED"));
    let partial = child
        .indexes
        .iter()
        .find(|index| index.name == "IX_child_parent")
        .unwrap();
    assert_eq!(partial.filter.as_deref(), Some("parent_id IS NOT NULL"));

    let strict = table(&schema, "strict_table").native.as_ref().unwrap();
    assert_eq!(strict.storage, "STRICT");
    assert!(
        strict
            .foreign_keys
            .values()
            .all(|fk| fk.unnamed && fk.default_target)
    );
    assert!(
        table(&schema, "strict_table")
            .native
            .as_ref()
            .unwrap()
            .columns["id"]
            .nullable_key
    );
}
#[test]
fn table_scripts_recreate_the_same_database() {
    let (_dir, path) = database(SCHEMA);
    let schema = import(&path);
    for quoting in [IdentifierQuoting::Always, IdentifierQuoting::WhenNeeded] {
        let sql = crate::ddl::script_tables(&schema, crate::system(Dbms::Sqlite), quoting).unwrap();
        let (_copy_dir, copy) = database(&sql);
        assert_eq!(shape(&copy), shape(&path), "{sql}");
    }
}
#[test]
fn object_scripts_use_native_sqlite_statements() {
    let (_dir, path) = database(SCHEMA);
    let schema = import(&path);
    let system = crate::system(Dbms::Sqlite);
    let quoting = IdentifierQuoting::WhenNeeded;
    let parent = table(&schema, "parent").id;
    let child = table(&schema, "child").id;

    let index = generate(
        &schema,
        system,
        &ObjectScript::Index(parent, Some("IX_parent_lower".into())),
        quoting,
    )
    .unwrap();
    assert!(
        index.contains("CREATE INDEX IX_parent_lower ON parent (lower(code))"),
        "{index}"
    );
    let partial = generate(
        &schema,
        system,
        &ObjectScript::Index(child, Some("IX_child_parent".into())),
        quoting,
    )
    .unwrap();
    assert!(partial.contains("WHERE parent_id IS NOT NULL"), "{partial}");

    let trigger = generate(
        &schema,
        system,
        &ObjectScript::Triggers(Some(parent)),
        quoting,
    )
    .unwrap();
    assert!(
        trigger.contains("CREATE TRIGGER TR_parent_insert"),
        "{trigger}"
    );

    let key = generate(
        &schema,
        system,
        &ObjectScript::ForeignKey(child, "FK_child_parent".into()),
        quoting,
    )
    .unwrap();
    assert!(
        key.contains("CREATE TABLE") && key.contains("CONSTRAINT FK_child_parent"),
        "{key}"
    );
    let indexes = generate(&schema, system, &ObjectScript::Indexes(None), quoting).unwrap();
    database(&format!(
        "{}\n{indexes}",
        SCHEMA.split("CREATE INDEX").next().unwrap()
    ));
    assert!(generate(&schema, system, &ObjectScript::Sequences, quoting).is_err());
    assert!(generate(&schema, system, &ObjectScript::Procedures, quoting).is_err());
}
#[test]
fn virtual_tables_and_unparsed_tables_are_handled() {
    let (_dir, path) = database(
        "CREATE VIRTUAL TABLE docs USING fts5(title, body); CREATE TABLE plain (id INTEGER PRIMARY KEY, name TEXT);",
    );
    let schema = import(&path);
    let docs = table(&schema, "docs").native.as_ref().unwrap();
    assert!(docs.definition.as_deref().unwrap().contains("fts5"));
    let sql = crate::ddl::script_tables(
        &schema,
        crate::system(Dbms::Sqlite),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        sql.contains("CREATE VIRTUAL TABLE docs USING fts5(title, body)"),
        "{sql}"
    );
    database(&sql);
}
#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
fn bundled_spatialite_queries_virtual_tables_and_blocks_arbitrary_extensions() {
    let (_dir, path) = database("CREATE TABLE example (id INTEGER PRIMARY KEY);");
    let mut backend = SqliteBackend::new(path);
    backend.connect().unwrap();
    let result = backend
        .execute("SELECT spatialite_version(), HasRtTopo(), AsText(MakePoint(-120, 40, 4269));");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows[0], ["5.1.0", "0", "POINT(-120 40)"]);
    let result = backend.execute("SELECT InitSpatialMetaData(1);");
    assert!(!result.failed, "{}", result.message);
    let result = backend.execute("SELECT AsText(Transform(MakePoint(-120, 40, 4326), 3857));");
    assert!(!result.failed, "{}", result.message);
    assert!(result.sets[0].rows[0][0].starts_with("POINT("));
    let failed = backend.execute("SELECT load_extension('untrusted');");
    assert!(failed.failed);
}
#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
fn bundled_spatialite_concurrent_connection_lifecycles() {
    let (_dir, path) = database("CREATE TABLE example (id INTEGER PRIMARY KEY);");
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
    std::thread::scope(|scope| {
        for _ in 0..8 {
            let barrier = barrier.clone();
            let path = &path;
            scope.spawn(move || {
                barrier.wait();
                for _ in 0..10 {
                    let mut backend = SqliteBackend::new(path.clone());
                    backend.connect().unwrap();
                    let result = backend.execute(
                        "SELECT spatialite_version(), AsText(MakePoint(-120, 40, 4269)), \
                         AsText(Centroid(Buffer(MakePoint(0, 0), 1)));",
                    );
                    assert!(!result.failed, "{}", result.message);
                    assert_eq!(result.sets[0].rows[0][0], "5.1.0");
                    assert_eq!(result.sets[0].rows[0][1], "POINT(-120 40)");
                    assert!(result.sets[0].rows[0][2].starts_with("POINT("));
                    assert!(infer_file(path).unwrap().warnings.is_empty());
                    backend.close();
                }
            });
        }
    });
}
#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
fn bundled_spatialite_connection_can_move_between_threads() {
    let (_dir, path) = database("CREATE TABLE example (id INTEGER PRIMARY KEY);");
    let mut backend = SqliteBackend::new(path);
    backend.connect().unwrap();
    let result = backend.execute("SELECT InitSpatialMetaData(1);");
    assert!(!result.failed, "{}", result.message);
    let mut backend = std::thread::spawn(move || {
        let result = backend.execute("SELECT AsText(Transform(MakePoint(-120, 40, 4326), 3857));");
        assert!(!result.failed, "{}", result.message);
        assert!(result.sets[0].rows[0][0].starts_with("POINT("));
        backend
    })
    .join()
    .unwrap();
    let result = backend.execute("SELECT AsText(MakePoint(1, 2));");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows[0][0], "POINT(1 2)");
}
#[test]
fn spatial_table_scripts_refuse_to_omit_geometry_registration() {
    let (_dir, path) = database(
        "CREATE TABLE geometry_columns (f_table_name TEXT, f_geometry_column TEXT, srid INTEGER);
         CREATE TABLE locations (id INTEGER PRIMARY KEY, shape POINT);
         INSERT INTO geometry_columns VALUES ('locations', 'shape', 4326);",
    );
    let schema = import(&path);
    let locations = table(&schema, "locations");
    let message = crate::system(Dbms::Sqlite)
        .script_tables(&schema, Some(locations.id), IdentifierQuoting::WhenNeeded)
        .unwrap_err();
    assert!(message.contains("geometry registration"), "{message}");
}
#[test]
fn query_backend_runs_statements_against_the_file() {
    let (_dir, path) =
        database("CREATE TABLE item (id INTEGER PRIMARY KEY, name TEXT, data BLOB);");
    let mut backend = SqliteBackend::new(path.clone());
    backend.connect().unwrap();
    let result =
        backend.execute("INSERT INTO item (name, data) VALUES ('a', x'0aff'), (NULL, NULL);");
    assert!(!result.failed, "{}", result.message);
    assert!(
        result.message.contains("(2 rows affected)"),
        "{}",
        result.message
    );
    assert_eq!(result.transaction_open, Some(false));

    let result = backend.execute("BEGIN; UPDATE item SET name = 'b' WHERE id = 1; SELECT id, name, data FROM item ORDER BY id;");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.transaction_open, Some(true));
    assert_eq!(result.sets.len(), 1);
    assert_eq!(result.sets[0].columns, ["id", "name", "data"]);
    assert_eq!(
        result.sets[0].rows,
        [vec!["1", "b", "0x0AFF"], vec!["2", "NULL", "NULL"]]
    );
    assert!(!backend.execute("ROLLBACK;").failed);

    let failed = backend.execute("SELECT * FROM missing;");
    assert!(failed.failed);
    let mut missing = SqliteBackend::new(path.with_file_name("missing.db"));
    assert!(missing.connect().is_err());
    assert!(!path.with_file_name("missing.db").exists());
}
#[test]
fn row_count_handles_quoted_sqlite_table_names_and_empty_tables() {
    use er_diagrams::test_support::dbms::query::count_table_rows;
    let (_dir, path) = database(
        "CREATE TABLE \"odd.name\"\"table\" (value INTEGER);
         INSERT INTO \"odd.name\"\"table\" VALUES (1), (2), (3);
         CREATE TABLE empty (value INTEGER);",
    );
    let mut backend = SqliteBackend::read_only(path);
    let dialect = crate::system(Dbms::Sqlite);
    assert_eq!(
        count_table_rows(&mut backend, dialect, None, "odd.name\"table").unwrap(),
        3
    );
    assert_eq!(count_table_rows(&mut backend, dialect, None, "empty").unwrap(), 0);
    assert!(count_table_rows(&mut backend, dialect, None, "missing").is_err());
}
#[test]
fn sqlite_family_single_statement_guard_handles_native_syntax() {
    use er_diagrams::test_support::dbms::query::is_single_sqlite_statement as single;
    for sql in [
        "FUTURE SYNTAX",
        "FUTURE 'quoted; value'; -- comment ;\n",
        "FUTURE \"quoted;name\" /* comment ; */;",
        "FUTURE [quoted;name] `quoted;name`",
        "FUTURE 'escaped '' ; value'; /* trailing */",
        "SELECT 1",
    ] {
        assert!(single(sql), "{sql:?}");
    }
    for sql in [
        "",
        "  /* comment */ ;",
        "FUTURE syntax; DELETE FROM parent",
        "FUTURE 'semicolon;inside'; /* comment */ DELETE FROM parent",
        "FUTURE syntax; -- comment\n DELETE FROM parent",
        "FUTURE 'unterminated",
        "FUTURE /* unterminated",
        "FUTURE syntax\0; DELETE FROM parent",
        "SELECT 1; DELETE FROM parent",
    ] {
        assert!(!single(sql), "{sql:?}");
    }
}
