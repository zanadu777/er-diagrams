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
        assert_eq!(
            preview.database_properties.as_ref().unwrap()["collation"],
            "General, sort ID 1033, version 0",
        );
        let mut profile = er_diagrams::test_support::vault::Profile::default();
        profile.dbms = Dbms::Access;
        profile.password = "ignored-for-unprotected-file".into();
        let password_preview = registry.read_source(&source, Some(&profile)).unwrap();
        assert_eq!(password_preview.tables.len(), preview.tables.len());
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
        let script = er_diagrams::test_support::ddl::script_tables(
            &physical,
            registry.get(Dbms::Access),
            er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting::Always,
        )
        .unwrap();
        assert!(script.contains("CREATE TABLE [Parents]"), "{script}");
        assert!(script.contains("CREATE TABLE [Children]"), "{script}");
        assert!(script.contains("FOREIGN KEY"), "{script}");
        assert!(script.contains("REFERENCES [Parents]"), "{script}");
    }
}

#[test]
fn access_table_scripts_reject_edited_imported_tables() {
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("access")
        .join("sample.accdb");
    let source = registry.get(Dbms::Access).file_source(path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    let mut physical = physical_schema(&preview).unwrap();
    physical.tables[0].name.push_str("_edited");
    let error = er_diagrams::test_support::ddl::script_tables(
        &physical,
        registry.get(Dbms::Access),
        Default::default(),
    )
    .unwrap_err();
    assert!(error.contains("were edited"), "{error}");
}

#[test]
fn access_table_scripts_ignore_non_enforced_relationships() {
    use er_diagrams::test_support::{
        ddl::metadata::TableDefinition,
        diagram::{Column, Diagram},
    };

    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let mut diagram = Diagram::new();
    let parent_id = diagram.add_table();
    let child_id = diagram.add_table();
    diagram.tables[0].name = "Parent".into();
    diagram.tables[1].name = "Child".into();
    let alternate_key = Column {
        id: diagram.id(),
        name: "Alternate".into(),
        data_type: "LONG".into(),
        length: None,
        primary_key: false,
        nullable: true,
    };
    let alternate_key_id = alternate_key.id;
    diagram.tables[0].columns.push(alternate_key);
    diagram.link_tables(child_id, parent_id).unwrap();
    diagram.relationships[0].to_column = alternate_key_id;
    for (index, table) in diagram.tables.iter_mut().enumerate() {
        table.native = Some(TableDefinition {
            original_name: table.name.clone(),
            dialect: "access".into(),
            access_ddl: Some(format!("CREATE TABLE [{}] ([id] LONG);", table.name)),
            ..Default::default()
        });
        if index == 1 {
            table.columns[0].data_type = "LONG".into();
        }
    }
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.tables = diagram.tables;
    schema.relationships = diagram.relationships;
    schema.remember_database_state();

    let script = er_diagrams::test_support::ddl::script_tables(
        &schema,
        registry.get(Dbms::Access),
        Default::default(),
    )
    .unwrap();
    assert!(script.contains("CREATE TABLE [Child]"), "{script}");
    assert!(!script.contains("FOREIGN KEY"), "{script}");
}

#[test]
fn access_saved_queries_are_not_scripted_as_create_view_ddl() {
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema
        .views
        .push(er_diagrams::test_support::diagram::models::DatabaseView {
            name: "SavedQuery".into(),
            schema_name: None,
            definition: Some("SELECT [id] FROM [Parents]".into()),
            postgres_materialized: None,
            sql_server: None,
            triggers: Vec::new(),
        });

    let error = er_diagrams::test_support::ddl::object_script::generate(
        &schema,
        registry.get(Dbms::Access),
        &er_diagrams::test_support::ddl::object_script::ObjectScript::Views,
        Default::default(),
    )
    .unwrap_err();
    assert!(error.contains("not a CREATE VIEW statement"), "{error}");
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
        let mut profile = er_diagrams::test_support::vault::Profile::default();
        profile.dbms = Dbms::Access;
        profile.password = "ignored-for-unprotected-file".into();
        let mut backend = registry
            .get(Dbms::Access)
            .query_backend(&source, Some(profile))
            .unwrap();
        backend.connect().unwrap();
        let result = backend.execute("SELECT * FROM [Parents]");
        assert!(!result.failed, "{}", result.message);
        assert!(result.message.contains("Rust Access reader"));
        assert_eq!(result.sets[0].rows.len(), 1);
        let sample_column = result.sets[0].rows[0]
            .iter()
            .position(|value| value == "sample")
            .unwrap();
        let sample_column_name = &result.sets[0].columns[sample_column];
        let projected = backend.execute(&format!("SELECT [{sample_column_name}] FROM [Parents]"));
        assert!(!projected.failed, "{}", projected.message);
        assert_eq!(projected.sets[0].columns, [sample_column_name.to_string()]);
        assert_eq!(projected.sets[0].rows[0], ["sample"]);
        let missing = backend.execute("SELECT [NotAColumn] FROM [Parents]");
        assert!(missing.failed);
        assert!(missing.message.contains("does not exist"));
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
    use er_diagrams::test_support::dbms::access::native::{SimpleProjection, simple_read};
    assert_eq!(
        simple_read("select * from [odd]]name];"),
        Some((SimpleProjection::All, "odd]name".into()))
    );
    assert_eq!(
        simple_read("SELECT COUNT(*) FROM [Parents]"),
        Some((SimpleProjection::Count, "Parents".into()))
    );
    assert_eq!(
        simple_read("SELECT [Name], [Display]]Name] FROM [Parents]"),
        Some((
            SimpleProjection::Columns(vec!["Name".into(), "Display]Name".into()]),
            "Parents".into()
        ))
    );
    assert_eq!(
        simple_read("SELECT\t[Name]\nFROM\t[Parents]"),
        Some((
            SimpleProjection::Columns(vec!["Name".into()]),
            "Parents".into()
        ))
    );
    for sql in [
        "SELECT * FROM Parents",
        "SELECT * FROM [Parents] WHERE Id=1",
        "SELECT * FROM [Parents]; DROP TABLE [Parents]",
        "SELECT COUNT(*) FROM [Parents].[Children]",
        "SELECT Name FROM [Parents]",
        "SELECT [Name] AS [Label] FROM [Parents]",
        "SELECT * FROM [Parents",
        "SELECT [Name],[Label]FROM [Parents]",
    ] {
        assert_eq!(simple_read(sql), None, "{sql}");
    }
}
#[cfg(windows)]
#[test]
#[ignore = "requires Microsoft Access ODBC driver"]
fn access_imported_table_scripts_round_trip_through_access() {
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Access);
    let dir = tempfile::tempdir().unwrap();
    for extension in ["mdb", "accdb"] {
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures")
            .join("access")
            .join(format!("sample.{extension}"));
        let target = dir.path().join(format!("target.{extension}"));
        std::fs::copy(&fixture, &target).unwrap();
        let source = registry
            .read_source(&system.file_source(fixture).unwrap(), None)
            .unwrap();
        source.require_complete().unwrap();
        let schema = physical_schema(&source).unwrap();
        let script = er_diagrams::test_support::ddl::script_tables(
            &schema,
            system,
            er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting::Always,
        )
        .unwrap();

        let target_source = system.file_source(target).unwrap();
        let mut backend = system.query_backend(&target_source, None).unwrap();
        backend.connect().unwrap();
        for sql in ["DROP TABLE [Children]", "DROP TABLE [Parents]"] {
            let result = backend.execute(sql);
            assert!(!result.failed, "{sql}: {}", result.message);
        }
        let sql = script
            .lines()
            .filter(|line| !line.starts_with("--"))
            .collect::<Vec<_>>()
            .join("\n");
        for statement in sql.split(';').map(str::trim).filter(|sql| !sql.is_empty()) {
            let result = backend.execute(statement);
            assert!(!result.failed, "{statement}: {}", result.message);
        }
        backend.close();
        let recreated = registry.read_source(&target_source, None).unwrap();
        recreated.require_complete().unwrap();
        assert_eq!(
            recreated.table_definitions.len(),
            source.table_definitions.len()
        );
        for original in &source.table_definitions {
            let actual = recreated
                .table_definitions
                .iter()
                .find(|table| table.original_name == original.original_name)
                .unwrap();
            assert_eq!(actual.access_ddl, original.access_ddl);
            assert!(actual.foreign_keys == original.foreign_keys);
        }
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires Microsoft Access DAO"]
fn access_unsupported_field_properties_block_refresh_and_scripting() {
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("unsupported.accdb");
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("access")
        .join("sample.accdb");
    std::fs::copy(fixture, &path).unwrap();
    let output = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            r#"$ErrorActionPreference = 'Stop'
            $engine = New-Object -ComObject DAO.DBEngine.120
            $database = $engine.OpenDatabase($env:ACCESS_TEST_FILE)
            $field = $database.TableDefs.Item('Parents').Fields.Item('Label')
            $field.DefaultValue = '"fixture"'
            $database.Close()"#,
        ])
        .env("ACCESS_TEST_FILE", &path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let source = registry.get(Dbms::Access).file_source(path).unwrap();

    let preview = registry.read_source(&source, None).unwrap();
    assert!(
        preview.require_complete().unwrap_err().contains("DefaultValue"),
        "{:?}",
        preview.warnings
    );
    let schema = physical_schema(&preview).unwrap();
    let error = er_diagrams::test_support::ddl::script_tables(
        &schema,
        registry.get(Dbms::Access),
        Default::default(),
    )
    .unwrap_err();
    assert!(error.contains("DefaultValue"), "{error}");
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
