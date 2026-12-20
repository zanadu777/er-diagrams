use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::{Execute, Queryable};

#[test]
fn column_defaults_can_be_scripted_separately() {
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let path = dir.path().join("defaults.fdb");
    let replay_path = dir.path().join("defaults-replay.fdb");
    for path in [&path, &replay_path] {
        drop(
            rsfbclient::builder_native()
                .with_dyn_load(library.to_str().unwrap())
                .with_embedded()
                .user("SYSDBA")
                .db_name(path.to_str().unwrap())
                .create_database()
                .unwrap(),
        );
    }
    let mut source = er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
    for sql in [
        "CREATE DOMAIN DOM_NUM AS INTEGER DEFAULT 9",
        "CREATE TABLE \"Mixed Table\" (ID INTEGER PRIMARY KEY, \"Mixed Col\" INTEGER DEFAULT 7, OVERRIDE_COL DOM_NUM DEFAULT 12, INHERITED DOM_NUM)",
        "CREATE TABLE OTHER_TABLE (ID INTEGER PRIMARY KEY, VAL INTEGER DEFAULT 4)",
        "CREATE TABLE EMPTY_TABLE (ID INTEGER PRIMARY KEY)",
    ] {
        source
            .execute(sql, ())
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let table = schema
        .tables
        .iter()
        .find(|table| table.name == "Mixed Table")
        .unwrap()
        .id;
    let empty = schema
        .tables
        .iter()
        .find(|table| table.name == "EMPTY_TABLE")
        .unwrap()
        .id;
    let one = generate(
        &schema,
        system,
        &ObjectScript::Default(table, "Mixed Col".into()),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        one.contains("ALTER TABLE \"Mixed Table\" ALTER COLUMN \"Mixed Col\" SET DEFAULT 7;"),
        "{one}"
    );
    assert!(!one.contains("OVERRIDE_COL"));
    let group = generate(
        &schema,
        system,
        &ObjectScript::Defaults(Some(table)),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        group.contains("ALTER COLUMN OVERRIDE_COL SET DEFAULT 12;"),
        "{group}"
    );
    assert!(!group.contains("INHERITED"));
    assert!(!group.contains("OTHER_TABLE"));
    let all = generate(
        &schema,
        system,
        &ObjectScript::Defaults(None),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        all.contains("ALTER TABLE OTHER_TABLE ALTER COLUMN VAL SET DEFAULT 4;"),
        "{all}"
    );
    for object in [
        ObjectScript::Defaults(Some(empty)),
        ObjectScript::Defaults(Some(u64::MAX)),
        ObjectScript::Default(table, "MISSING".into()),
    ] {
        assert!(generate(&schema, system, &object, IdentifierQuoting::WhenNeeded).is_err());
    }
    let mut replay =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
    for sql in [
        "CREATE DOMAIN DOM_NUM AS INTEGER DEFAULT 9",
        "CREATE TABLE \"Mixed Table\" (ID INTEGER PRIMARY KEY, \"Mixed Col\" INTEGER, OVERRIDE_COL DOM_NUM, INHERITED DOM_NUM)",
        "CREATE TABLE OTHER_TABLE (ID INTEGER PRIMARY KEY, VAL INTEGER)",
    ] {
        replay
            .execute(sql, ())
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    let ddl = all
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
    for statement in ddl.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        replay
            .execute(statement, ())
            .unwrap_or_else(|e| panic!("{statement}: {e}"));
    }
    replay
        .execute("INSERT INTO \"Mixed Table\" (ID) VALUES (1)", ())
        .unwrap();
    let result: Option<(i32, i32, i32)> = replay
        .query_first(
            "SELECT \"Mixed Col\", OVERRIDE_COL, INHERITED FROM \"Mixed Table\" WHERE ID = 1",
            (),
        )
        .unwrap();
    assert_eq!(result, Some((7, 12, 9)));
    let mut renamed = schema.clone();
    let col = renamed
        .tables
        .iter_mut()
        .find(|t| t.id == table)
        .unwrap()
        .columns
        .iter_mut()
        .find(|c| c.name == "Mixed Col")
        .unwrap();
    col.name = "Renamed Col".into();
    let renamed_script = generate(
        &renamed,
        system,
        &ObjectScript::Default(table, "Mixed Col".into()),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(renamed_script.contains("ALTER COLUMN \"Renamed Col\" SET DEFAULT 7;"));
    renamed
        .tables
        .iter_mut()
        .find(|t| t.id == table)
        .unwrap()
        .columns
        .iter_mut()
        .find(|c| c.name == "Renamed Col")
        .unwrap()
        .data_type = "SMALLINT".into();
    assert!(
        generate(
            &renamed,
            system,
            &ObjectScript::Default(table, "Mixed Col".into()),
            IdentifierQuoting::WhenNeeded
        )
        .unwrap_err()
        .contains("type")
    );
    let mut invalid = schema.clone();
    invalid
        .tables
        .iter_mut()
        .find(|t| t.id == table)
        .unwrap()
        .native
        .as_mut()
        .unwrap()
        .columns
        .get_mut("Mixed Col")
        .unwrap()
        .default
        .as_mut()
        .unwrap()
        .1 = " ".into();
    assert!(
        generate(
            &invalid,
            system,
            &ObjectScript::Defaults(Some(table)),
            IdentifierQuoting::WhenNeeded
        )
        .unwrap_err()
        .contains("missing")
    );
    let mut generated = schema.clone();
    generated
        .tables
        .iter_mut()
        .find(|t| t.id == table)
        .unwrap()
        .native
        .as_mut()
        .unwrap()
        .columns
        .get_mut("Mixed Col")
        .unwrap()
        .identity = Some("GENERATED ALWAYS AS IDENTITY".into());
    assert!(
        generate(
            &generated,
            system,
            &ObjectScript::Default(table, "Mixed Col".into()),
            IdentifierQuoting::WhenNeeded
        )
        .unwrap_err()
        .contains("identity")
    );
    let mut deleted = schema.clone();
    deleted
        .tables
        .iter_mut()
        .find(|t| t.id == table)
        .unwrap()
        .columns
        .retain(|c| c.name != "Mixed Col");
    assert!(
        generate(
            &deleted,
            system,
            &ObjectScript::Default(table, "Mixed Col".into()),
            IdentifierQuoting::WhenNeeded
        )
        .is_err()
    );
    let mut unsupported = schema.clone();
    unsupported
        .tables
        .iter_mut()
        .find(|t| t.id == table)
        .unwrap()
        .native
        .as_mut()
        .unwrap()
        .unsupported
        .push("missing source".into());
    assert!(
        generate(
            &unsupported,
            system,
            &ObjectScript::Defaults(Some(table)),
            IdentifierQuoting::WhenNeeded
        )
        .unwrap_err()
        .contains("missing source")
    );
}
