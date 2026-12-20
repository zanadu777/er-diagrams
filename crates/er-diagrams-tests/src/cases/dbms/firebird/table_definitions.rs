#[cfg(all(windows, target_arch = "x86_64"))]
use super::table;
#[cfg(all(windows, target_arch = "x86_64"))]
use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
#[cfg(all(windows, target_arch = "x86_64"))]
use er_diagrams::test_support::diagram::models::{Dbms, Schema};

#[test]
fn firebird_table_sql_security_metadata_serialization() {
    use er_diagrams::test_support::ddl::metadata::TableDefinition;
    let legacy = serde_json::to_value(TableDefinition::default()).unwrap();
    assert!(legacy.get("sql_security_definer").is_none());
    let restored: TableDefinition = serde_json::from_value(legacy).unwrap();
    assert_eq!(restored.sql_security_definer, None);
    for mode in [Some(false), Some(true)] {
        let metadata = TableDefinition {
            sql_security_definer: mode,
            ..Default::default()
        };
        let encoded = serde_json::to_string(&metadata).unwrap();
        let decoded: TableDefinition = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded.sql_security_definer, mode);
    }
}

#[test]
#[cfg(all(windows, target_arch = "x86_64"))]
fn firebird_constraint_indexes_round_trip() {
    use rsfbclient::{Execute, Queryable};
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let source_path = dir.path().join("constraint-source.fdb");
    let replay_path = dir.path().join("constraint-replay.fdb");
    for path in [&source_path, &replay_path] {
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
    let mut source =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&source_path).unwrap();
    source.execute(
        "CREATE TABLE PARENT_KEYS (ID INTEGER NOT NULL, CODE INTEGER, ALT INTEGER, CONSTRAINT PK_PARENT PRIMARY KEY (ID) USING DESCENDING INDEX \"Pk_Index\", CONSTRAINT UQ_CODE UNIQUE (CODE) USING INDEX IX_CODE, UNIQUE (ALT) USING DESCENDING INDEX IX_ALT)",
        (),
    ).unwrap();
    source.execute(
        "CREATE TABLE CHILD_KEYS (ID INTEGER PRIMARY KEY, PARENT_ID INTEGER, CONSTRAINT FK_PARENT FOREIGN KEY (PARENT_ID) REFERENCES PARENT_KEYS (ID) ON DELETE CASCADE USING DESCENDING INDEX \"Fk_Index\")",
        (),
    ).unwrap();
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(source_path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let imported = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let imported: Schema =
        serde_json::from_str(&serde_json::to_string(&imported).unwrap()).unwrap();
    let script = system
        .script_tables(&imported, None, IdentifierQuoting::WhenNeeded)
        .unwrap();
    for expected in [
        "PRIMARY KEY (ID) USING DESCENDING INDEX \"Pk_Index\"",
        "UNIQUE (CODE) USING INDEX IX_CODE",
        "UNIQUE (ALT) USING DESCENDING INDEX IX_ALT",
        "ON DELETE CASCADE USING DESCENDING INDEX \"Fk_Index\"",
    ] {
        assert!(script.contains(expected), "Missing {expected}:\n{script}");
    }
    let ddl = script
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut replay =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
    for statement in ddl.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        replay
            .execute(statement, ())
            .unwrap_or_else(|error| panic!("DDL failed:\n{statement}\n{error}"));
    }
    let indexes: Vec<(String, String, i32)> = replay.query(
        "SELECT TRIM(rc.RDB$CONSTRAINT_NAME), TRIM(i.RDB$INDEX_NAME), COALESCE(i.RDB$INDEX_TYPE,0) FROM RDB$RELATION_CONSTRAINTS rc JOIN RDB$INDICES i ON i.RDB$INDEX_NAME=rc.RDB$INDEX_NAME WHERE rc.RDB$CONSTRAINT_NAME IN ('PK_PARENT', 'UQ_CODE', 'FK_PARENT') ORDER BY rc.RDB$CONSTRAINT_NAME",
        (),
    ).unwrap();
    assert_eq!(
        indexes,
        vec![
            ("FK_PARENT".into(), "Fk_Index".into(), 1),
            ("PK_PARENT".into(), "Pk_Index".into(), 1),
            ("UQ_CODE".into(), "IX_CODE".into(), 0)
        ]
    );
    let alt_index: Option<(i32,)> = replay
        .query_first(
            "SELECT COALESCE(RDB$INDEX_TYPE,0) FROM RDB$INDICES WHERE RDB$INDEX_NAME='IX_ALT'",
            (),
        )
        .unwrap();
    assert_eq!(alt_index, Some((1,)));
}

