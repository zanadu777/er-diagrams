use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::diagram::models::Dbms;
use er_diagrams::test_support::editor::explorer::physical_schema;

#[test]
fn verification_preserves_sql_literals_and_quoted_identifiers() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::{
        create_and_verify, verify_schema_for_test,
    };

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("expressions.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TABLE example (
            \"a  b\" VARCHAR DEFAULT 'x  y',
            derived VARCHAR GENERATED ALWAYS AS (\"a  b\" || 'g  h'),
            CHECK (\"a  b\" <> 'c  d')
         );
         CREATE INDEX idx ON example ((\"a  b\" || 'i  j'));
         CREATE VIEW example_view AS SELECT 'v  w' AS label FROM example;",
    )
    .unwrap();
    drop(db);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let mut preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    let target = dir.path().join("expressions-target.duckdb");
    create_and_verify(&target, &schema, IdentifierQuoting::WhenNeeded).unwrap();
    verify_schema_for_test(&schema, &preview).unwrap();
    preview.tables[0].columns.swap(0, 1);
    preview.native_types[0].swap(0, 1);
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("column order")
    );
    preview.tables[0].columns.swap(0, 1);
    preview.native_types[0].swap(0, 1);

    let default = preview.table_definitions[0]
        .columns
        .get_mut("a  b")
        .unwrap()
        .default
        .as_mut()
        .unwrap();
    let original = default.1.clone();
    default.1 = original.replace("x  y", "x y");
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("column metadata")
    );
    preview.table_definitions[0]
        .columns
        .get_mut("a  b")
        .unwrap()
        .default
        .as_mut()
        .unwrap()
        .1 = format!("  {original}  ");
    verify_schema_for_test(&schema, &preview).unwrap();
    preview.table_definitions[0]
        .columns
        .get_mut("a  b")
        .unwrap()
        .default
        .as_mut()
        .unwrap()
        .1 = "'unterminated".into();
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("tokenize")
    );
    preview.table_definitions[0]
        .columns
        .get_mut("a  b")
        .unwrap()
        .default
        .as_mut()
        .unwrap()
        .1 = original;

    let generated = preview.table_definitions[0]
        .columns
        .get_mut("derived")
        .unwrap()
        .computed
        .as_mut()
        .unwrap();
    let original = generated.clone();
    *generated = original.replace("g  h", "g h");
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("column metadata")
    );
    *preview.table_definitions[0]
        .columns
        .get_mut("derived")
        .unwrap()
        .computed
        .as_mut()
        .unwrap() = original;

    let check = &mut preview.table_definitions[0].checks[0].expression;
    let original = check.clone();
    *check = original.replace("c  d", "c d");
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("CHECK")
    );
    preview.table_definitions[0].checks[0].expression = original.replace("a  b", "a b");
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("CHECK")
    );
    preview.table_definitions[0].checks[0].expression = original;

    let index = preview.table_definitions[0]
        .indexes
        .iter_mut()
        .find(|index| index.custom)
        .unwrap();
    let original = index.definition.clone().unwrap();
    index.definition = Some(original.replace("i  j", "i j"));
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("indexes")
    );
    preview.table_definitions[0]
        .indexes
        .iter_mut()
        .find(|index| index.custom)
        .unwrap()
        .definition = Some(original);

    let original = preview.views[0].definition.clone().unwrap();
    preview.views[0].definition = Some(original.replace("v  w", "v w"));
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("views")
    );
    preview.views[0].definition = Some(format!("\n{original}  "));
    verify_schema_for_test(&schema, &preview).unwrap();

    let mut synthetic = schema.clone();
    let source_default = &mut synthetic.tables[0]
        .native
        .as_mut()
        .unwrap()
        .columns
        .get_mut("a  b")
        .unwrap()
        .default
        .as_mut()
        .unwrap()
        .1;
    *source_default = "$tag$a  b$tag$".into();
    let target_default = &mut preview.table_definitions[0]
        .columns
        .get_mut("a  b")
        .unwrap()
        .default
        .as_mut()
        .unwrap()
        .1;
    *target_default = "  $tag$a  b$tag$ /* formatting */ ".into();
    verify_schema_for_test(&synthetic, &preview).unwrap();
    preview.table_definitions[0]
        .columns
        .get_mut("a  b")
        .unwrap()
        .default
        .as_mut()
        .unwrap()
        .1 = "$tag$a b$tag$".into();
    assert!(
        verify_schema_for_test(&synthetic, &preview)
            .unwrap_err()
            .contains("column metadata")
    );
}

#[test]
fn constant_macros_round_trip_and_reject_unsafe_edits() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::{
        create_and_verify, verify_schema_for_test,
    };
    use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("constant-macros.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE SCHEMA app;
         CREATE MACRO app.answer() AS 42;
         CREATE MACRO app.label() AS 'a; ''b''';
         CREATE MACRO app.arithmetic() AS (1 + 2) * 5;
         CREATE MACRO app.truth() AS NOT (1 > 2) AND (2 + 2 = 4);
         CREATE MACRO app.joined() AS 'one' || 'two';
         CREATE TABLE app.items (id INTEGER DEFAULT app.answer());",
    )
    .unwrap();
    drop(db);

    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let mut preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    assert_eq!(preview.functions.len(), 5);
    let schema = physical_schema(&preview).unwrap();
    let selected = generate(
        &schema,
        system,
        &ObjectScript::Function("app.answer".into()),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(selected.contains("CREATE MACRO \"app\".\"answer\"() AS 42;"));
    let target = dir.path().join("constant-macros-target.duckdb");
    create_and_verify(&target, &schema, IdentifierQuoting::WhenNeeded).unwrap();
    let recreated = duckdb::Connection::open(&target).unwrap();
    assert_eq!(
        recreated
            .query_row("SELECT app.answer()", [], |row| row.get::<_, i32>(0))
            .unwrap(),
        42
    );
    assert_eq!(
        recreated
            .query_row("SELECT app.label()", [], |row| row.get::<_, String>(0))
            .unwrap(),
        "a; 'b'"
    );
    assert_eq!(
        recreated
            .query_row("SELECT app.arithmetic()", [], |row| row.get::<_, i32>(0))
            .unwrap(),
        15
    );
    assert!(
        recreated
            .query_row("SELECT app.truth()", [], |row| row.get::<_, bool>(0))
            .unwrap()
    );
    assert_eq!(
        recreated
            .query_row("SELECT app.joined()", [], |row| row.get::<_, String>(0))
            .unwrap(),
        "onetwo"
    );
    drop(recreated);

    let answer = preview
        .functions
        .iter_mut()
        .find(|f| f.name == "answer")
        .unwrap();
    answer.sql = answer.sql.as_ref().map(|sql| sql.replace("42", "43"));
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("different functions or macros")
    );

    for sql in [
        "CREATE MACRO \"app\".\"answer\"() AS 42; DROP TABLE app.items;",
        "CREATE MACRO \"app\".\"answer\"() AS 1 + random();",
        "CREATE MACRO \"app\".\"answer\"() AS 1 + /* comment */ 2;",
    ] {
        let mut edited = schema.clone();
        edited.functions.iter_mut().find(|f| f.name == "answer").unwrap().sql =
            Some(sql.into());
        edited.remember_database_state();
        assert!(
            generate(
                &edited,
                system,
                &ObjectScript::Functions,
                IdentifierQuoting::Always
            )
            .is_err(),
            "{sql}"
        );
    }
    let mut edited = schema;
    edited.tables[0].name.push_str("_renamed");
    assert!(
        generate(
            &edited,
            system,
            &ObjectScript::Functions,
            IdentifierQuoting::Always
        )
        .is_err()
    );
}

#[test]
fn constant_macro_casts_round_trip_without_user_type_dependencies() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::create_and_verify;
    use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cast-macros.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TABLE items (id INTEGER);
         CREATE MACRO int_value() AS CAST('41' AS INTEGER) + 1;
         CREATE MACRO decimal_value() AS CAST('12.34' AS DECIMAL(8, 2));
         CREATE MACRO date_value() AS CAST('2024-01-02' AS DATE);
         CREATE MACRO safe_value() AS TRY_CAST('invalid' AS INTEGER);",
    )
    .unwrap();
    drop(db);

    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    let target = dir.path().join("cast-macros-target.duckdb");
    create_and_verify(&target, &schema, IdentifierQuoting::WhenNeeded).unwrap();
    let recreated = duckdb::Connection::open(target).unwrap();
    let result: (i32, String, String, Option<i32>) = recreated
        .query_row(
            "SELECT int_value(), CAST(decimal_value() AS VARCHAR), CAST(date_value() AS VARCHAR), safe_value()",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(result, (42, "12.34".into(), "2024-01-02".into(), None));
    drop(recreated);

    for sql in [
        "CREATE MACRO \"main\".\"int_value\"() AS CAST(1 AS my_type);",
        "CREATE MACRO \"main\".\"int_value\"() AS CAST(random() AS INTEGER);",
    ] {
        let mut edited = schema.clone();
        edited
            .functions
            .iter_mut()
            .find(|f| f.name == "int_value")
            .unwrap()
            .sql = Some(sql.into());
        edited.remember_database_state();
        assert!(
            generate(
                &edited,
                system,
                &ObjectScript::Functions,
                IdentifierQuoting::Always
            )
            .is_err()
        );
    }

    let dependent_path = dir.path().join("dependent-macro.duckdb");
    let db = duckdb::Connection::open(&dependent_path).unwrap();
    db.execute_batch(
        "CREATE TYPE my_type AS ENUM ('a', 'b');
         CREATE TABLE items (id INTEGER);
         CREATE MACRO depends_on_type() AS CAST('a' AS my_type);",
    )
    .unwrap();
    drop(db);
    let preview = registry
        .read_source(&system.file_source(dependent_path).unwrap(), None)
        .unwrap();
    assert!(preview.require_complete().is_err());
    assert!(preview.functions[0].sql.is_none());
}

#[test]
fn nonliteral_defaulted_and_overloaded_macros_remain_incomplete() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nonliteral-macro.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TABLE items (id INTEGER);
         CREATE MACRO current_time_value() AS now();
         CREATE MACRO computed_random() AS 1 + random();
         CREATE MACRO defaulted(x := 3) AS 7;
         CREATE MACRO overloaded () AS 1, (x) AS x;
         CREATE MACRO table_value() AS TABLE SELECT 1 AS x;",
    )
    .unwrap();
    drop(db);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    assert!(preview.require_complete().is_err());
    assert_eq!(preview.functions.len(), 5);
    assert!(
        preview
            .functions
            .iter()
            .all(|function| function.sql.is_none())
    );
}

#[test]
fn persistent_macros_are_visible_and_block_incomplete_round_trips() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::{
        create_and_verify, verify_schema_for_test,
    };
    use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("macro-source.duckdb");
    let c = duckdb::Connection::open(&path).unwrap();
    c.execute_batch(
        "CREATE SCHEMA app;
         CREATE TABLE app.items (id INTEGER);
         CREATE MACRO app.inc(x, n := 2) AS x+n;
         CREATE MACRO app.rows(n) AS TABLE SELECT range AS x FROM range(n);
         CREATE TEMP MACRO temp_only(x) AS x;",
    )
    .unwrap();
    drop(c);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let mut preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    assert_eq!(preview.functions.len(), 2);
    assert_eq!(preview.warnings.len(), 2);
    assert!(
        preview
            .require_complete()
            .unwrap_err()
            .contains("parameter defaults")
    );
    let scalar = preview.functions.iter().find(|f| f.name == "inc").unwrap();
    assert_eq!(scalar.schema, "app");
    assert_eq!(scalar.kind_label(), "scalar macro");
    assert!(scalar.sql.is_none());
    assert!(!scalar.unsupported.is_empty());
    assert_eq!(
        preview
            .functions
            .iter()
            .find(|f| f.name == "rows")
            .unwrap()
            .kind_label(),
        "table macro"
    );
    let schema = physical_schema(&preview).unwrap();
    let saved: er_diagrams::test_support::diagram::models::Schema =
        serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert_eq!(saved.functions.len(), 2);
    let error =
        er_diagrams::test_support::ddl::generate(&saved, system, IdentifierQuoting::WhenNeeded)
            .unwrap_err();
    assert!(error.contains("macro"), "{error}");
    assert!(
        generate(
            &saved,
            system,
            &ObjectScript::Function("app.inc".into()),
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("macros")
    );
    assert!(
        generate(
            &saved,
            system,
            &ObjectScript::Functions,
            IdentifierQuoting::Always
        )
        .is_err()
    );
    assert!(
        er_diagrams::test_support::ddl::script_tables(
            &saved,
            system,
            IdentifierQuoting::WhenNeeded
        )
        .is_ok()
    );
    let target = dir.path().join("macro-target.duckdb");
    assert!(create_and_verify(&target, &saved, IdentifierQuoting::WhenNeeded).is_err());
    assert!(!target.exists());
    let mut without = saved.clone();
    without.functions.clear();
    assert!(
        verify_schema_for_test(&without, &preview)
            .unwrap_err()
            .contains("functions or macros")
    );
    preview.functions.clear();
    assert!(
        verify_schema_for_test(&saved, &preview)
            .unwrap_err()
            .contains("functions or macros")
    );
}

