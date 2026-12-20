use er_diagrams::test_support::diagram::models::{Dbms, Schema};
use er_diagrams::test_support::editor::explorer::physical_schema;

fn table<'a>(schema: &'a Schema, name: &str) -> &'a er_diagrams::test_support::diagram::Table {
    schema
        .tables
        .iter()
        .find(|table| table.name == name)
        .unwrap()
}

#[test]
fn access_file_imports_mdb_and_accdb_without_a_driver() {
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    for extension in ["mdb", "accdb"] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures")
            .join("access")
            .join(format!("sample.{extension}"));
        let source = registry.get(Dbms::Access).file_source(path).unwrap();
        let preview = registry.read_source(&source, None).unwrap();
        assert!(preview.warnings.is_empty(), "{:?}", preview.warnings);
        assert_eq!(preview.tables.len(), 2);
        let parent = preview
            .tables
            .iter()
            .find(|table| table.name == "Parents")
            .unwrap();
        assert!(
            parent
                .columns
                .iter()
                .any(|column| column.name == "Id" && column.primary_key)
        );
        assert_eq!(preview.links.len(), 1);
        let physical = physical_schema(&preview).unwrap();
        let parent = table(&physical, "Parents");
        assert!(
            parent
                .native
                .as_ref()
                .unwrap()
                .indexes
                .iter()
                .any(|index| index.primary)
        );
    }
}
#[test]
fn access_native_reads_and_counts_both_formats() {
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    for extension in ["mdb", "accdb"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(format!("test.{extension}"));
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures")
            .join("access")
            .join(format!("sample.{extension}"));
        std::fs::copy(fixture, &path).unwrap();
        let source = registry
            .get(Dbms::Access)
            .file_source(path.clone())
            .unwrap();
        let mut backend = registry
            .get(Dbms::Access)
            .query_backend(&source, None)
            .unwrap();
        backend.connect().unwrap();
        let result = backend.execute("SELECT * FROM [Parents]");
        assert!(!result.failed, "{}", result.message);
        assert!(result.message.contains("Rust Access reader"));
        assert_eq!(result.sets[0].rows.len(), 1);
        assert!(result.sets[0].rows[0].iter().any(|value| value == "sample"));
        let result = backend.execute("SELECT COUNT(*) FROM [Parents]");
        assert!(!result.failed, "{}", result.message);
        assert_eq!(result.sets[0].rows[0][0], "1");
        assert_eq!(
            er_diagrams::test_support::dbms::query::count_table_rows(
                backend.as_mut(),
                registry.get(Dbms::Access),
                None,
                "Parents"
            )
            .unwrap(),
            1
        );
        let lock = path.with_extension(if extension == "mdb" { "ldb" } else { "laccdb" });
        std::fs::write(&lock, []).unwrap();
        let result = backend.execute("SELECT COUNT(*) FROM [Parents]");
        assert!(
            result.failed && result.message.contains("lock file"),
            "{}",
            result.message
        );
        backend.close();
    }
}
#[test]
fn access_native_recognizer_rejects_nontrivial_sql() {
    use er_diagrams::test_support::dbms::access::native::simple_read;
    assert_eq!(
        simple_read("select * from [odd]]name];"),
        Some((false, "odd]name".into()))
    );
    assert_eq!(
        simple_read("SELECT COUNT(*) FROM [Parents]"),
        Some((true, "Parents".into()))
    );
    for sql in [
        "SELECT * FROM Parents",
        "SELECT * FROM [Parents] WHERE Id=1",
        "SELECT * FROM [Parents]; DROP TABLE [Parents]",
        "SELECT COUNT(*) FROM [Parents].[Children]",
        "SELECT Label FROM [Parents]",
        "SELECT * FROM [Parents",
    ] {
        assert_eq!(simple_read(sql), None, "{sql}");
    }
}
#[cfg(windows)]
#[test]
#[ignore = "requires Microsoft Access ODBC driver"]
fn access_odbc_queries_and_writes_mdb_and_accdb() {
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    for extension in ["mdb", "accdb"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(format!("test.{extension}"));
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures")
            .join("access")
            .join(format!("sample.{extension}"));
        std::fs::copy(fixture, &path).unwrap();
        let source = registry.get(Dbms::Access).file_source(path).unwrap();
        let mut backend = registry
            .get(Dbms::Access)
            .query_backend(&source, None)
            .unwrap();
        backend.connect().unwrap();
        let result = backend.execute("SELECT Label FROM Parents WHERE Id = 1");
        assert!(!result.failed, "{}", result.message);
        assert_eq!(result.sets[0].rows[0][0], "sample");
        let result = backend.execute("INSERT INTO Parents (Id, Label) VALUES (2, 'added')");
        assert!(!result.failed, "{}", result.message);
        let result = backend.execute("SELECT COUNT(*) FROM Parents");
        assert!(!result.failed, "{}", result.message);
        assert_eq!(result.sets[0].rows[0][0], "2");
        let result = backend.execute("SELECT COUNT(*) FROM [Parents]");
        assert!(!result.failed, "{}", result.message);
        assert_eq!(result.sets[0].rows[0][0], "2");
        let result = backend.execute("CREATE TABLE LongValues (Payload MEMO)");
        assert!(!result.failed, "{}", result.message);
        let result = backend.execute("CREATE VIEW ParentLabels AS SELECT Id, Label FROM Parents");
        assert!(!result.failed, "{}", result.message);
        let value = format!("é{}", "x".repeat(20_000));
        let result = backend.execute(&format!(
            "INSERT INTO LongValues (Payload) VALUES ('{value}')"
        ));
        assert!(!result.failed, "{}", result.message);
        let result = backend.execute("SELECT Payload FROM LongValues");
        assert!(!result.failed, "{}", result.message);
        let value = &result.sets[0].rows[0][0];
        assert!(value.starts_with('é') && value.ends_with(" [truncated]"));
        assert!(value.len() <= er_diagrams::test_support::dbms::query::MAX_CELL_BYTES);
        backend.close();
        let preview = registry.read_source(&source, None).unwrap();
        assert!(preview.warnings.is_empty(), "{:?}", preview.warnings);
        let query = preview
            .views
            .iter()
            .find(|view| view.name == "ParentLabels")
            .unwrap();
        let definition = query.definition.as_deref().unwrap();
        assert!(
            definition.to_uppercase().contains("SELECT") && definition.contains("Parents"),
            "{definition}"
        );
        preview.require_complete().unwrap();
    }
}