#[test]
#[cfg(all(windows, target_arch = "x86_64"))]
fn firebird_column_clauses_round_trip() {
    use rsfbclient::{Execute, Queryable};
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let source_path = dir.path().join("clauses-source.fdb");
    let replay_path = dir.path().join("clauses-replay.fdb");
    for path in [&source_path, &replay_path] {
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
    let mut source =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&source_path).unwrap();
    source
        .execute(
            "CREATE DOMAIN DOM_TEXT AS VARCHAR(20) CHARACTER SET UTF8 DEFAULT 'domain' NOT NULL CHECK (CHAR_LENGTH(VALUE) > 0) COLLATE UNICODE_CI",
            (),
        )
        .unwrap();
    source
        .execute(
            "CREATE TABLE CLAUSES (ID INTEGER PRIMARY KEY, LABEL VARCHAR(20) CHARACTER SET UTF8 DEFAULT 'text' NOT NULL COLLATE UNICODE_CI, DOMAIN_LABEL DOM_TEXT DEFAULT 'override' COLLATE UNICODE)",
            (),
        )
        .unwrap();
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(source_path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let imported = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let script = system
        .script_tables(
            &imported,
            Some(table(&imported, "CLAUSES").id),
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap();
    let ddl = script
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut replay =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
    for statement in ddl.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        replay
            .execute(statement, ())
            .unwrap_or_else(|error| panic!("DDL failed:\n{ddl}\n{error}"));
    }
    replay
        .execute("INSERT INTO CLAUSES (ID) VALUES (1)", ())
        .unwrap();
    let values: Option<(String, String)> = replay
        .query_first("SELECT LABEL, DOMAIN_LABEL FROM CLAUSES WHERE ID = 1", ())
        .unwrap();
    assert_eq!(values, Some(("text".into(), "override".into())));
    assert!(
        replay
            .execute("INSERT INTO CLAUSES (ID, LABEL) VALUES (2, NULL)", ())
            .is_err()
    );
    assert!(
        replay
            .execute("INSERT INTO CLAUSES (ID, DOMAIN_LABEL) VALUES (3, '')", ())
            .is_err()
    );
    drop(replay);
    let replay_preview = registry
        .read_source(&system.file_source(replay_path).unwrap(), None)
        .unwrap();
    let label = replay_preview
        .table_definitions
        .iter()
        .find(|table| table.original_name == "CLAUSES")
        .unwrap()
        .columns
        .get("LABEL")
        .unwrap();
    assert_eq!(
        label.default.as_ref().map(|(_, value)| value.as_str()),
        Some("'text'")
    );
    assert_eq!(label.collation.as_deref(), Some("UNICODE_CI"));
    let domain_label = replay_preview
        .table_definitions
        .iter()
        .find(|table| table.original_name == "CLAUSES")
        .unwrap()
        .columns
        .get("DOMAIN_LABEL")
        .unwrap();
    assert_eq!(
        domain_label
            .default
            .as_ref()
            .map(|(_, value)| value.as_str()),
        Some("'override'")
    );
    assert_eq!(domain_label.collation.as_deref(), Some("UNICODE"));
    let domain = replay_preview
        .catalog
        .domains
        .iter()
        .find(|domain| domain.name == "DOM_TEXT")
        .unwrap();
    assert_eq!(domain.default.as_deref(), Some("'domain'"));
    assert!(domain.not_null);
    assert_eq!(domain.collation.as_deref(), Some("UNICODE_CI"));
    assert_eq!(domain.checks[0].1, "CHAR_LENGTH(VALUE) > 0");
    assert!(
        !replay_preview
            .tables
            .iter()
            .find(|table| table.name == "CLAUSES")
            .unwrap()
            .columns
            .iter()
            .find(|column| column.name == "LABEL")
            .unwrap()
            .nullable
    );
}

#[test]
#[cfg(all(windows, target_arch = "x86_64"))]
fn firebird_table_sql_security_round_trip() {
    use rsfbclient::Execute;
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let source_path = dir.path().join("security-source.fdb");
    let replay_path = dir.path().join("security-replay.fdb");
    for path in [&source_path, &replay_path] {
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
    let mut source =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&source_path).unwrap();
    for statement in [
        "CREATE TABLE T_DEFAULT (ID INTEGER)",
        "CREATE TABLE T_DEFINER (ID INTEGER) SQL SECURITY DEFINER",
        "CREATE TABLE T_INVOKER (ID INTEGER) SQL SECURITY INVOKER",
        "CREATE GLOBAL TEMPORARY TABLE T_TEMP (ID INTEGER) ON COMMIT PRESERVE ROWS",
        "ALTER TABLE T_TEMP ALTER SQL SECURITY DEFINER",
    ] {
        source.execute(statement, ()).unwrap();
    }
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(source_path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    let imported = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let mut replay =
        er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
    for (name, expected) in [
        ("T_DEFAULT", None),
        ("T_DEFINER", Some(true)),
        ("T_INVOKER", Some(false)),
        ("T_TEMP", Some(true)),
    ] {
        let metadata = preview
            .table_definitions
            .iter()
            .find(|table| table.original_name == name)
            .unwrap();
        assert_eq!(metadata.sql_security_definer, expected, "{name}");
        let script = system
            .script_tables(
                &imported,
                Some(table(&imported, name).id),
                IdentifierQuoting::WhenNeeded,
            )
            .unwrap();
        let ddl = script
            .lines()
            .filter(|line| !line.starts_with("--"))
            .collect::<Vec<_>>()
            .join("\n");
        for statement in ddl.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            replay
                .execute(statement, ())
                .unwrap_or_else(|error| panic!("{name}: {ddl}\n{error}"));
        }
    }
    drop(replay);
    let replay = registry
        .read_source(&system.file_source(replay_path).unwrap(), None)
        .unwrap();
    for (name, expected) in [
        ("T_DEFAULT", None),
        ("T_DEFINER", Some(true)),
        ("T_INVOKER", Some(false)),
        ("T_TEMP", Some(true)),
    ] {
        let metadata = replay
            .table_definitions
            .iter()
            .find(|table| table.original_name == name)
            .unwrap();
        assert_eq!(metadata.sql_security_definer, expected, "{name}");
    }
}

#[test]
#[cfg(all(windows, target_arch = "x86_64"))]
fn firebird_temporary_table_lifetimes_round_trip() {
    use rsfbclient::{Execute, Queryable};
    let dir = tempfile::tempdir().unwrap();
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    for version in ["2.5", "5"] {
        let source_path = dir.path().join(format!("gtt-source-{version}.fdb"));
        let replay_path = dir.path().join(format!("gtt-replay-{version}.fdb"));
        if version == "2.5" {
            let fixture = include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb");
            std::fs::write(&source_path, fixture).unwrap();
            std::fs::write(&replay_path, fixture).unwrap();
        } else {
            let library = std::env::current_exe()
                .unwrap()
                .parent()
                .unwrap()
                .join("firebird")
                .join("5")
                .join("fbclient.dll");
            for path in [&source_path, &replay_path] {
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
        }
        let mut connection =
            er_diagrams::test_support::dbms::firebird::embedded::connect(&source_path).unwrap();
        for (name, lifetime) in [("GTT_KEEP", "PRESERVE"), ("GTT_CLEAR", "DELETE")] {
            connection
                .execute(
                    &format!("CREATE GLOBAL TEMPORARY TABLE {name} (ID INTEGER) ON COMMIT {lifetime} ROWS"),
                    (),
                )
                .unwrap();
        }
        drop(connection);
        let source = system.file_source(source_path).unwrap();
        let preview = registry.read_source(&source, None).unwrap();
        let imported =
            er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
        let mut invalid_storage = imported.clone();
        let invalid_table = invalid_storage
            .tables
            .iter_mut()
            .find(|table| table.name == "GTT_KEEP")
            .unwrap();
        invalid_table.native.as_mut().unwrap().storage = "UNKNOWN".into();
        let invalid_table_id = invalid_table.id;
        let error = system
            .script_tables(
                &invalid_storage,
                Some(invalid_table_id),
                IdentifierQuoting::WhenNeeded,
            )
            .unwrap_err();
        assert!(
            error.contains("Unsupported Firebird table storage"),
            "{error}"
        );
        let mut replay =
            er_diagrams::test_support::dbms::firebird::embedded::connect(&replay_path).unwrap();
        for (name, lifetime) in [("GTT_KEEP", "PRESERVE"), ("GTT_CLEAR", "DELETE")] {
            let table = table(&imported, name);
            let script = system
                .script_tables(&imported, Some(table.id), IdentifierQuoting::WhenNeeded)
                .unwrap();
            assert!(
                script.contains(&format!("CREATE GLOBAL TEMPORARY TABLE {name}")),
                "{script}"
            );
            assert!(
                script.contains(&format!("ON COMMIT {lifetime} ROWS")),
                "{script}"
            );
            let ddl = script
                .lines()
                .filter(|line| !line.starts_with("--"))
                .collect::<Vec<_>>()
                .join("\n");
            replay.execute(ddl.trim(), ()).unwrap();
            replay
                .execute(&format!("INSERT INTO {name} (ID) VALUES (1)"), ())
                .unwrap();
            let count: Option<(i64,)> = replay
                .query_first(&format!("SELECT COUNT(*) FROM {name}"), ())
                .unwrap();
            assert_eq!(
                count,
                Some((if lifetime == "PRESERVE" { 1 } else { 0 },)),
                "{version} {name}"
            );
        }
        drop(replay);
        let replay_source = system.file_source(replay_path).unwrap();
        let replay_preview = registry.read_source(&replay_source, None).unwrap();
        for (name, lifetime) in [("GTT_KEEP", "PRESERVE"), ("GTT_CLEAR", "DELETE")] {
            let metadata = replay_preview
                .table_definitions
                .iter()
                .find(|table| table.original_name == name)
                .unwrap();
            assert_eq!(metadata.storage, format!("ON COMMIT {lifetime} ROWS"));
        }
    }
}