#[test]
fn enum_types_and_enum_columns_round_trip() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::{
        create_and_verify, verify_schema_for_test,
    };
    use er_diagrams::test_support::ddl::{
        metadata::CatalogKind,
        object_script::{ObjectScript, generate},
    };

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("enums.duckdb");
    let c = duckdb::Connection::open(&path).unwrap();
    c.execute_batch(
        "CREATE SCHEMA app;
        CREATE TYPE app.mood AS ENUM ('ready', 'it''s ok', '', 'A B');
        CREATE TYPE main.unused AS ENUM ('one', 'two');
        CREATE TABLE app.item (state app.mood, states app.mood[]);
        ",
    )
    .unwrap();
    drop(c);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let mut preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    assert_eq!(preview.catalog.enum_types.len(), 2);
    assert_eq!(
        preview.catalog.enum_types[0].labels,
        vec!["ready", "it's ok", "", "A B"]
    );
    let schema = physical_schema(&preview).unwrap();
    let sql =
        er_diagrams::test_support::ddl::generate(&schema, system, IdentifierQuoting::WhenNeeded)
            .unwrap();
    assert!(
        sql.contains("CREATE TYPE app.mood AS ENUM ('ready', 'it''s ok', '', 'A B');"),
        "{sql}"
    );
    assert!(sql.find("CREATE TYPE app.mood").unwrap() < sql.find("CREATE TABLE app.item").unwrap());
    let all = generate(
        &schema,
        system,
        &ObjectScript::Catalog(CatalogKind::EnumType, None),
        IdentifierQuoting::Always,
    )
    .unwrap();
    let single = generate(
        &schema,
        system,
        &ObjectScript::Catalog(CatalogKind::EnumType, Some("app.mood".into())),
        IdentifierQuoting::Always,
    )
    .unwrap();
    assert_eq!(single.matches("CREATE TYPE").count(), 1);
    let target_conn = duckdb::Connection::open_in_memory().unwrap();
    target_conn.execute_batch("CREATE SCHEMA app").unwrap();
    target_conn.execute_batch(&all).unwrap();
    let target = dir.path().join("enums-target.duckdb");
    create_and_verify(&target, &schema, IdentifierQuoting::WhenNeeded).unwrap();
    let replay = registry
        .read_source(&system.file_source(target).unwrap(), None)
        .unwrap();
    verify_schema_for_test(&schema, &replay).unwrap();
    let original_type = preview.native_types[0][0].clone();
    preview.native_types[0][0] = original_type.replace("ready", "READY");
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("type or key")
    );
    preview.native_types[0][0] = original_type.replace("A B", "A  B");
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("type or key")
    );
    preview.native_types[0][0] = original_type;
    preview.catalog.enum_types[0].labels.swap(0, 1);
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("enum types")
    );
    let mut invalid = schema.clone();
    invalid.catalog.enum_types[0].labels.push("ready".into());
    assert!(
        er_diagrams::test_support::ddl::generate(&invalid, system, IdentifierQuoting::WhenNeeded)
            .unwrap_err()
            .contains("duplicate labels")
    );
    assert!(
        generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::EnumType, Some("app.missing".into())),
            IdentifierQuoting::Always
        )
        .is_err()
    );
}

#[test]
fn map_aliases_round_trip_with_nested_types() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::{
        create_and_verify, verify_schema_for_test,
    };
    use er_diagrams::test_support::ddl::{
        metadata::CatalogKind,
        object_script::{ObjectScript, generate},
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("maps.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE SCHEMA app;
         CREATE TYPE app.lookup AS MAP(VARCHAR, INTEGER);
         CREATE TYPE app.nested AS MAP(INTEGER, STRUCT(\"a,b\" VARCHAR, \"a\"\"b\" MAP(VARCHAR, DECIMAL(8,2)[])));
         CREATE TYPE app.rec AS STRUCT(\"MAP(x)\" MAP(VARCHAR, UNION(i INTEGER, s VARCHAR)), maps MAP(INTEGER, VARCHAR)[]);
         CREATE TYPE app.choice AS UNION(a MAP(VARCHAR, STRUCT(x INTEGER)), b INTEGER[]);
         CREATE TYPE app.complex_keys AS MAP(STRUCT(x INTEGER, \"a,b\" VARCHAR), MAP(INTEGER, VARCHAR));
         CREATE TYPE app.map_list AS app.lookup[];
         CREATE TABLE app.items (lookup app.lookup, nested app.nested, rec app.rec, choice app.choice, maps app.map_list);",
    )
    .unwrap();
    drop(db);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let mut preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    let selected = generate(
        &schema,
        system,
        &ObjectScript::Catalog(CatalogKind::DataType, Some("app.nested".into())),
        IdentifierQuoting::Always,
    )
    .unwrap();
    let db = duckdb::Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE SCHEMA app").unwrap();
    db.execute_batch(&selected).unwrap();
    let target = dir.path().join("maps-target.duckdb");
    create_and_verify(&target, &schema, IdentifierQuoting::WhenNeeded).unwrap();
    let replay = registry
        .read_source(&system.file_source(target).unwrap(), None)
        .unwrap();
    verify_schema_for_test(&schema, &replay).unwrap();
    let item = preview
        .catalog
        .data_types
        .iter_mut()
        .find(|item| item.name == "nested")
        .unwrap();
    let original = item.base_type.clone();
    for changed in [
        original.replace("DECIMAL(8,2)", "DECIMAL(9,2)"),
        original.replace("MAP(INTEGER,", "MAP(BIGINT,"),
        original.replace("a,b", "a, b"),
    ] {
        assert_ne!(changed, original);
        preview
            .catalog
            .data_types
            .iter_mut()
            .find(|item| item.name == "nested")
            .unwrap()
            .base_type = changed;
        assert!(
            verify_schema_for_test(&schema, &preview)
                .unwrap_err()
                .contains("different user-defined types")
        );
    }
    let mut invalid = schema.clone();
    for base in [
        "MAP(VARCHAR, INTEGER); DROP TABLE app.items",
        "MAP(VARCHAR, INTEGER) -- comment",
        "MAP(VARCHAR, INTEGER) /* comment */",
        "MAP(VARCHAR, INTEGER)) AS SELECT 1",
        "MAP(VARCHAR)",
        "MAP(, INTEGER)",
        "MAP(VARCHAR, )",
        "MAP(VARCHAR, INTEGER, VARCHAR)",
        "MAP(VARCHAR, UNKNOWN_TYPE)",
        "MAP(VARCHAR, INTEGER[0])",
        "MAP(VARCHAR, STRUCT(x INTEGER, X VARCHAR))",
        "MAP(VARCHAR, UNION(x INTEGER DEFAULT 1))",
        "STRUCT(x MAP(VARCHAR, INTEGER)) AS SELECT 1",
        "STRUCT(\"unclosed MAP(VARCHAR, INTEGER))",
    ] {
        invalid.catalog.data_types[0].base_type = base.into();
        let err = er_diagrams::test_support::ddl::generate(
            &invalid,
            system,
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap_err();
        assert!(err.contains("unsupported"), "{base}: {err}");
    }
    let nested = (0..32).fold("INTEGER".to_string(), |inner, i| match i % 3 {
        0 => format!("MAP(VARCHAR, {inner})"),
        1 => format!("STRUCT(x {inner})"),
        _ => format!("UNION(x {inner})"),
    });
    invalid.catalog.data_types[0].base_type = nested.clone();
    let name = &invalid.catalog.data_types[0];
    let script = generate(
        &invalid,
        system,
        &ObjectScript::Catalog(
            CatalogKind::DataType,
            Some(format!("{}.{}", name.schema, name.name)),
        ),
        IdentifierQuoting::Always,
    )
    .unwrap();
    db.execute_batch(&script).unwrap();
    invalid.catalog.data_types[0].base_type = format!("MAP(VARCHAR, {nested})");
    let err =
        er_diagrams::test_support::ddl::generate(&invalid, system, IdentifierQuoting::WhenNeeded)
            .unwrap_err();
    assert!(err.contains("unsupported"), "{err}");
}

#[test]
fn map_only_models_create_their_schema() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("map-only.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch("CREATE SCHEMA app; CREATE TYPE app.lookup AS MAP(VARCHAR, INTEGER);")
        .unwrap();
    drop(db);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    let target = dir.path().join("map-only-target.duckdb");
    er_diagrams::test_support::dbms::duckdb::round_trip::create_and_verify(
        &target,
        &schema,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
}

#[test]
fn union_aliases_round_trip_with_nested_types() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::{
        create_and_verify, verify_schema_for_test,
    };
    use er_diagrams::test_support::ddl::{
        metadata::CatalogKind,
        object_script::{ObjectScript, generate},
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("unions.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE SCHEMA app;
         CREATE TYPE app.choice AS UNION(i INTEGER, s VARCHAR);
         CREATE TYPE app.nested AS UNION(number INTEGER, \"a b\" STRUCT(tags VARCHAR[], amount DECIMAL(8,2)));
         CREATE TYPE app.records AS STRUCT(value UNION(i INTEGER, s VARCHAR), variants UNION(i INTEGER, s VARCHAR)[]);
         CREATE TYPE app.recursive AS UNION(inner_choice UNION(i INTEGER, s VARCHAR), other INTEGER);
         CREATE TYPE app.choice_list AS app.choice[];
         CREATE TABLE app.items (choice app.choice, nested app.nested, records app.records, choices app.choice_list);",
    )
    .unwrap();
    drop(db);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let mut preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    let nested = schema
        .catalog
        .data_types
        .iter()
        .find(|item| item.name == "nested")
        .unwrap();
    assert!(nested.base_type.contains("UNION("), "{}", nested.base_type);
    let selected = generate(
        &schema,
        system,
        &ObjectScript::Catalog(CatalogKind::DataType, Some("app.nested".into())),
        IdentifierQuoting::Always,
    )
    .unwrap();
    let db = duckdb::Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE SCHEMA app").unwrap();
    db.execute_batch(&selected).unwrap();
    let target = dir.path().join("unions-target.duckdb");
    create_and_verify(&target, &schema, IdentifierQuoting::WhenNeeded).unwrap();
    let replay = registry
        .read_source(&system.file_source(target).unwrap(), None)
        .unwrap();
    verify_schema_for_test(&schema, &replay).unwrap();
    let item = preview
        .catalog
        .data_types
        .iter_mut()
        .find(|item| item.name == "nested")
        .unwrap();
    let original = item.base_type.clone();
    for changed in [
        original.replace("DECIMAL(8,2)", "DECIMAL(9,2)"),
        original.replace(
            "number INTEGER, \"a b\" STRUCT(tags VARCHAR[], amount DECIMAL(8,2))",
            "\"a b\" STRUCT(tags VARCHAR[], amount DECIMAL(8,2)), number INTEGER",
        ),
    ] {
        assert_ne!(changed, original);
        preview
            .catalog
            .data_types
            .iter_mut()
            .find(|item| item.name == "nested")
            .unwrap()
            .base_type = changed;
        assert!(
            verify_schema_for_test(&schema, &preview)
                .unwrap_err()
                .contains("different user-defined types")
        );
    }
    let mut invalid = schema.clone();
    for base in [
        "UNION(i INTEGER); DROP TABLE app.items",
        "UNION(i INTEGER) -- comment",
        "UNION(i INTEGER, I VARCHAR)",
        "UNION(\"\" INTEGER)",
        "UNION(i INTEGER DEFAULT 1)",
        "UNION(i UNKNOWN_TYPE)",
        "UNION(i INTEGER[0])",
        "UNION(i STRUCT(x INTEGER, X VARCHAR))",
        "UNION(i MAP(VARCHAR, UNKNOWN_TYPE))",
    ] {
        invalid.catalog.data_types[0].base_type = base.into();
        let err = er_diagrams::test_support::ddl::generate(
            &invalid,
            system,
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap_err();
        assert!(err.contains("unsupported"), "{base}: {err}");
    }
    let nested = (0..32).fold("INTEGER".to_string(), |inner, _| {
        format!("UNION(value {inner})")
    });
    invalid.catalog.data_types[0].base_type = nested.clone();
    let name = &invalid.catalog.data_types[0];
    let script = generate(
        &invalid,
        system,
        &ObjectScript::Catalog(
            CatalogKind::DataType,
            Some(format!("{}.{}", name.schema, name.name)),
        ),
        IdentifierQuoting::Always,
    )
    .unwrap();
    let db = duckdb::Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE SCHEMA app").unwrap();
    db.execute_batch(&script).unwrap();
    invalid.catalog.data_types[0].base_type = format!("UNION(value {nested})");
    let err =
        er_diagrams::test_support::ddl::generate(&invalid, system, IdentifierQuoting::WhenNeeded)
            .unwrap_err();
    assert!(err.contains("unsupported"), "{err}");
}

#[test]
fn union_only_models_create_their_schema() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("union-only.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch("CREATE SCHEMA app; CREATE TYPE app.choice AS UNION(i INTEGER, s VARCHAR);")
        .unwrap();
    drop(db);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    let target = dir.path().join("union-only-target.duckdb");
    er_diagrams::test_support::dbms::duckdb::round_trip::create_and_verify(
        &target,
        &schema,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
}

#[test]
fn nested_struct_aliases_preserve_fields_and_round_trip() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::{
        create_and_verify, verify_schema_for_test,
    };
    use er_diagrams::test_support::ddl::{
        metadata::CatalogKind,
        object_script::{ObjectScript, generate},
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("structs.duckdb");
    let c = duckdb::Connection::open(&path).unwrap();
    c.execute_batch(
        "CREATE SCHEMA app;
         CREATE TYPE app.inner_type AS STRUCT(x INTEGER, \"A  B\" VARCHAR, \"-- field /*\" BOOLEAN);
         CREATE TYPE app.record AS STRUCT(\"a b\" INTEGER, \"a\"\"b\" VARCHAR, nested app.inner_type[], amounts DECIMAL(8,2)[3], \"Order\" BOOLEAN);
         CREATE TYPE app.records AS app.record[];
         CREATE TABLE app.items (value app.record, values app.records);",
    ).unwrap();
    drop(c);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let mut preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    let record = schema
        .catalog
        .data_types
        .iter()
        .find(|item| item.name == "record")
        .unwrap();
    assert!(
        record.base_type.contains("\"a\"\"b\" VARCHAR"),
        "{}",
        record.base_type
    );
    assert!(
        record
            .base_type
            .contains("STRUCT(x INTEGER, \"A  B\" VARCHAR, \"-- field /*\" BOOLEAN)[]"),
        "{}",
        record.base_type
    );
    let selected = generate(
        &schema,
        system,
        &ObjectScript::Catalog(CatalogKind::DataType, Some("app.record".into())),
        IdentifierQuoting::Always,
    )
    .unwrap();
    let db = duckdb::Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE SCHEMA app").unwrap();
    db.execute_batch(&selected).unwrap();
    let target = dir.path().join("structs-target.duckdb");
    create_and_verify(&target, &schema, IdentifierQuoting::WhenNeeded).unwrap();
    let replay = registry
        .read_source(&system.file_source(target).unwrap(), None)
        .unwrap();
    verify_schema_for_test(&schema, &replay).unwrap();
    let item = preview
        .catalog
        .data_types
        .iter_mut()
        .find(|item| item.name == "record")
        .unwrap();
    let original = item.base_type.clone();
    for changed in [
        original.replace("A  B", "A B"),
        original.replace("\"a b\" INTEGER", "\"a b\" BIGINT"),
        original.replace(
            "\"a b\" INTEGER, \"a\"\"b\" VARCHAR",
            "\"a\"\"b\" VARCHAR, \"a b\" INTEGER",
        ),
    ] {
        assert_ne!(changed, original);
        preview
            .catalog
            .data_types
            .iter_mut()
            .find(|item| item.name == "record")
            .unwrap()
            .base_type = changed;
        assert!(
            verify_schema_for_test(&schema, &preview)
                .unwrap_err()
                .contains("different user-defined types")
        );
    }
    let mut invalid = schema.clone();
    for base in [
        "STRUCT(x INTEGER); DROP TABLE app.items",
        "STRUCT(x INTEGER)) AS SELECT 1 --",
        "STRUCT(x INTEGER) -- comment",
        "STRUCT(x INTEGER) /* comment */",
        "STRUCT(x INTEGER, x VARCHAR)",
        "STRUCT(x INTEGER, X VARCHAR)",
        "STRUCT(x INTEGER DEFAULT 1)",
        "STRUCT(x INTEGER, y MAP(VARCHAR, UNKNOWN_TYPE))",
        "STRUCT(x INTEGER[0])",
        "STRUCT(x INTEGER[100001])",
        "STRUCT(\"\" INTEGER)",
        "STRUCT(x INTEGER, y UNKNOWN_TYPE)",
    ] {
        invalid.catalog.data_types[0].base_type = base.into();
        let err = er_diagrams::test_support::ddl::generate(
            &invalid,
            system,
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap_err();
        assert!(err.contains("unsupported"), "{base}: {err}");
    }
    let nested = (0..32).fold("INTEGER".to_string(), |inner, _| {
        format!("STRUCT(x {inner})")
    });
    invalid.catalog.data_types[0].base_type = nested.clone();
    let deep_script = generate(
        &invalid,
        system,
        &ObjectScript::Catalog(
            CatalogKind::DataType,
            Some(format!(
                "{}.{}",
                invalid.catalog.data_types[0].schema, invalid.catalog.data_types[0].name
            )),
        ),
        IdentifierQuoting::Always,
    )
    .unwrap();
    let deep_db = duckdb::Connection::open_in_memory().unwrap();
    deep_db.execute_batch("CREATE SCHEMA app").unwrap();
    deep_db.execute_batch(&deep_script).unwrap();
    invalid.catalog.data_types[0].base_type = format!("STRUCT(x {nested})");
    let err =
        er_diagrams::test_support::ddl::generate(&invalid, system, IdentifierQuoting::WhenNeeded)
            .unwrap_err();
    assert!(err.contains("unsupported"), "{err}");
}

#[test]
fn list_and_array_aliases_round_trip_with_dimensions() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::{
        create_and_verify, verify_schema_for_test,
    };
    use er_diagrams::test_support::ddl::{
        metadata::CatalogKind,
        object_script::{ObjectScript, generate},
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("arrays.duckdb");
    let c = duckdb::Connection::open(&path).unwrap();
    c.execute_batch(
        "CREATE SCHEMA app;
        CREATE TYPE app.numbers AS INTEGER[];
        CREATE TYPE app.amounts AS DECIMAL(8,2)[3];
        CREATE TYPE app.matrix AS INTEGER[2][4];
        CREATE TYPE app.mixed AS VARCHAR[2][];
        CREATE TYPE app.amounts_copy AS app.amounts;
        CREATE TABLE app.items (nums app.numbers, amounts app.amounts);",
    )
    .unwrap();
    drop(c);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let mut preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    let base = |name: &str| {
        schema
            .catalog
            .data_types
            .iter()
            .find(|item| item.name == name)
            .unwrap()
            .base_type
            .as_str()
    };
    assert_eq!(base("numbers"), "INTEGER[]");
    assert_eq!(base("amounts"), "DECIMAL(8,2)[3]");
    assert_eq!(base("matrix"), "INTEGER[2][4]");
    assert_eq!(base("mixed"), "VARCHAR[2][]");
    assert_eq!(base("amounts_copy"), "DECIMAL(8,2)[3]");
    let script =
        er_diagrams::test_support::ddl::generate(&schema, system, IdentifierQuoting::WhenNeeded)
            .unwrap();
    assert!(
        script.contains("CREATE TYPE app.matrix AS INTEGER[2][4];"),
        "{script}"
    );
    let selected = generate(
        &schema,
        system,
        &ObjectScript::Catalog(CatalogKind::DataType, Some("app.mixed".into())),
        IdentifierQuoting::Always,
    )
    .unwrap();
    let db = duckdb::Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE SCHEMA app").unwrap();
    db.execute_batch(&selected).unwrap();
    let target = dir.path().join("arrays-target.duckdb");
    create_and_verify(&target, &schema, IdentifierQuoting::WhenNeeded).unwrap();
    let replay = registry
        .read_source(&system.file_source(target).unwrap(), None)
        .unwrap();
    verify_schema_for_test(&schema, &replay).unwrap();
    let mut type_only = schema.clone();
    type_only.tables.clear();
    type_only.catalog.schemas.clear();
    let type_only_target = dir.path().join("arrays-only.duckdb");
    create_and_verify(&type_only_target, &type_only, IdentifierQuoting::WhenNeeded).unwrap();
    let type_only_preview = registry
        .read_source(&system.file_source(type_only_target).unwrap(), None)
        .unwrap();
    assert_eq!(type_only_preview.catalog.data_types.len(), 5);
    assert_eq!(type_only_preview.catalog.schemas[0].name, "app");
    let matrix = preview
        .catalog
        .data_types
        .iter_mut()
        .find(|item| item.name == "matrix")
        .unwrap();
    matrix.base_type = "INTEGER[4][2]".into();
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("different user-defined types")
    );
    let mut invalid = schema.clone();
    for base in [
        "INTEGER[0]",
        "INTEGER[100001]",
        "INTEGER[-1]",
        "INTEGER[1; DROP TABLE app.items]",
        "INTEGER[2]VARCHAR",
        "DECIMAL(3,9)[]",
        "INTEGER[][]; DROP TABLE app.items",
    ] {
        invalid.catalog.data_types[0].base_type = base.into();
        let err = generate(
            &invalid,
            system,
            &ObjectScript::Catalog(CatalogKind::DataType, None),
            IdentifierQuoting::Always,
        )
        .unwrap_err();
        assert!(err.contains("unsupported"), "{base}: {err}");
    }
}

#[test]
fn scalar_user_defined_types_are_scripted_and_verified() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::{
        create_and_verify, verify_schema_for_test,
    };
    use er_diagrams::test_support::ddl::{
        metadata::CatalogKind,
        object_script::{ObjectScript, generate},
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scalar-types.duckdb");
    let c = duckdb::Connection::open(&path).unwrap();
    c.execute_batch(
        "CREATE SCHEMA app;
        CREATE TYPE app.amount AS DECIMAL(12,3);
        CREATE TYPE app.identifier AS INTEGER;
        CREATE TYPE app.\"odd\"\"name\" AS VARCHAR;
        CREATE TYPE app.amount_copy AS app.amount;
        CREATE TABLE app.items (id app.identifier, price app.amount);",
    )
    .unwrap();
    drop(c);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let mut preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    assert_eq!(schema.catalog.data_types.len(), 4);
    assert_eq!(
        schema
            .catalog
            .data_types
            .iter()
            .find(|t| t.name == "amount_copy")
            .unwrap()
            .base_type,
        "DECIMAL(12,3)"
    );
    let script =
        er_diagrams::test_support::ddl::generate(&schema, system, IdentifierQuoting::WhenNeeded)
            .unwrap();
    assert!(
        script.contains("CREATE TYPE app.amount AS DECIMAL(12,3);"),
        "{script}"
    );
    assert!(
        script.find("CREATE TYPE app.amount").unwrap()
            < script.find("CREATE TABLE app.items").unwrap()
    );
    let individual = generate(
        &schema,
        system,
        &ObjectScript::Catalog(CatalogKind::DataType, Some("app.odd\"name".into())),
        IdentifierQuoting::Always,
    )
    .unwrap();
    assert!(
        individual.contains("\"odd\"\"name\" AS VARCHAR"),
        "{individual}"
    );
    let all = generate(
        &schema,
        system,
        &ObjectScript::Catalog(CatalogKind::DataType, None),
        IdentifierQuoting::Always,
    )
    .unwrap();
    let c = duckdb::Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE SCHEMA app").unwrap();
    c.execute_batch(&all).unwrap();
    let target = dir.path().join("scalar-types-target.duckdb");
    create_and_verify(&target, &schema, IdentifierQuoting::WhenNeeded).unwrap();
    let replay = registry
        .read_source(&system.file_source(target).unwrap(), None)
        .unwrap();
    verify_schema_for_test(&schema, &replay).unwrap();
    preview.catalog.data_types[0].base_type = "DECIMAL(12,2)".into();
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("different user-defined types")
    );
    let mut invalid = schema.clone();
    invalid.catalog.data_types[0].base_type = "INTEGER; DROP TABLE app.items".into();
    assert!(
        er_diagrams::test_support::ddl::generate(&invalid, system, IdentifierQuoting::Always)
            .unwrap_err()
            .contains("unsupported")
    );
    invalid.catalog.data_types[0].base_type = "DECIMAL(39,2)".into();
    assert!(
        er_diagrams::test_support::ddl::generate(&invalid, system, IdentifierQuoting::Always)
            .is_err()
    );
    invalid.catalog.data_types[0].base_type = "INTEGER".into();
    invalid.catalog.data_types[0].nullable = false;
    assert!(
        er_diagrams::test_support::ddl::generate(&invalid, system, IdentifierQuoting::Always)
            .is_err()
    );
}

#[test]
fn extended_scalar_aliases_round_trip() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::{
        create_and_verify, verify_schema_for_test,
    };
    use er_diagrams::test_support::ddl::{
        metadata::CatalogKind,
        object_script::{ObjectScript, generate},
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("extended-scalars.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE SCHEMA app;
         CREATE TYPE app.bits AS BIT;
         CREATE TYPE app.big AS VARINT;
         CREATE TYPE app.precise_time AS TIME_NS;
         CREATE TYPE app.nested AS STRUCT(flags BIT[], amount VARINT, times TIME_NS[2], mapping MAP(BIT, BIGNUM));
         CREATE TYPE app.choices AS UNION(flags BIT, amount VARINT, time TIME_NS);
         CREATE TYPE app.bit_array AS BIT[3][];
         CREATE TYPE app.time_list AS TIME_NS[];
         CREATE TABLE app.items (flags app.bits, amount app.big, time app.precise_time, nested app.nested, choices app.choices);",
    )
    .unwrap();
    drop(db);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let mut preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    for (name, expected) in [
        ("bits", "BIT"),
        ("big", "BIGNUM"),
        ("precise_time", "TIME_NS"),
    ] {
        assert_eq!(
            schema
                .catalog
                .data_types
                .iter()
                .find(|item| item.name == name)
                .unwrap()
                .base_type,
            expected
        );
        let script = generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::DataType, Some(format!("app.{name}"))),
            IdentifierQuoting::Always,
        )
        .unwrap();
        let db = duckdb::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE SCHEMA app").unwrap();
        db.execute_batch(&script).unwrap();
    }
    let target = dir.path().join("extended-scalars-target.duckdb");
    create_and_verify(&target, &schema, IdentifierQuoting::WhenNeeded).unwrap();
    let mut replay = registry
        .read_source(&system.file_source(target).unwrap(), None)
        .unwrap();
    verify_schema_for_test(&schema, &replay).unwrap();
    let mut type_only = schema.clone();
    type_only.tables.clear();
    type_only.catalog.schemas.clear();
    let type_only_target = dir.path().join("extended-scalars-only.duckdb");
    create_and_verify(&type_only_target, &type_only, IdentifierQuoting::WhenNeeded).unwrap();
    let types = &mut replay.native_types[0];
    let time = types.iter_mut().find(|value| *value == "TIME_NS").unwrap();
    *time = "TIME".into();
    assert!(
        verify_schema_for_test(&schema, &replay)
            .unwrap_err()
            .contains("type or key")
    );
    let nested = preview
        .catalog
        .data_types
        .iter_mut()
        .find(|item| item.name == "nested")
        .unwrap();
    let original = nested.base_type.clone();
    nested.base_type = original.replace("BIGNUM", "BIGINT");
    assert_ne!(nested.base_type, original);
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("different user-defined types")
    );
    let mut invalid = schema.clone();
    for value in [
        "BIT; DROP TABLE app.items",
        "BIGNUM -- comment",
        "TIME_NS(2)",
        "STRUCT(x BIT DEFAULT 1)",
        "MAP(BIGNUM, TIME_NS[0])",
    ] {
        invalid.catalog.data_types[0].base_type = value.into();
        let err = er_diagrams::test_support::ddl::generate(
            &invalid,
            system,
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap_err();
        assert!(err.contains("unsupported"), "{value}: {err}");
    }
}

#[test]
fn json_and_variant_aliases_round_trip() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::{
        create_and_verify, verify_schema_for_test,
    };
    use er_diagrams::test_support::ddl::{
        metadata::CatalogKind,
        object_script::{ObjectScript, generate},
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("json-variant.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE SCHEMA app;
         CREATE TYPE app.doc AS JSON;
         CREATE TYPE app.value AS VARIANT;
         CREATE TYPE app.docs AS app.doc[];
         CREATE TYPE app.record AS STRUCT(doc app.doc, value app.value, docs JSON[2]);
         CREATE TYPE app.choice AS UNION(doc JSON, value VARIANT);
         CREATE TYPE app.mapping AS MAP(VARCHAR, STRUCT(doc JSON, value VARIANT));
         CREATE TABLE app.items (doc app.doc, value app.value, docs app.docs, record app.record, choice app.choice, mapping app.mapping);",
    )
    .unwrap();
    drop(db);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let mut preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    for (name, expected) in [("doc", "JSON"), ("value", "VARIANT")] {
        assert_eq!(
            schema
                .catalog
                .data_types
                .iter()
                .find(|item| item.name == name)
                .unwrap()
                .base_type,
            expected
        );
    }
    let script = generate(
        &schema,
        system,
        &ObjectScript::Catalog(CatalogKind::DataType, None),
        IdentifierQuoting::Always,
    )
    .unwrap();
    let db = duckdb::Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE SCHEMA app").unwrap();
    db.execute_batch(&script).unwrap();
    assert!(
        db.execute_batch("SELECT CAST('not json' AS app.doc)")
            .is_err()
    );
    for (name, expected) in [("doc", "JSON"), ("value", "VARIANT")] {
        let selected = generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::DataType, Some(format!("app.{name}"))),
            IdentifierQuoting::Always,
        )
        .unwrap();
        let connection = duckdb::Connection::open_in_memory().unwrap();
        connection.execute_batch("CREATE SCHEMA app").unwrap();
        connection.execute_batch(&selected).unwrap();
        let resolved: String = connection
            .query_row(
                &format!("SELECT typeof(CAST(NULL AS app.{name}))"),
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(resolved, expected);
    }
    let target = dir.path().join("json-variant-target.duckdb");
    create_and_verify(&target, &schema, IdentifierQuoting::WhenNeeded).unwrap();
    let mut replay = registry
        .read_source(&system.file_source(target).unwrap(), None)
        .unwrap();
    verify_schema_for_test(&schema, &replay).unwrap();
    let mut type_only = schema.clone();
    type_only.tables.clear();
    type_only.catalog.schemas.clear();
    create_and_verify(
        &dir.path().join("json-variant-only.duckdb"),
        &type_only,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    let mapping = preview
        .catalog
        .data_types
        .iter_mut()
        .find(|item| item.name == "mapping")
        .unwrap();
    let original = mapping.base_type.clone();
    mapping.base_type = original.replace("VARIANT", "VARCHAR");
    assert_ne!(mapping.base_type, original);
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("different user-defined types")
    );
    let columns = &mut replay.native_types[0];
    let json = columns.iter_mut().find(|value| *value == "JSON").unwrap();
    *json = "VARCHAR".into();
    assert!(
        verify_schema_for_test(&schema, &replay)
            .unwrap_err()
            .contains("type or key")
    );
    let mut invalid = schema.clone();
    for value in [
        "JSON; DROP TABLE app.items",
        "VARIANT -- comment",
        "JSON(1)",
        "STRUCT(x VARIANT DEFAULT NULL)",
        "MAP(JSON, VARIANT[0])",
    ] {
        invalid.catalog.data_types[0].base_type = value.into();
        let err = er_diagrams::test_support::ddl::generate(
            &invalid,
            system,
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap_err();
        assert!(err.contains("unsupported"), "{value}: {err}");
    }
}

#[test]
fn dotted_table_and_view_names_round_trip() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::{
        create_and_verify, verify_schema_for_test,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dotted-names.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE SCHEMA app;
         CREATE TABLE app.\"parent.table\" (\"key.id\" INTEGER PRIMARY KEY, \"other\" VARCHAR UNIQUE);
         CREATE TABLE app.\"child.table\" (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES app.\"parent.table\"(\"key.id\"), amount INTEGER CHECK(amount > 0));
         CREATE INDEX \"child.index\" ON app.\"child.table\" (parent_id);
         COMMENT ON TABLE app.\"parent.table\" IS 'parent';
         CREATE TABLE main.\"odd.\"\"table\" (\"key.id\" INTEGER);
         CREATE VIEW app.\"base.view\" AS SELECT \"key.id\" FROM app.\"parent.table\";
         CREATE VIEW app.\"dependent.view\" AS SELECT \"key.id\" FROM app.\"base.view\";
         CREATE VIEW main.\"odd.\"\"view\" AS SELECT \"key.id\" FROM main.\"odd.\"\"table\";",
    )
    .unwrap();
    drop(db);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    assert!(
        schema
            .tables
            .iter()
            .any(|table| table.schema_name.as_deref() == Some("app") && table.name == "parent.table")
    );
    assert!(schema.views.iter().any(|view| view.schema_name.as_deref() == Some("app") && view.name == "base.view"));
    assert!(
        schema
            .tables
            .iter()
            .any(|table| table.schema_name.as_deref() == Some("main") && table.name == "odd.\"table")
    );
    let script =
        er_diagrams::test_support::ddl::generate(&schema, system, IdentifierQuoting::WhenNeeded)
            .unwrap();
    assert!(script.contains("\"parent.table\""), "{script}");
    assert!(script.find("\"base.view\"").unwrap() < script.find("\"dependent.view\"").unwrap());
    let always =
        er_diagrams::test_support::ddl::generate(&schema, system, IdentifierQuoting::Always)
            .unwrap();
    let db = duckdb::Connection::open_in_memory().unwrap();
    db.execute_batch(&always).unwrap();
    assert!(always.contains("\"odd.\"\"table\""), "{always}");
    let target = dir.path().join("dotted-target.duckdb");
    create_and_verify(&target, &schema, IdentifierQuoting::WhenNeeded).unwrap();
    let replay = registry
        .read_source(&system.file_source(target).unwrap(), None)
        .unwrap();
    verify_schema_for_test(&schema, &replay).unwrap();
}

#[test]
fn dotted_schema_table_identities_round_trip_without_collisions() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::{
        create_and_verify, verify_schema_for_test,
    };

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dotted-schema-tables.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE SCHEMA \"odd.schema\";
         CREATE SCHEMA odd;
         CREATE TABLE \"odd.schema\".item (id INTEGER PRIMARY KEY, label VARCHAR);
         CREATE TABLE \"odd.schema\".child (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES \"odd.schema\".item(id));
         CREATE INDEX idx_label ON \"odd.schema\".item(label);
         CREATE INDEX idx_expr ON \"odd.schema\".item((lower(label)));
         CREATE TABLE odd.\"schema.item\" (id INTEGER PRIMARY KEY);",
    ).unwrap();
    drop(db);

    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let mut preview = registry.read_source(&system.file_source(path).unwrap(), None).unwrap();
    let schema = physical_schema(&preview).unwrap();
    let parent = schema.tables.iter().find(|table| table.schema_name.as_deref() == Some("odd.schema") && table.name == "item").unwrap();
    let other = schema.tables.iter().find(|table| table.schema_name.as_deref() == Some("odd") && table.name == "schema.item").unwrap();
    assert_eq!(parent.qualified_name(), "\"odd.schema\".item");
    assert_eq!(other.qualified_name(), "odd.\"schema.item\"");
    assert_eq!(schema.relationships.len(), 1);
    for (quoting, expected_parent, expected_other, target_name) in [
        (IdentifierQuoting::WhenNeeded, "\"odd.schema\".item", "odd.\"schema.item\"", "readable.duckdb"),
        (IdentifierQuoting::Always, "\"odd.schema\".\"item\"", "\"odd\".\"schema.item\"", "quoted.duckdb"),
    ] {
        let sql = er_diagrams::test_support::ddl::generate(&schema, system, quoting).unwrap();
        assert!(sql.contains(&format!("CREATE TABLE {expected_parent}")), "{sql}");
        assert!(sql.contains(&format!("CREATE TABLE {expected_other}")), "{sql}");
        assert!(sql.contains(&format!("REFERENCES {expected_parent}")), "{sql}");
        assert!(sql.contains(&format!("ON {expected_parent}")), "{sql}");
        create_and_verify(&dir.path().join(target_name), &schema, quoting).unwrap();
    }
    verify_schema_for_test(&schema, &preview).unwrap();
    let mut renamed = schema.clone();
    let table = renamed.tables.iter_mut().find(|table|
        table.schema_name.as_deref() == Some("odd.schema") && table.name == "item").unwrap();
    table.schema_name = Some("odd".into());
    table.name = "schema.item".into();
    renamed.tables.retain(|table| table.id != schema.tables.iter().find(|table|
        table.schema_name.as_deref() == Some("odd") && table.name == "schema.item").unwrap().id);
    let error = er_diagrams::test_support::ddl::generate(&renamed, system, IdentifierQuoting::WhenNeeded).unwrap_err();
    assert!(error.contains("expression cannot be rewritten"), "{error}");
    let child = preview.tables.iter().position(|table|
        table.schema_name.as_deref() == Some("odd.schema") && table.name == "child").unwrap();
    preview.tables[child].schema_name = Some("odd".into());
    assert!(verify_schema_for_test(&schema, &preview).unwrap_err().contains("tables differ"));
}

#[test]
fn dotted_schema_views_import_and_round_trip_as_distinct_objects() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::{create_and_verify, verify_schema_for_test};
    use er_diagrams::test_support::ddl::object_script::{generate, ObjectScript};
    let dir = tempfile::tempdir().unwrap();
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let path = dir.path().join("dotted-views.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE SCHEMA \"odd.schema\";
         CREATE SCHEMA odd;
         CREATE SCHEMA \"quote\"\"schema\";
         CREATE TABLE \"odd.schema\".base (id INTEGER);
         CREATE TABLE odd.\"schema.base\" (id INTEGER);
         CREATE VIEW \"odd.schema\".item AS SELECT id FROM \"odd.schema\".base;
         CREATE VIEW odd.\"schema.item\" AS SELECT id FROM odd.\"schema.base\";
         CREATE VIEW \"odd.schema\".dependent AS SELECT id FROM \"odd.schema\".item;
         CREATE VIEW odd.\"schema.dependent\" AS SELECT id FROM odd.\"schema.item\";
         CREATE VIEW \"quote\"\"schema\".\"a\"\"b\" AS SELECT id FROM \"odd.schema\".item;"
    ).unwrap();
    drop(db);
    let mut preview = registry.read_source(&system.file_source(path).unwrap(), None).unwrap();
    let schema = physical_schema(&preview).unwrap();
    let first = schema.views.iter().find(|view| view.schema_name.as_deref() == Some("odd.schema") && view.name == "item").unwrap();
    let second = schema.views.iter().find(|view| view.schema_name.as_deref() == Some("odd") && view.name == "schema.item").unwrap();
    assert_eq!(first.qualified_name(), "\"odd.schema\".item");
    assert_eq!(second.qualified_name(), "odd.\"schema.item\"");
    assert!(schema.views.iter().any(|view| view.schema_name.as_deref() == Some("quote\"schema") && view.name == "a\"b"));
    for (quoting, target) in [
        (IdentifierQuoting::WhenNeeded, "readable-views.duckdb"),
        (IdentifierQuoting::Always, "quoted-views.duckdb"),
    ] {
        let sql = er_diagrams::test_support::ddl::generate(&schema, system, quoting).unwrap();
        let view_sql = generate(&schema, system, &ObjectScript::Views, quoting).unwrap();
        for script in [&sql, &view_sql] {
            assert!(script.find("\"odd.schema\".item").unwrap() < script.find("\"odd.schema\".dependent").unwrap(), "{script}");
            assert!(script.find("odd.\"schema.item\"").unwrap() < script.find("odd.\"schema.dependent\"").unwrap(), "{script}");
        }
        let target = dir.path().join(target);
        create_and_verify(&target, &schema, quoting).unwrap();
        let replay = registry.read_source(&system.file_source(target).unwrap(), None).unwrap();
        verify_schema_for_test(&schema, &replay).unwrap();
    }
    let view = preview.views.iter_mut().find(|view| view.schema_name.as_deref() == Some("odd.schema") && view.name == "item").unwrap();
    view.schema_name = Some("odd".into());
    view.name = "schema.item".into();
    assert!(verify_schema_for_test(&schema, &preview).unwrap_err().contains("different views"));
}

#[test]
fn nested_enum_aliases_round_trip() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::{
        create_and_verify, verify_schema_for_test,
    };
    use er_diagrams::test_support::ddl::{
        metadata::CatalogKind,
        object_script::{ObjectScript, generate},
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested-enums.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE SCHEMA app;
         CREATE TYPE app.mood AS ENUM ('a,b', 'quote''s', '/* hi */', '-- text', 'x)y', 'a\"b', ']', '', 'A B', '''); DROP TABLE app.items; --');
         CREATE TYPE app.rec AS STRUCT(\"state, ()\" app.mood, states app.mood[]);
         CREATE TYPE app.choice AS UNION(state app.mood, rec app.rec);
         CREATE TYPE app.mapping AS MAP(app.mood, app.rec[2]);
         CREATE TYPE app.moods AS app.mood[];
         CREATE TABLE app.items (rec app.rec, choice app.choice, mapping app.mapping, moods app.moods);",
    )
    .unwrap();
    drop(db);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    for name in ["rec", "choice", "mapping", "moods"] {
        let selected = generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::DataType, Some(format!("app.{name}"))),
            IdentifierQuoting::Always,
        )
        .unwrap();
        let db = duckdb::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE SCHEMA app").unwrap();
        db.execute_batch(&selected).unwrap();
    }
    let target = dir.path().join("nested-enums-target.duckdb");
    create_and_verify(&target, &schema, IdentifierQuoting::WhenNeeded).unwrap();
    let mut replay = registry
        .read_source(&system.file_source(target).unwrap(), None)
        .unwrap();
    verify_schema_for_test(&schema, &replay).unwrap();
    let mut type_only = schema.clone();
    type_only.tables.clear();
    type_only.catalog.schemas.clear();
    create_and_verify(
        &dir.path().join("nested-enums-only.duckdb"),
        &type_only,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    let item = replay
        .catalog
        .data_types
        .iter_mut()
        .find(|item| item.name == "rec")
        .unwrap();
    let original = item.base_type.clone();
    for changed in [
        original.replace("A B", "A  B"),
        original.replace("'a,b', 'quote''s'", "'quote''s', 'a,b'"),
    ] {
        assert_ne!(changed, original);
        replay
            .catalog
            .data_types
            .iter_mut()
            .find(|item| item.name == "rec")
            .unwrap()
            .base_type = changed;
        assert!(
            verify_schema_for_test(&schema, &replay)
                .unwrap_err()
                .contains("different user-defined types")
        );
    }
    let mut invalid = schema.clone();
    for base in [
        "STRUCT(x ENUM())",
        "STRUCT(x ENUM('a', 'a'))",
        "STRUCT(x ENUM('a', 1))",
        "STRUCT(x ENUM('a' || 'b'))",
        "STRUCT(x ENUM('a', 'b'); DROP TABLE app.items)",
        "STRUCT(x ENUM('unclosed))",
        "STRUCT(x ENUM('a')) -- comment",
        "STRUCT(x ENUM('a' /* comment */))",
        "MAP(ENUM('x'), ENUM('bad\u{0}label'))",
        "ENUM('x', 'x')[]",
    ] {
        invalid.catalog.data_types[0].base_type = base.into();
        let err = er_diagrams::test_support::ddl::generate(
            &invalid,
            system,
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap_err();
        assert!(err.contains("unsupported"), "{base:?}: {err}");
    }
}

#[test]
fn unsupported_user_defined_types_are_reported_as_incomplete() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::{
        create_and_verify, verify_schema_for_test,
    };
    use er_diagrams::test_support::ddl::{
        metadata::CatalogKind,
        object_script::{ObjectScript, generate},
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("aliases.duckdb");
    let c = duckdb::Connection::open(&path).unwrap();
    let nested = (0..33).fold("INTEGER".to_string(), |inner, _| {
        format!("STRUCT(x {inner})")
    });
    c.execute_batch(&format!(
        "CREATE TYPE identifier AS INTEGER; CREATE TYPE rec AS {nested};"
    ))
    .unwrap();
    drop(c);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    assert_eq!(preview.warnings.len(), 1);
    assert!(
        preview
            .require_complete()
            .unwrap_err()
            .contains("user-defined type")
    );
    assert!(
        preview
            .warnings
            .iter()
            .any(|message| message.contains("main.rec"))
    );
    assert_eq!(preview.catalog.data_types.len(), 2);
    let alias = preview
        .catalog
        .data_types
        .iter()
        .find(|item| item.name == "identifier")
        .unwrap();
    assert_eq!(alias.schema, "main");
    assert_eq!(alias.base_type, "INTEGER");
    assert!(alias.unsupported.is_empty());
    let schema = physical_schema(&preview).unwrap();
    let saved: er_diagrams::test_support::diagram::models::Schema =
        serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert_eq!(saved.catalog.data_types.len(), 2);
    assert_eq!(
        saved.catalog.data_types[0].unsupported,
        schema.catalog.data_types[0].unsupported
    );
    let error =
        er_diagrams::test_support::ddl::generate(&saved, system, IdentifierQuoting::WhenNeeded)
            .unwrap_err();
    assert!(error.contains("user-defined type"), "{error}");
    for selected in [None, Some("main.rec".into())] {
        assert!(
            generate(
                &saved,
                system,
                &ObjectScript::Catalog(CatalogKind::DataType, selected),
                IdentifierQuoting::Always
            )
            .unwrap_err()
            .contains("unsupported")
        );
    }
    assert!(
        generate(
            &saved,
            system,
            &ObjectScript::Catalog(CatalogKind::DataType, Some("main.identifier".into())),
            IdentifierQuoting::Always
        )
        .unwrap()
        .contains("AS INTEGER")
    );
    let target = dir.path().join("unsupported-target.duckdb");
    assert!(create_and_verify(&target, &saved, IdentifierQuoting::WhenNeeded).is_err());
    assert!(!target.exists());
    let mut without = saved.clone();
    without.catalog.data_types.clear();
    assert!(
        verify_schema_for_test(&without, &preview)
            .unwrap_err()
            .contains("unsupported user-defined types")
    );
    let mut cleared_preview = preview;
    cleared_preview.catalog.data_types.clear();
    assert!(
        verify_schema_for_test(&saved, &cleared_preview)
            .unwrap_err()
            .contains("unsupported user-defined types")
    );
}

#[test]
fn enum_only_models_create_their_schema_and_validate_type_names() {
    use er_diagrams::test_support::ddl::metadata::EnumTypeDefinition;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("enum-only.duckdb");
    let c = duckdb::Connection::open(&path).unwrap();
    c.execute_batch("CREATE SCHEMA \"odd.schema\"; CREATE TYPE \"odd.schema\".\"quote\"\"name\" AS ENUM ('a', 'b');").unwrap();
    drop(c);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let mut schema = physical_schema(&preview).unwrap();
    schema.catalog.schemas.clear();
    let target = dir.path().join("enum-only-target.duckdb");
    er_diagrams::test_support::dbms::duckdb::round_trip::create_and_verify(
        &target,
        &schema,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    let replay = registry
        .read_source(&system.file_source(target).unwrap(), None)
        .unwrap();
    assert_eq!(replay.catalog.enum_types[0].name, "quote\"name");
    assert_eq!(replay.catalog.schemas[0].name, "odd.schema");
    schema.catalog.enum_types.push(EnumTypeDefinition {
        schema: "ODD.SCHEMA".into(),
        name: "QUOTE\"NAME".into(),
        labels: vec!["x".into()],
    });
    assert!(
        er_diagrams::test_support::ddl::generate(&schema, system, IdentifierQuoting::Always)
            .unwrap_err()
            .contains("Duplicate")
    );
    schema.catalog.enum_types.pop();
    schema.catalog.enum_types[0].labels.clear();
    assert!(
        er_diagrams::test_support::ddl::generate(&schema, system, IdentifierQuoting::Always)
            .unwrap_err()
            .contains("invalid labels")
    );
}

#[test]
fn empty_schemas_are_imported_scripted_and_verified() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::{
        create_and_verify, verify_schema_for_test,
    };
    use er_diagrams::test_support::ddl::{
        metadata::{CatalogKind, SchemaDefinition},
        object_script::{ObjectScript, generate},
    };

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("schemas-source.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE SCHEMA empty_space;
         CREATE SCHEMA \"odd.schema\";
         CREATE SCHEMA app;
         CREATE TABLE app.items (id INTEGER);
         CREATE SCHEMA \"Order\";",
    )
    .unwrap();
    drop(db);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let mut preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let names = preview
        .catalog
        .schemas
        .iter()
        .map(|schema| schema.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(names, vec!["Order", "app", "empty_space", "odd.schema"]);
    let schema = physical_schema(&preview).unwrap();
    let restored: er_diagrams::test_support::diagram::models::Schema =
        serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert_eq!(restored.catalog.schemas.len(), 4);
    let sql =
        er_diagrams::test_support::ddl::generate(&schema, system, IdentifierQuoting::WhenNeeded)
            .unwrap();
    assert_eq!(sql.matches("CREATE SCHEMA app;").count(), 1, "{sql}");
    assert!(sql.contains("CREATE SCHEMA \"odd.schema\";"), "{sql}");
    assert!(sql.contains("CREATE SCHEMA \"Order\";"), "{sql}");
    let folder = generate(
        &schema,
        system,
        &ObjectScript::Catalog(CatalogKind::Schema, None),
        IdentifierQuoting::Always,
    )
    .unwrap();
    let single = generate(
        &schema,
        system,
        &ObjectScript::Catalog(CatalogKind::Schema, Some("odd.schema".into())),
        IdentifierQuoting::Always,
    )
    .unwrap();
    let db = duckdb::Connection::open_in_memory().unwrap();
    db.execute_batch(&folder).unwrap();
    db.execute_batch(&single).unwrap();
    let target = dir.path().join("schemas-target.duckdb");
    create_and_verify(&target, &schema, IdentifierQuoting::WhenNeeded).unwrap();
    let replay = registry
        .read_source(&system.file_source(target).unwrap(), None)
        .unwrap();
    verify_schema_for_test(&schema, &replay).unwrap();
    let mut legacy = schema.clone();
    legacy.catalog.schemas.clear();
    let legacy_target = dir.path().join("legacy.duckdb");
    create_and_verify(&legacy_target, &legacy, IdentifierQuoting::WhenNeeded).unwrap();
    let legacy_preview = registry
        .read_source(&system.file_source(legacy_target).unwrap(), None)
        .unwrap();
    assert_eq!(legacy_preview.catalog.schemas.len(), 1);
    assert_eq!(legacy_preview.catalog.schemas[0].name, "app");
    preview
        .catalog
        .schemas
        .retain(|entry| entry.name != "empty_space");
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("different schemas")
    );

    let mut invalid = schema.clone();
    invalid.catalog.schemas.push(SchemaDefinition {
        name: "APP".into(),
        owner: String::new(),
    });
    assert!(
        er_diagrams::test_support::ddl::generate(&invalid, system, IdentifierQuoting::Always)
            .unwrap_err()
            .contains("Duplicate")
    );
    invalid.catalog.schemas.pop();
    invalid.catalog.schemas[0].owner = "owner".into();
    assert!(
        er_diagrams::test_support::ddl::generate(&invalid, system, IdentifierQuoting::Always)
            .unwrap_err()
            .contains("owner")
    );
    invalid.catalog.schemas[0].owner.clear();
    invalid.catalog.schemas[0].name = "main".into();
    assert!(
        er_diagrams::test_support::ddl::generate(&invalid, system, IdentifierQuoting::Always)
            .unwrap_err()
            .contains("built-in")
    );
    invalid.catalog.schemas[0].name = "bad\0name".into();
    assert!(
        er_diagrams::test_support::ddl::generate(&invalid, system, IdentifierQuoting::Always)
            .is_err()
    );
    assert!(
        generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::Schema, Some("missing".into())),
            IdentifierQuoting::Always
        )
        .is_err()
    );
}

#[test]
fn schema_only_database_is_created_and_verified() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("schema-only.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch("CREATE SCHEMA empty_space").unwrap();
    drop(db);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    let schema = physical_schema(&preview).unwrap();
    let target = dir.path().join("schema-only-target.duckdb");
    er_diagrams::test_support::dbms::duckdb::round_trip::create_and_verify(
        &target,
        &schema,
        IdentifierQuoting::Always,
    )
    .unwrap();
    let replay = registry
        .read_source(&system.file_source(target).unwrap(), None)
        .unwrap();
    assert_eq!(replay.catalog.schemas.len(), 1);
    assert_eq!(replay.catalog.schemas[0].name, "empty_space");
}

#[test]
fn round_trip_preserves_composite_key_order_and_foreign_key_groups() {
    use er_diagrams::test_support::dbms::duckdb::round_trip::{
        create_and_verify, verify_schema_for_test,
    };

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("composite-source.duckdb");
    let connection = duckdb::Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE parent (a INTEGER, b INTEGER, PRIMARY KEY (b, a));
         CREATE TABLE child (x INTEGER, y INTEGER, u INTEGER, v INTEGER,
             FOREIGN KEY (x, y) REFERENCES parent (b, a),
             FOREIGN KEY (u, v) REFERENCES parent (b, a));",
        )
        .unwrap();
    drop(connection);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let mut preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    let sql =
        er_diagrams::test_support::ddl::generate(&schema, system, IdentifierQuoting::WhenNeeded)
            .unwrap();
    assert!(sql.contains("PRIMARY KEY (b, a)"), "{sql}");
    let target = dir.path().join("composite-target.duckdb");
    create_and_verify(&target, &schema, IdentifierQuoting::WhenNeeded).unwrap();
    let replay = registry
        .read_source(&system.file_source(target).unwrap(), None)
        .unwrap();
    verify_schema_for_test(&schema, &replay).unwrap();
    let mut renamed = schema.clone();
    let parent = renamed
        .tables
        .iter_mut()
        .find(|table| table.schema_name.as_deref() == Some("main") && table.name == "parent")
        .unwrap();
    parent
        .columns
        .iter_mut()
        .find(|column| column.name == "b")
        .unwrap()
        .name = "renamed_b".into();
    let renamed_sql =
        er_diagrams::test_support::ddl::generate(&renamed, system, IdentifierQuoting::WhenNeeded)
            .unwrap();
    assert!(
        renamed_sql.contains("PRIMARY KEY (renamed_b, a)"),
        "{renamed_sql}"
    );
    create_and_verify(
        &dir.path().join("renamed.duckdb"),
        &renamed,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();

    let mut legacy = schema.clone();
    legacy
        .tables
        .iter_mut()
        .find(|table| table.schema_name.as_deref() == Some("main") && table.name == "parent")
        .unwrap()
        .native
        .as_mut()
        .unwrap()
        .indexes
        .retain(|index| !index.primary);
    let legacy_sql =
        er_diagrams::test_support::ddl::generate(&legacy, system, IdentifierQuoting::WhenNeeded)
            .unwrap();
    assert!(legacy_sql.contains("PRIMARY KEY (a, b)"), "{legacy_sql}");
    let mut edited = schema.clone();
    edited.relationships.clear();
    edited
        .tables
        .iter_mut()
        .find(|table| table.schema_name.as_deref() == Some("main") && table.name == "parent")
        .unwrap()
        .columns
        .iter_mut()
        .find(|column| column.name == "b")
        .unwrap()
        .primary_key = false;
    let edited_sql =
        er_diagrams::test_support::ddl::generate(&edited, system, IdentifierQuoting::WhenNeeded)
            .unwrap();
    assert!(edited_sql.contains("PRIMARY KEY (a)"), "{edited_sql}");
    create_and_verify(
        &dir.path().join("edited.duckdb"),
        &edited,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();

    let parent_index = preview
        .tables
        .iter()
        .position(|table| table.schema_name.as_deref() == Some("main") && table.name == "parent")
        .unwrap();
    let primary = preview.table_definitions[parent_index]
        .indexes
        .iter_mut()
        .find(|index| index.primary)
        .unwrap();
    primary.columns.reverse();
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("primary-key column order")
    );
    preview.table_definitions[parent_index]
        .indexes
        .iter_mut()
        .find(|index| index.primary)
        .unwrap()
        .columns
        .reverse();
    let original = preview.links.clone();
    preview.links.reverse();
    verify_schema_for_test(&schema, &preview).unwrap();
    preview.links = original.clone();
    for link in &mut preview.links {
        let part = link.foreign_key_group.as_mut().unwrap();
        part.group = format!("renamed_{}", part.group);
    }
    verify_schema_for_test(&schema, &preview).unwrap();
    preview.links = original.clone();
    for (index, link) in preview.links.iter_mut().enumerate() {
        let part = link.foreign_key_group.as_mut().unwrap();
        part.group = format!("separate_{index}");
        part.ordinal = 0;
        part.count = 1;
    }
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("groupings")
    );
    preview.links = original.clone();
    let names = preview
        .links
        .iter()
        .map(|link| link.foreign_key_group.as_ref().unwrap().group.clone())
        .collect::<Vec<_>>();
    preview.links[1].foreign_key_group.as_mut().unwrap().group = names[3].clone();
    preview.links[3].foreign_key_group.as_mut().unwrap().group = names[1].clone();
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("groupings")
    );
    preview.links = original.clone();
    for link in &mut preview.links {
        let part = link.foreign_key_group.as_mut().unwrap();
        part.ordinal = part.count - 1 - part.ordinal;
    }
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("groupings")
    );
    preview.links = original.clone();
    preview.links.remove(0);
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("incomplete")
    );
    preview.links = original;
    preview.links[0].foreign_key = usize::MAX;
    assert!(
        verify_schema_for_test(&schema, &preview)
            .unwrap_err()
            .contains("source column")
    );
}

#[test]
fn table_folder_scripts_order_foreign_key_dependencies() {
    use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("table-order.duckdb");
    let db = duckdb::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE SCHEMA app;
         CREATE TABLE app.z_parent (id INTEGER PRIMARY KEY);
         CREATE TABLE app.m_middle (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES app.z_parent(id));
         CREATE TABLE app.a_child (id INTEGER PRIMARY KEY, middle_id INTEGER REFERENCES app.m_middle(id));
         CREATE INDEX child_index ON app.a_child(middle_id);
         COMMENT ON TABLE app.a_child IS 'child';",
    )
    .unwrap();
    drop(db);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    let schema = physical_schema(&preview).unwrap();
    assert_eq!(schema.tables[0].schema_name.as_deref(), Some("app"));
    assert_eq!(schema.tables[0].name, "a_child");
    for quoting in [IdentifierQuoting::WhenNeeded, IdentifierQuoting::Always] {
        let script =
            er_diagrams::test_support::ddl::script_tables(&schema, system, quoting).unwrap();
        let parent = script.find("z_parent").unwrap();
        let middle = script.find("m_middle").unwrap();
        let child = script.find("a_child").unwrap();
        assert!(parent < middle && middle < child, "{script}");
        let db = duckdb::Connection::open_in_memory().unwrap();
        db.execute_batch(&script).unwrap();
        let count: i64 = db
            .query_row(
                "SELECT count(*) FROM duckdb_constraints() WHERE constraint_type = 'FOREIGN KEY'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 2);
    }
    let child = schema
        .tables
        .iter()
        .find(|table| table.schema_name.as_deref() == Some("app") && table.name == "a_child")
        .unwrap();
    let selected = generate(
        &schema,
        system,
        &ObjectScript::Table(child.id),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(selected.contains("referenced tables must already exist"));
    assert!(!selected.contains("CREATE TABLE app.m_middle"));
    let db = duckdb::Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE SCHEMA app; CREATE TABLE app.m_middle (id INTEGER PRIMARY KEY);")
        .unwrap();
    db.execute_batch(&selected).unwrap();
    assert!(
        system
            .script_tables(&schema, Some(u64::MAX), IdentifierQuoting::WhenNeeded)
            .unwrap_err()
            .contains("no longer exists")
    );
    let mut cyclic = schema.clone();
    let child = cyclic
        .tables
        .iter()
        .find(|table| table.schema_name.as_deref() == Some("app") && table.name == "a_child")
        .unwrap();
    let parent = cyclic
        .tables
        .iter()
        .find(|table| table.schema_name.as_deref() == Some("app") && table.name == "z_parent")
        .unwrap();
    let mut link = cyclic.relationships[0].clone();
    link.id = u64::MAX;
    link.from_table = parent.id;
    link.from_column = parent.columns[0].id;
    link.to_table = child.id;
    link.to_column = child.columns[0].id;
    link.foreign_key = None;
    cyclic.relationships.push(link);
    assert!(
        er_diagrams::test_support::ddl::script_tables(
            &cyclic,
            system,
            IdentifierQuoting::WhenNeeded
        )
        .unwrap_err()
        .contains("cyclic foreign-key dependency")
    );
    let single = generate(
        &cyclic,
        system,
        &ObjectScript::Table(child.id),
        IdentifierQuoting::WhenNeeded,
    );
    assert!(single.is_ok(), "{single:?}");
}

#[test]
fn dependent_views_are_ordered_for_schema_and_view_scripts() {
    use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};

    let dir = tempfile::tempdir().unwrap();
    let source_path = dir.path().join("view-source.duckdb");
    let connection = duckdb::Connection::open(&source_path).unwrap();
    connection
        .execute_batch(
            "CREATE SCHEMA app;
         CREATE TABLE main.base (id INTEGER);
         CREATE VIEW main.z_base AS SELECT id FROM main.base;
         CREATE VIEW app.middle AS SELECT id FROM z_base;
         CREATE VIEW main.a_top AS WITH local_rows AS (SELECT id FROM app.middle)
             SELECT id FROM local_rows;
         CREATE VIEW main.a_shadow AS WITH z_base AS (SELECT id FROM main.z_base)
             SELECT id FROM z_base;
         CREATE VIEW main.b_shadow AS WITH z_base AS (SELECT id FROM main.base),
             local_rows AS (SELECT id FROM z_base) SELECT id FROM local_rows;
         CREATE VIEW main.c_shadow AS SELECT * FROM
             (WITH z_base AS (SELECT id FROM main.base) SELECT id FROM z_base) nested;",
        )
        .unwrap();
    drop(connection);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let preview = registry
        .read_source(&system.file_source(source_path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    let script =
        er_diagrams::test_support::ddl::generate(&schema, system, IdentifierQuoting::WhenNeeded)
            .unwrap();
    let views = generate(
        &schema,
        system,
        &ObjectScript::Views,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    for sql in [&script, &views] {
        assert!(
            sql.find("z_base AS").unwrap() < sql.find("middle AS").unwrap(),
            "{sql}"
        );
        assert!(
            sql.find("middle AS").unwrap() < sql.find("a_top AS").unwrap(),
            "{sql}"
        );
        assert!(
            sql.find("z_base AS SELECT").unwrap() < sql.find("a_shadow AS").unwrap(),
            "{sql}"
        );
    }
    let target = dir.path().join("view-target.duckdb");
    er_diagrams::test_support::dbms::duckdb::round_trip::create_and_verify(
        &target,
        &schema,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    let replay = duckdb::Connection::open(&target).unwrap();
    replay.prepare("SELECT * FROM main.a_top").unwrap();
    replay.prepare("SELECT * FROM main.a_shadow").unwrap();
    replay.prepare("SELECT * FROM main.b_shadow").unwrap();
    replay.prepare("SELECT * FROM main.c_shadow").unwrap();
    let view_only = duckdb::Connection::open_in_memory().unwrap();
    view_only
        .execute_batch("CREATE SCHEMA app; CREATE TABLE main.base (id INTEGER)")
        .unwrap();
    view_only.execute_batch(&views).unwrap();
    view_only.prepare("SELECT * FROM main.a_top").unwrap();
    view_only.prepare("SELECT * FROM main.a_shadow").unwrap();
}

#[test]
fn dependent_views_report_unresolvable_or_cyclic_definitions() {
    use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
    use er_diagrams::test_support::diagram::models::{DatabaseView, Schema};

    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let view = |name: &str, sql: &str| DatabaseView {
        name: name.split_once('.').unwrap().1.into(),
        schema_name: Some(name.split_once('.').unwrap().0.into()),
        definition: Some(sql.into()),
        postgres_materialized: None, sql_server: None,
        triggers: Vec::new(),
    };
    schema.views = vec![
        view("main.a", "CREATE VIEW main.a AS SELECT * FROM main.b"),
        view("main.b", "CREATE VIEW main.b AS SELECT * FROM main.a"),
    ];
    let script = |schema: &Schema| {
        generate(
            schema,
            system,
            &ObjectScript::Views,
            IdentifierQuoting::WhenNeeded,
        )
    };
    assert!(script(&schema).unwrap_err().contains("cyclic"));
    assert!(
        er_diagrams::test_support::ddl::generate(&schema, system, IdentifierQuoting::WhenNeeded)
            .unwrap_err()
            .contains("cyclic")
    );
    schema.views.pop();
    assert!(script(&schema).unwrap_err().contains("not in the model"));
    schema.views[0].definition = None;
    assert!(script(&schema).unwrap_err().contains("unavailable"));
    schema.views[0].definition =
        Some("CREATE VIEW main.a AS SELECT * FROM read_csv('x.csv')".into());
    assert!(script(&schema).unwrap_err().contains("cannot be resolved"));
    schema.views[0].definition =
        Some("CREATE VIEW main.a AS WITH a AS (SELECT 1) SELECT * FROM a".into());
    assert!(script(&schema).is_ok());
    schema.views[0].definition =
        Some("CREATE VIEW main.a AS WITH a AS (SELECT * FROM a) SELECT * FROM a".into());
    assert!(
        script(&schema)
            .unwrap_err()
            .contains("shadows a modeled view")
    );
    schema.views[0].definition = Some(
        "CREATE VIEW main.a AS WITH first AS (SELECT * FROM a), a AS (SELECT 1) SELECT * FROM first"
            .into(),
    );
    assert!(
        script(&schema)
            .unwrap_err()
            .contains("shadows a modeled view")
    );
    schema.views[0].definition = Some(
        "CREATE VIEW main.a AS WITH RECURSIVE a AS (SELECT 1 AS id UNION ALL SELECT id + 1 FROM a WHERE id < 3) SELECT * FROM a"
            .into(),
    );
    assert!(
        script(&schema)
            .unwrap_err()
            .contains("shadows a modeled view")
    );
    schema.views[0].definition = Some("CREATE VIEW main.wrong AS SELECT 1".into());
    assert!(script(&schema).unwrap_err().contains("different view"));
    schema.views[0].definition = Some("SELECT 1".into());
    assert!(script(&schema).unwrap_err().contains("CREATE VIEW"));
    schema.views[0].definition = Some("CREATE VIEW main.a AS SELECT * FROM b".into());
    schema
        .views
        .push(view("other.b", "CREATE VIEW other.b AS SELECT 1"));
    schema
        .views
        .push(view("main.b", "CREATE VIEW main.b AS SELECT 1"));
    assert!(script(&schema).unwrap_err().contains("search path"));
    schema.views[0].definition = Some("CREATE VIEW main.a AS SELECT * FROM main.a".into());
    assert!(script(&schema).unwrap_err().contains("cyclic"));
    schema.views[0].definition = Some("CREATE VIEW main.a AS SELECT * FROM db.main.b".into());
    assert!(
        script(&schema)
            .unwrap_err()
            .contains("unsupported reference")
    );
}

#[test]
fn imports_tables_views_keys_and_database_source() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.duckdb");
    let connection = duckdb::Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE parent (id INTEGER PRIMARY KEY, label VARCHAR);
             CREATE TABLE child (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES parent(id));
             INSERT INTO parent VALUES (1, 'sample');
             CREATE VIEW parent_view AS SELECT id, label FROM parent;",
        )
        .unwrap();
    drop(connection);

    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = registry
        .get(Dbms::DuckDb)
        .file_source(path.clone())
        .unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    preview.require_complete().unwrap();
    assert_eq!(preview.tables.len(), 2);
    assert_eq!(preview.links.len(), 1);
    assert_eq!(preview.views.len(), 1);
    assert!(
        preview
            .tables
            .iter()
            .find(|table| table.schema_name.as_deref() == Some("main") && table.name == "parent")
            .unwrap()
            .columns[0]
            .primary_key
    );
    let physical = physical_schema(&preview).unwrap();
    assert_eq!(physical.tables.len(), 2);
    assert_eq!(physical.views.len(), 1);
    let saved = serde_json::to_string(&source).unwrap();
    assert_eq!(
        serde_json::from_str::<er_diagrams::test_support::diagram::models::DatabaseSource>(&saved)
            .unwrap(),
        source
    );

    let mut backend = registry
        .get(Dbms::DuckDb)
        .query_backend(&source, None)
        .unwrap();
    backend.connect().unwrap();
    let result = backend.execute("SELECT id, label FROM parent");
    assert!(!result.failed, "{}", result.message);
    assert_eq!(result.sets[0].rows, vec![vec!["1", "sample"]]);
    assert_eq!(
        er_diagrams::test_support::dbms::query::count_table_rows(
            backend.as_mut(),
            registry.get(Dbms::DuckDb),
            Some("main"),
            "parent"
        )
        .unwrap(),
        1
    );
    backend.close();

    let missing = dir.path().join("missing.duckdb");
    let source = registry
        .get(Dbms::DuckDb)
        .file_source(missing.clone())
        .unwrap();
    assert!(registry.read_source(&source, None).is_err());
    assert!(!missing.exists());
}

#[test]
fn scripts_and_replays_modeled_table_constraints() {
    let dir = tempfile::tempdir().unwrap();
    let source_path = dir.path().join("script-source.duckdb");
    let connection = duckdb::Connection::open(&source_path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE parent (id INTEGER PRIMARY KEY, label VARCHAR NOT NULL);
             CREATE TABLE child (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES parent(id));",
        )
        .unwrap();
    drop(connection);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let source = system.file_source(source_path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    let script =
        er_diagrams::test_support::ddl::generate(&schema, system, IdentifierQuoting::WhenNeeded)
            .unwrap();
    let replay_path = dir.path().join("script-replay.duckdb");
    let replay = duckdb::Connection::open(&replay_path).unwrap();
    replay
        .execute_batch(
            &script
                .lines()
                .filter(|line| !line.starts_with("--"))
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap_or_else(|error| panic!("{script}: {error}"));
    drop(replay);
    let replay_source = system.file_source(replay_path).unwrap();
    let replayed = registry.read_source(&replay_source, None).unwrap();
    replayed.require_complete().unwrap();
    assert_eq!(replayed.tables.len(), 2);
    assert_eq!(replayed.links.len(), 1);
}

#[test]
fn imports_and_scripts_defaults_unique_and_check_constraints() {
    let dir = tempfile::tempdir().unwrap();
    let source_path = dir.path().join("constraints.duckdb");
    let connection = duckdb::Connection::open(&source_path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE example (
                id INTEGER,
                code VARCHAR DEFAULT 'seed',
                score INTEGER,
                CONSTRAINT example_code_unique UNIQUE (code),
                CONSTRAINT example_score_check CHECK (score >= 0)
             )",
        )
        .unwrap();
    drop(connection);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let source = system.file_source(source_path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    let script =
        er_diagrams::test_support::ddl::generate(&schema, system, IdentifierQuoting::WhenNeeded)
            .unwrap();
    assert!(script.contains("DEFAULT 'seed'"));
    assert!(script.contains("UNIQUE (code)"), "{script}");
    assert!(script.contains("CHECK ((score >= 0))"), "{script}");
    let mut renamed_check_column = schema.clone();
    renamed_check_column.tables[0].columns[2].name = "renamed_score".into();
    assert!(
        er_diagrams::test_support::ddl::script_tables(
            &renamed_check_column,
            system,
            IdentifierQuoting::WhenNeeded,
        )
        .is_err()
    );
    let replay_path = dir.path().join("constraints-replay.duckdb");
    let replay = duckdb::Connection::open(&replay_path).unwrap();
    replay
        .execute_batch(
            &script
                .lines()
                .filter(|line| !line.starts_with("--"))
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap_or_else(|error| panic!("{script}: {error}"));
    let value: String = replay
        .query_row(
            "INSERT INTO example (id, score) VALUES (1, 2) RETURNING code",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(value, "seed");
    assert!(
        replay
            .execute(
                "INSERT INTO example (id, code, score) VALUES (2, 'other', -1)",
                []
            )
            .is_err()
    );
    assert!(
        replay
            .execute(
                "INSERT INTO example (id, code, score) VALUES (3, 'seed', 2)",
                []
            )
            .is_err()
    );
}

#[test]
fn imports_and_scripts_explicit_indexes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.duckdb");
    let connection = duckdb::Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE example (name VARCHAR, other INTEGER);
             CREATE INDEX example_idx ON example(name);
             CREATE UNIQUE INDEX example_composite ON example(name, other)",
        )
        .unwrap();
    drop(connection);

    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = registry.get(Dbms::DuckDb).file_source(path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    let system = registry.get(Dbms::DuckDb);
    let script = er_diagrams::test_support::ddl::script_tables(
        &schema,
        system,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        script.contains("CREATE INDEX example_idx ON main.example (name);"),
        "{script}"
    );
    let mut renamed_table = schema.clone();
    renamed_table.tables[0].name = "renamed".into();
    assert!(
        er_diagrams::test_support::ddl::script_tables(
            &renamed_table,
            system,
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap()
        .contains("ON main.renamed")
    );
    let mut renamed_column = schema.clone();
    renamed_column.tables[0].columns[0].name = "renamed".into();
    let renamed_script = er_diagrams::test_support::ddl::script_tables(
        &renamed_column,
        system,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        renamed_script.contains("CREATE INDEX example_idx ON main.example (renamed);"),
        "{renamed_script}"
    );
    assert!(
        renamed_script
            .contains("CREATE UNIQUE INDEX example_composite ON main.example (renamed, other);"),
        "{renamed_script}"
    );
    let renamed_target = dir.path().join("renamed-index.duckdb");
    er_diagrams::test_support::dbms::duckdb::round_trip::create_and_verify(
        &renamed_target,
        &renamed_column,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    let mut deleted_column = schema.clone();
    deleted_column.tables[0].columns.remove(0);
    assert!(
        er_diagrams::test_support::ddl::script_tables(
            &deleted_column,
            system,
            IdentifierQuoting::WhenNeeded,
        )
        .is_err()
    );
    let mut legacy = schema.clone();
    legacy.tables[0]
        .native
        .as_mut()
        .unwrap()
        .original_columns
        .clear();
    assert!(
        er_diagrams::test_support::ddl::script_tables(
            &legacy,
            system,
            IdentifierQuoting::WhenNeeded,
        )
        .is_ok()
    );
    let replay_path = dir.path().join("index-replay.duckdb");
    let replay = duckdb::Connection::open(&replay_path).unwrap();
    replay
        .execute_batch(
            &script
                .lines()
                .filter(|line| !line.starts_with("--"))
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap_or_else(|error| panic!("{script}: {error}"));
    drop(replay);
    let replay_source = system.file_source(replay_path).unwrap();
    let replayed = registry.read_source(&replay_source, None).unwrap();
    replayed.require_complete().unwrap();
    assert!(
        replayed.table_definitions[0]
            .indexes
            .iter()
            .any(|index| index.name == "example_idx")
    );
}

#[test]
fn imports_and_scripts_expression_indexes_when_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("expression-index.duckdb");
    let connection = duckdb::Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE example (name VARCHAR);
             CREATE INDEX example_lower_idx ON example (lower(name));",
        )
        .unwrap();
    drop(connection);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let source = system.file_source(path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    let script = er_diagrams::test_support::ddl::script_tables(
        &schema,
        system,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    let replay_path = dir.path().join("expression-index-replay.duckdb");
    let replay = duckdb::Connection::open(&replay_path).unwrap();
    replay
        .execute_batch(
            &script
                .lines()
                .filter(|line| !line.starts_with("--"))
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap_or_else(|error| panic!("{script}: {error}"));
    let count: i64 = replay
        .query_row(
            "SELECT count(*) FROM duckdb_indexes() WHERE index_name = 'example_lower_idx'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
    let mut renamed = schema;
    renamed.tables[0].columns[0].name = "renamed".into();
    assert!(
        er_diagrams::test_support::ddl::script_tables(
            &renamed,
            system,
            IdentifierQuoting::WhenNeeded,
        )
        .is_err()
    );
}

#[test]
fn creates_a_new_file_and_verifies_the_full_model_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let source_path = dir.path().join("round-trip-source.duckdb");
    let connection = duckdb::Connection::open(&source_path).unwrap();
    connection
        .execute_batch(
            "CREATE SCHEMA app;
             CREATE SEQUENCE app.ids START 10 INCREMENT 2 MINVALUE 1 MAXVALUE 99 CYCLE;
             CREATE TABLE app.parent (
                 id INTEGER PRIMARY KEY,
                 code VARCHAR UNIQUE,
                 score INTEGER DEFAULT 3 CHECK (score >= 0)
             );
             CREATE TABLE app.child (
                 id INTEGER PRIMARY KEY,
                 parent_code VARCHAR REFERENCES parent(code)
             );
             CREATE INDEX parent_score_idx ON app.parent(score);
             CREATE INDEX parent_code_lower_idx ON app.parent (lower(code));
             CREATE VIEW app.parent_view AS SELECT id, code FROM app.parent;
             COMMENT ON TABLE app.parent IS 'parent''s table';
             COMMENT ON COLUMN app.parent.code IS 'external code';",
        )
        .unwrap();
    drop(connection);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let source = system.file_source(source_path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    let target_path = dir.path().join("round-trip-target.duckdb");
    er_diagrams::test_support::dbms::duckdb::round_trip::create_and_verify(
        &target_path,
        &schema,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(target_path.is_file());
    let mut designed_model = schema.clone();
    for table in &mut designed_model.tables {
        table.native = None;
    }
    designed_model.views.clear();
    designed_model.sequences.clear();
    let designed_target = dir.path().join("designed-model.duckdb");
    er_diagrams::test_support::dbms::duckdb::round_trip::create_and_verify(
        &designed_target,
        &designed_model,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        er_diagrams::test_support::dbms::duckdb::round_trip::create_and_verify(
            &target_path,
            &schema,
            IdentifierQuoting::WhenNeeded,
        )
        .is_err()
    );
    assert!(target_path.is_file());
}

#[test]
fn concurrent_creations_never_overwrite_the_winning_database() {
    let dir = tempfile::tempdir().unwrap();
    let source_path = dir.path().join("source.duckdb");
    let source = duckdb::Connection::open(&source_path).unwrap();
    source
        .execute_batch("CREATE TABLE example (id INTEGER PRIMARY KEY)")
        .unwrap();
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let preview = registry
        .read_source(&system.file_source(source_path).unwrap(), None)
        .unwrap();
    let schema = physical_schema(&preview).unwrap();
    let mut other_schema = schema.clone();
    other_schema.tables[0].name = "other".into();
    let target = dir.path().join("target.duckdb");
    let barrier = std::sync::Barrier::new(2);
    let results = std::thread::scope(|scope| {
        let run = |schema: &_| {
            barrier.wait();
            er_diagrams::test_support::dbms::duckdb::round_trip::create_and_verify(
                &target,
                schema,
                IdentifierQuoting::WhenNeeded,
            )
        };
        let schema_ref = &schema;
        let other_schema_ref = &other_schema;
        let first = scope.spawn(move || run(schema_ref));
        let second = scope.spawn(move || run(other_schema_ref));
        [first.join().unwrap(), second.join().unwrap()]
    });
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    let error = results
        .iter()
        .find_map(|result| result.as_ref().err())
        .unwrap();
    assert!(error.contains("already exists"), "{error}");
    let preview = registry
        .read_source(&system.file_source(target).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let winner = if results[0].is_ok() {
        "example"
    } else {
        "other"
    };
    assert_eq!(preview.tables[0].name, winner);
    assert_eq!(preview.tables[0].schema_name.as_deref(), Some("main"));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn failed_creation_preserves_existing_files_and_removes_staging() {
    let dir = tempfile::tempdir().unwrap();
    let source_path = dir.path().join("source.duckdb");
    let connection = duckdb::Connection::open(&source_path).unwrap();
    connection
        .execute_batch("CREATE TABLE example (id INTEGER)")
        .unwrap();
    drop(connection);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let preview = registry
        .read_source(&system.file_source(source_path).unwrap(), None)
        .unwrap();
    let schema = physical_schema(&preview).unwrap();
    let existing = dir.path().join("existing.duckdb");
    std::fs::write(&existing, b"existing file").unwrap();
    let error = er_diagrams::test_support::dbms::duckdb::round_trip::create_and_verify(
        &existing,
        &schema,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap_err();
    assert!(error.contains("already exists"), "{error}");
    assert_eq!(std::fs::read(&existing).unwrap(), b"existing file");
    let wal_target = dir.path().join("wal-target.duckdb");
    let wal = dir.path().join("wal-target.duckdb.wal");
    std::fs::write(&wal, b"existing log").unwrap();
    let error = er_diagrams::test_support::dbms::duckdb::round_trip::create_and_verify(
        &wal_target,
        &schema,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap_err();
    assert!(error.contains("existing write-ahead log"), "{error}");
    assert!(!wal_target.exists());
    assert_eq!(std::fs::read(&wal).unwrap(), b"existing log");

    let mut invalid_schema = schema;
    invalid_schema
        .views
        .push(er_diagrams::test_support::diagram::models::DatabaseView {
            name: "bad".into(),
            schema_name: Some("main".into()),
            definition: Some("CREATE VIEW main.bad AS SELECT missing_function(1)".into()),
            postgres_materialized: None, sql_server: None,
            triggers: Vec::new(),
        });
    let missing = dir.path().join("failed.duckdb");
    let error = er_diagrams::test_support::dbms::duckdb::round_trip::create_and_verify(
        &missing,
        &invalid_schema,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap_err();
    assert!(error.contains("Could not write"), "{error}");
    assert!(!missing.exists());
    assert_eq!(std::fs::read(&existing).unwrap(), b"existing file");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 3);
}

#[test]
fn generated_columns_are_imported_and_scripted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("generated.duckdb");
    let connection = duckdb::Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE generated (base INTEGER, calculated INTEGER GENERATED ALWAYS AS (base + 1));",
        )
        .unwrap();
    drop(connection);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::DuckDb);
    let source = system.file_source(path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    preview.require_complete().unwrap();
    let schema = physical_schema(&preview).unwrap();
    let script = er_diagrams::test_support::ddl::script_tables(
        &schema,
        system,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(script.contains("GENERATED ALWAYS AS"));
    let mut renamed_source = schema.clone();
    renamed_source.tables[0].columns[0].name = "renamed_base".into();
    assert!(
        er_diagrams::test_support::ddl::script_tables(
            &renamed_source,
            system,
            IdentifierQuoting::WhenNeeded,
        )
        .is_err()
    );
    let target_path = dir.path().join("generated-round-trip.duckdb");
    er_diagrams::test_support::dbms::duckdb::round_trip::create_and_verify(
        &target_path,
        &schema,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
}
