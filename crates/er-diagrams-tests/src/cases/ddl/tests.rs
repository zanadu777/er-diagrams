use super::identifier_quoting::IdentifierQuoting;
use crate::diagram::{
    Column, Relationship, Table,
    models::{Dbms, Schema},
};
use rusqlite::Connection;

#[test]
fn all_supported_dbms_have_database_creation_strategy() {
    let schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    for dbms in Dbms::ALL {
        let script = crate::system(dbms)
            .database_creation_script("example", &Default::default(), &schema, "CREATE TABLE example (id INT);")
            .unwrap().unwrap();
        assert!(!script.contains("Database creation for"), "{dbms:?}: {script}");
        assert!(script.contains("CREATE TABLE example"), "{dbms:?}: {script}");
    }
}

#[test]
fn remaining_database_creation_scripts_provision_safely() {
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    for (dbms, instruction) in [
        (Dbms::DuckDb, "Create a new DuckDB file"),
        (Dbms::GlueSql, "RedbStorage::new"),
        (Dbms::Access, "Create a new Access database"),
        (Dbms::LibSql, "Provision a new libSQL database"),
        (Dbms::TursoRemote, "turso db create <database-name> --tursodb"),
        (Dbms::SurrealDb, "-- DEFINE DATABASE `Sales`;"),
    ] {
        let system = crate::system(dbms);
        let sql = system.database_creation_script("Sales", &Default::default(), &schema, "CREATE TABLE t(x INT);\rSELECT 1;").unwrap().unwrap();
        assert!(sql.contains(instruction), "{dbms:?}: {sql}");
        assert!(sql.contains("-- CREATE TABLE t(x INT);\n-- SELECT 1;"), "{dbms:?}: {sql}");
        assert!(sql.lines().all(|line| line.is_empty() || line.starts_with("-- ")), "{dbms:?}: {sql}");
        assert!(system.database_creation_note().is_some(), "{dbms:?}");
        assert!(system.database_creation_script("bad\nname", &Default::default(), &schema, "").is_err(), "{dbms:?}");
        assert!(system.database_creation_script("Sales", &[("invalid".into(), "x".into())].into_iter().collect(), &schema, "").is_err(), "{dbms:?}");
        schema.views.push(crate::diagram::models::DatabaseView {
            name: "v".into(), schema_name: None, definition: None,
            postgres_materialized: None, sql_server: None, triggers: Vec::new(),
        });
        assert!(system.database_creation_script("Sales", &Default::default(), &schema, "").is_err(), "{dbms:?}");
        schema.views.clear();
        let mut diagram = crate::diagram::Diagram::new();
        diagram.add_table();
        schema.tables = diagram.tables;
        schema.tables[0].native = Some(Default::default());
        assert!(system.database_creation_script("Sales", &Default::default(), &schema, "").unwrap_err().contains("imported tables"), "{dbms:?}");
        schema.tables.clear();
    }
    let access = crate::system(Dbms::Access);
    let options = [("collation".into(), "dbLangGeneral".into())].into_iter().collect();
    let sql = access.database_creation_script("Sales", &options, &schema, "").unwrap().unwrap();
    assert!(sql.contains("CreateDatabase(\"<new absolute path>\", dbLangGeneral, dbVersion120)"), "{sql}");
    assert!(access.validate_database_creation_options(&[("collation".into(), "dbLangGeneral); bad".into())].into_iter().collect()).is_err());
    assert!(crate::system(Dbms::SurrealDb).database_creation_script("bad`name", &Default::default(), &schema, "").is_err());
}

#[test]
fn file_database_creation_scripts_execute_on_new_duckdb_and_gluesql_files() {
    let schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let dir = tempfile::tempdir().unwrap();
    for dbms in [Dbms::DuckDb, Dbms::GlueSql] {
        let sql = crate::system(dbms).database_creation_script(
            "Sales", &Default::default(), &schema, "CREATE TABLE example (id INT);",
        ).unwrap().unwrap();
        let start = sql.find("-- CREATE TABLE").unwrap();
        let executable = sql[start..].lines().map(|line| line.strip_prefix("-- ").unwrap()).collect::<Vec<_>>().join("\n");
        let path = dir.path().join(if dbms == Dbms::DuckDb { "new.duckdb" } else { "new.redb" });
        assert!(!path.exists());
        match dbms {
            Dbms::DuckDb => {
                let db = duckdb::Connection::open(&path).unwrap();
                db.execute_batch(&executable).unwrap();
                let count: i64 = db.query_row("SELECT count(*) FROM example", [], |row| row.get(0)).unwrap();
                assert_eq!(count, 0);
                db.execute_batch("SET default_collation = NOCASE").unwrap();
                let equal: bool = db.query_row("SELECT 'a' = 'A'", [], |row| row.get(0)).unwrap();
                assert!(equal);
                drop(db);
                let reopened = duckdb::Connection::open(&path).unwrap();
                let equal: bool = reopened.query_row("SELECT 'a' = 'A'", [], |row| row.get(0)).unwrap();
                assert!(!equal);
            }
            Dbms::GlueSql => {
                let mut db = gluesql::prelude::Glue::new(gluesql::prelude::RedbStorage::new(&path).unwrap());
                db.execute(&executable).unwrap();
                db.execute("SELECT COUNT(*) FROM example").unwrap();
            }
            _ => unreachable!(),
        }
        assert!(path.exists());
    }
}

#[test]
fn firebird_database_creation_validates_options_and_isolates_both_steps() {
    let system = crate::system(Dbms::Firebird);
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let mut diagram = crate::diagram::Diagram::new();
    diagram.add_table();
    schema.tables = diagram.tables;
    let options = [("character_set".into(), "UTF8".into()), ("collation".into(), "UNICODE_CI_AI".into())].into_iter().collect();
    let sql = system.database_creation_script("Sales", &options, &schema, "CREATE TABLE t(x INT);\rSELECT 1;").unwrap().unwrap();
    assert!(sql.contains("Suggested database name: Sales"), "{sql}");
    assert!(sql.contains("-- CREATE DATABASE '<absolute path or alias>' DEFAULT CHARACTER SET UTF8 COLLATION UNICODE_CI_AI;"), "{sql}");
    assert!(sql.contains("-- CREATE TABLE t(x INT);\n-- SELECT 1;"), "{sql}");
    assert!(sql.lines().all(|line| line.is_empty() || line.starts_with("-- ")), "{sql}");
    let default = system.database_creation_script("Sales", &Default::default(), &schema, "").unwrap().unwrap();
    assert!(default.contains("-- CREATE DATABASE '<absolute path or alias>';"), "{default}");
    let charset = [("character_set".into(), "WIN1252".into())].into_iter().collect();
    let sql = system.database_creation_script("Sales", &charset, &schema, "").unwrap().unwrap();
    assert!(sql.contains("DEFAULT CHARACTER SET WIN1252;"), "{sql}");
    for (key, value) in [
        ("character_set", ""), ("character_set", "UTF8; DROP DATABASE"),
        ("character_set", "\"UTF8\""), ("collation", "UNICODE_CI"),
        ("encoding", "UTF8"),
    ] {
        assert!(system.validate_database_creation_options(&[(key.into(), value.into())].into_iter().collect()).is_err());
    }
    let injected = [("character_set".into(), "UTF8".into()), ("collation".into(), "UNICODE_CI\nDROP DATABASE".into())].into_iter().collect();
    assert!(system.validate_database_creation_options(&injected).is_err());
    assert!(system.database_creation_script("bad\nname", &options, &schema, "").is_err());
    schema.tables[0].schema_name = Some("other".into());
    assert!(system.database_creation_script("Sales", &options, &schema, "").unwrap_err().contains("schema-qualified"));
    schema.tables[0].schema_name = None;
    schema.tables[0].native = Some(Default::default());
    assert!(system.database_creation_script("Sales", &options, &schema, "").unwrap_err().contains("imported tables"));
    schema.tables[0].native = None;
    schema.views.push(crate::diagram::models::DatabaseView {
        name: "v".into(), schema_name: None, definition: None,
        postgres_materialized: None, sql_server: None, triggers: Vec::new(),
    });
    assert!(system.database_creation_script("Sales", &options, &schema, "").unwrap_err().contains("views"));
}

#[test]
fn sqlite_database_creation_sets_encoding_on_new_files() {
    let system = crate::system(Dbms::Sqlite);
    let mut diagram = crate::diagram::Diagram::new();
    diagram.add_table();
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.tables = diagram.tables;
    let objects = super::generate(&schema, system, IdentifierQuoting::WhenNeeded).unwrap();
    let native_utf16 = if cfg!(target_endian = "little") { "UTF-16le" } else { "UTF-16be" };
    for (encoding, expected) in [
        ("UTF-8", "UTF-8"), ("UTF-16", native_utf16),
        ("UTF-16le", "UTF-16le"), ("UTF-16be", "UTF-16be"),
    ] {
        let options = [("encoding".into(), encoding.into())].into_iter().collect();
        let sql = system.database_creation_script("example", &options, &schema, &objects).unwrap().unwrap();
        assert!(sql.contains(&format!("-- PRAGMA encoding = '{encoding}';")), "{sql}");
        assert!(!sql.lines().any(|line| line.starts_with("PRAGMA") || line.starts_with("CREATE TABLE")));
        let start = sql.find("-- PRAGMA encoding").unwrap();
        let executable = sql[start..].lines().map(|line| line.strip_prefix("-- ").unwrap()).collect::<Vec<_>>().join("\n");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("created.sqlite");
        let connection = Connection::open(&path).unwrap();
        connection.execute_batch(&executable).unwrap();
        drop(connection);
        let connection = Connection::open(&path).unwrap();
        let actual: String = connection.query_row("PRAGMA encoding", [], |row| row.get(0)).unwrap();
        assert_eq!(actual, expected);
        let table_count: i64 = connection.query_row("SELECT count(*) FROM sqlite_schema WHERE type='table'", [], |row| row.get(0)).unwrap();
        assert_eq!(table_count, 1);
    }
    let default = system.database_creation_script("example", &Default::default(), &schema, &objects).unwrap().unwrap();
    assert!(!default.contains("PRAGMA encoding ="), "{default}");
    for (key, value) in [("encoding", "utf8"), ("encoding", "UTF-8'; DROP TABLE t;--"), ("encoding", ""), ("collation", "NOCASE")] {
        assert!(system.validate_database_creation_options(&[(key.into(), value.into())].into_iter().collect()).is_err());
    }
    schema.tables[0].schema_name = Some("other".into());
    assert!(system.database_creation_script("example", &Default::default(), &schema, "").unwrap_err().contains("attached database"));
    schema.tables[0].schema_name = None;
    schema.tables[0].native = Some(Default::default());
    assert!(system.database_creation_script("example", &Default::default(), &schema, "").unwrap_err().contains("imported tables"));
    schema.tables[0].native = None;
    schema.views.push(crate::diagram::models::DatabaseView {
        name: "v".into(), schema_name: None, definition: None,
        postgres_materialized: None, sql_server: None, triggers: Vec::new(),
    });
    assert!(system.database_creation_script("example", &Default::default(), &schema, "").unwrap_err().contains("views"));
    schema.views.clear();
    let sql = system.database_creation_script("example", &Default::default(), &schema, "CREATE TABLE t(x);\rSELECT 1;").unwrap().unwrap();
    assert!(sql.contains("-- CREATE TABLE t(x);\n-- SELECT 1;"), "{sql}");
}

#[test]
fn sql_server_database_creation_validates_options_and_isolates_object_script() {
    let system = crate::system(Dbms::SqlServer);
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let options = [("collation".into(), "Latin1_General_100_CI_AS_SC_UTF8".into())].into_iter().collect();
    let sql = system.database_creation_script("name]test", &options, &schema, "CREATE TABLE t (x int);\rSELECT 1;").unwrap().unwrap();
    assert!(sql.contains("CREATE DATABASE [name]]test] COLLATE Latin1_General_100_CI_AS_SC_UTF8;"), "{sql}");
    assert!(sql.contains("-- CREATE TABLE t (x int);\n-- SELECT 1;"), "{sql}");
    assert!(!sql.lines().any(|line| line.starts_with("CREATE TABLE") || line.starts_with("SELECT")));
    assert!(system.database_creation_script("db", &[("collation".into(), "x; DROP DATABASE master".into())].into_iter().collect(), &schema, "").is_err());
    assert!(system.database_creation_script("db", &[("encoding".into(), "utf8".into())].into_iter().collect(), &schema, "").is_err());
    assert!(system.database_creation_script(&"a".repeat(124), &Default::default(), &schema, "").is_err());
    assert!(system.database_creation_script("bad\nname", &Default::default(), &schema, "").is_err());
    schema.views.push(crate::diagram::models::DatabaseView {
        name: "v".into(), schema_name: None, definition: None,
        postgres_materialized: None, sql_server: None, triggers: Vec::new(),
    });
    assert!(system.database_creation_script("db", &Default::default(), &schema, "").is_err());
}

#[test]
fn sql_server_scripts_separate_table_identifiers_and_quote_only_as_needed() {
    let mut diagram = crate::diagram::Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    diagram.tables[0].schema_name = Some("odd.schema".into());
    diagram.tables[0].name = "item".into();
    diagram.tables[1].schema_name = Some("odd".into());
    diagram.tables[1].name = "schema.item".into();
    diagram.link_tables(child, parent).unwrap();
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.tables = diagram.tables;
    schema.relationships = diagram.relationships;
    let system = crate::system(Dbms::SqlServer);
    for (quoting, expected_parent, expected_child) in [
        (IdentifierQuoting::WhenNeeded, "[odd.schema].item", "odd.[schema.item]"),
        (IdentifierQuoting::Always, "[odd.schema].[item]", "[odd].[schema.item]"),
    ] {
        let script = super::generate(&schema, system, quoting).unwrap();
        assert!(script.contains("CREATE SCHEMA"), "{script}");
        assert!(script.find("CREATE SCHEMA").unwrap() < script.find("CREATE TABLE").unwrap());
        assert!(script.contains(&format!("CREATE TABLE {expected_parent}")), "{script}");
        assert!(script.contains(&format!("CREATE TABLE {expected_child}")), "{script}");
        assert!(script.contains(&format!("ALTER TABLE {expected_child} ADD FOREIGN KEY")), "{script}");
        assert!(script.contains(&format!("REFERENCES {expected_parent}")), "{script}");
        let script = super::script_tables(&schema, system, quoting).unwrap();
        assert!(script.contains(&format!("CREATE TABLE {expected_parent}")), "{script}");
        assert!(script.contains(&format!("CREATE TABLE {expected_child}")), "{script}");
        assert!(script.contains(&format!("REFERENCES {expected_parent}")), "{script}");
    }
    schema.tables[0].schema_name = Some("dbo".into());
    schema.tables[0].name = "mytable".into();
    let script = super::generate(&schema, system, IdentifierQuoting::WhenNeeded).unwrap();
    assert!(script.contains("CREATE TABLE dbo.mytable"), "{script}");
    let columns = schema.tables[1].columns.clone();
    let mut metadata = crate::ddl::metadata::TableDefinition {
        original_name: "schema.item".into(),
        original_schema: Some("odd".into()),
        original_columns: columns.clone(),
        ..Default::default()
    };
    metadata.indexes.push(crate::ddl::metadata::IndexDefinition {
        name: "IX_item".into(),
        kind: "NONCLUSTERED".into(),
        columns: vec![(columns[0].name.clone(), false)],
        ..Default::default()
    });
    metadata.checks.push(crate::ddl::metadata::CheckDefinition {
        name: "CK_item".into(), expression: "id > 0".into(), ..Default::default()
    });
    metadata.columns.insert(columns[0].name.clone(), crate::ddl::metadata::ColumnDefinition {
        default: Some(("DF_item".into(), "1".into())), ..Default::default()
    });
    metadata.triggers.push(crate::ddl::metadata::TriggerDefinition {
        schema: "odd".into(), name: "trg".into(),
        sql: Some("CREATE TRIGGER odd.trg ON odd.[schema.item] AFTER INSERT AS SELECT 1".into()),
        ..Default::default()
    });
    schema.tables[1].native = Some(metadata);
    for object in [
        super::object_script::ObjectScript::Index(child, Some("IX_item".into())),
        super::object_script::ObjectScript::Check(child, "CK_item".into()),
        super::object_script::ObjectScript::Default(child, "DF_item".into()),
    ] {
        let script = super::object_script::generate(&schema, system, &object, IdentifierQuoting::WhenNeeded).unwrap();
        assert!(script.contains("odd.[schema.item]"), "{script}");
    }
    let script = super::script_tables(&schema, system, IdentifierQuoting::WhenNeeded).unwrap();
    assert!(script.contains("ON odd.[schema.item]"), "{script}");
    assert!(script.contains("ALTER TABLE odd.[schema.item]"), "{script}");
    let trigger = super::object_script::ObjectScript::Trigger(child, "odd.trg".into());
    let script = super::object_script::generate(&schema, system, &trigger, IdentifierQuoting::WhenNeeded).unwrap();
    assert!(script.contains("CREATE TRIGGER odd.trg ON odd.[schema.item]"), "{script}");
    schema.tables[1].schema_name = Some("odd.schema".into());
    schema.tables[1].name = "item".into();
    assert!(super::object_script::generate(&schema, system, &trigger, IdentifierQuoting::WhenNeeded)
        .err().unwrap().contains("renamed table"));
    schema.tables[1].schema_name = Some("odd".into());
    schema.tables[1].name = "schema.item".into();
    schema.tables[0].schema_name = Some("odd".into());
    schema.tables[0].name = "schema.item".into();
    assert!(super::generate(&schema, system, IdentifierQuoting::WhenNeeded)
        .err().unwrap().contains("Duplicate table name"));
    schema.tables[0].schema_name = Some("odd]schema".into());
    schema.tables[0].name = "my.table".into();
    let script = super::generate(&schema, system, IdentifierQuoting::WhenNeeded).unwrap();
    assert!(script.contains("CREATE TABLE [odd]]schema].[my.table]"), "{script}");
}

#[test]
fn sql_server_unqualified_dotted_table_name_is_one_identifier() {
    let mut diagram = crate::diagram::Diagram::new();
    diagram.add_table();
    diagram.tables[0].name = "dbo.item".into();
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.tables = diagram.tables;
    let system = crate::system(Dbms::SqlServer);
    for script in [
        super::generate(&schema, system, IdentifierQuoting::WhenNeeded).unwrap(),
        super::script_tables(&schema, system, IdentifierQuoting::WhenNeeded).unwrap(),
    ] {
        assert!(script.contains("CREATE TABLE [dbo.item]"), "{script}");
    }
}

fn procedure() -> crate::ddl::metadata::ProcedureDefinition {
    crate::ddl::metadata::ProcedureDefinition {
        schema: "Sales".into(), name: "Report".into(),
        sql: Some("/* stored definition */\nALTER PROCEDURE [Sales].[Report] @id int, @text nvarchar(50) = N'it''s fine' AS\nBEGIN\n SET NOCOUNT ON;\n SELECT @text FROM dbo.Existing WHERE ID = @id;\nEND".into()),
        ansi: false, quoted: true, startup: false, unsupported: vec![],
        mysql: None,
    }
}

fn function(kind: &str, sql: &str) -> crate::ddl::metadata::UserFunction {
    crate::ddl::metadata::UserFunction {
        schema: "Sales".into(),
        name: "Total".into(),
        kind: kind.into(),
        mysql: None,
        sql: Some(sql.into()),
        ansi: true,
        quoted: false,
        unsupported: vec![],
    }
}

#[test]
fn function_scripts_cover_every_t_sql_kind_and_pass_syntax_checking() {
    let mut schema = Schema::from_plan(&crate::import::plan::ImportPlan {
        tables: vec![],
        links: vec![],
    });
    let definitions = [
        (
            "FN",
            "CREATE FUNCTION Total(@id int) RETURNS money WITH SCHEMABINDING AS BEGIN RETURN (SELECT 1); END",
        ),
        (
            "IF",
            "ALTER FUNCTION [Sales].[Total](@id int) RETURNS TABLE AS RETURN (SELECT @id AS Id)",
        ),
        (
            "TF",
            "CREATE OR ALTER FUNCTION Sales.Total(@id int) RETURNS @t TABLE (Id int) AS BEGIN INSERT @t SELECT @id; RETURN; END",
        ),
    ];
    for (kind, sql) in definitions {
        schema.functions = vec![function(kind, sql)];
        for quoting in [IdentifierQuoting::Always, IdentifierQuoting::default()] {
            let text = super::object_script::generate(
                &schema,
                crate::system(Dbms::SqlServer),
                &super::object_script::ObjectScript::Function("Sales.Total".into()),
                quoting,
            )
            .unwrap();
            assert!(text.contains("CREATE FUNCTION"), "{text}");
            assert!(
                !text.contains("ALTER FUNCTION") && !text.contains("OR ALTER"),
                "{text}"
            );
            assert!(
                text.contains(
                    "SET ANSI_NULLS ON;\nSET QUOTED_IDENTIFIER OFF;\nEXEC(N'CREATE FUNCTION"
                ),
                "{text}"
            );
            let errors = crate::dbms::sql_server::syntax::check_all(&text);
            assert!(errors.is_empty(), "{text}\n{errors:?}");
        }
    }
    let all =
        crate::dbms::sql_server::script::function::generate(&schema, None, Default::default())
            .unwrap();
    assert!(all.contains("Selected functions only"));
    assert!(
        super::object_script::generate(
            &schema,
            crate::system(Dbms::Sqlite),
            &super::object_script::ObjectScript::Functions,
            Default::default()
        )
        .is_err()
    );
    assert!(
        crate::dbms::sql_server::script::function::generate(
            &schema,
            Some("Sales.Missing"),
            Default::default()
        )
        .is_err()
    );
    let mut clr = function(
        "FS",
        "CREATE FUNCTION Total() RETURNS int AS EXTERNAL NAME a.b.c",
    );
    clr.unsupported
        .push("CLR functions are not supported yet".into());
    assert!(
        crate::dbms::sql_server::script::function::statement(&clr, Default::default())
            .unwrap_err()
            .contains("CLR")
    );
    for sql in [
        None,
        Some(""),
        Some("CREATE FUNCTION Sales.Other() RETURNS int AS BEGIN RETURN 1; END"),
        Some("CREATE PROCEDURE Sales.Total AS SELECT 1;"),
    ] {
        let mut broken = function("FN", "");
        broken.sql = sql.map(str::to_owned);
        assert!(
            crate::dbms::sql_server::script::function::statement(&broken, Default::default())
                .is_err(),
            "{sql:?}"
        );
    }
    schema.functions.clear();
    let key = schema.definition_key(true);
    schema.functions.push(function(
        "FN",
        "CREATE FUNCTION Total() RETURNS int AS BEGIN RETURN 1; END",
    ));
    assert_ne!(key, schema.definition_key(true));
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert!(restored == schema);
}

#[test]
fn procedure_scripts_preserve_bodies_settings_and_pass_wrapper_syntax_checking() {
    let mut schema = Schema::from_plan(&crate::import::plan::ImportPlan {
        tables: vec![],
        links: vec![],
    });
    schema.procedures.push(procedure());
    for quoting in [IdentifierQuoting::Always, IdentifierQuoting::default()] {
        let sql = super::object_script::generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &super::object_script::ObjectScript::Procedure("Sales.Report".into()),
            quoting,
        )
        .unwrap();
        assert!(
            sql.contains(
                "SET ANSI_NULLS OFF;\nSET QUOTED_IDENTIFIER ON;\nEXEC(N'/* stored definition */"
            ),
            "{sql}"
        );
        assert!(sql.contains("CREATE PROCEDURE"), "{sql}");
        assert!(!sql.contains("ALTER PROCEDURE"), "{sql}");
        assert!(sql.contains("N''it''''s fine''"), "{sql}");
        assert!(
            sql.contains("SELECT @text FROM dbo.Existing WHERE ID = @id;\nEND"),
            "{sql}"
        );
        assert!(
            sql.ends_with("SET ANSI_NULLS ON;\nSET QUOTED_IDENTIFIER ON;"),
            "{sql}"
        );
        let errors = crate::dbms::sql_server::syntax::check_all(&sql);
        assert!(errors.is_empty(), "{sql}\n{errors:?}");
    }
    schema.procedures[0].startup = true;
    let sql =
        crate::dbms::sql_server::script::procedure::generate(&schema, None, Default::default())
            .unwrap();
    assert!(sql.contains("EXEC sys.sp_procoption @ProcName = N'[Sales].[Report]', @OptionName = N'startup', @OptionValue = N'on';"), "{sql}");
    assert!(crate::dbms::sql_server::syntax::check_all(&sql).is_empty());
    assert!(
        super::object_script::generate(
            &schema,
            crate::system(Dbms::Sqlite),
            &super::object_script::ObjectScript::Procedures,
            Default::default()
        )
        .is_err()
    );
    assert!(
        crate::dbms::sql_server::script::procedure::generate(
            &schema,
            Some("Sales.Deleted"),
            Default::default()
        )
        .is_err()
    );
}

#[test]
fn procedure_creation_qualifies_names_and_rejects_renamed_or_unavailable_definitions() {
    let mut procedure = procedure();
    for definition in [
        "CREATE PROC Report AS SELECT 1;",
        "CREATE OR ALTER PROCEDURE Report AS SELECT 1;",
    ] {
        procedure.sql = Some(definition.into());
        let sql =
            crate::dbms::sql_server::script::procedure::statement(&procedure, Default::default())
                .unwrap();
        assert!(sql.contains("Sales.Report AS SELECT 1;"), "{sql}");
        assert!(!sql.contains("OR ALTER"), "{sql}");
    }
    for definition in [
        None,
        Some(""),
        Some("CREATE PROCEDURE Sales.OldName AS SELECT 1;"),
        Some("CREATE PROCEDURE dbo.Report AS SELECT 1;"),
        Some("CREATE VIEW Sales.Report AS SELECT 1;"),
    ] {
        procedure.sql = definition.map(str::to_owned);
        assert!(
            crate::dbms::sql_server::script::procedure::statement(&procedure, Default::default())
                .is_err(),
            "{definition:?}"
        );
    }
    procedure.sql = Some("CREATE PROCEDURE Report AS SELECT 1;".into());
    procedure
        .unsupported
        .push("numbered procedure groups are not supported yet".into());
    assert!(
        crate::dbms::sql_server::script::procedure::statement(&procedure, Default::default())
            .unwrap_err()
            .contains("numbered")
    );
    procedure.unsupported.clear();
    procedure.schema = "odd]schema".into();
    procedure.name = "Order".into();
    procedure.sql = Some(
        "-- leading comment\n/* nested /* comment */ */ CREATE PROC [Order] AS SELECT N'hello';"
            .into(),
    );
    let sql = crate::dbms::sql_server::script::procedure::statement(&procedure, Default::default())
        .unwrap();
    assert!(
        sql.contains("CREATE PROC [odd]]schema].[Order] AS"),
        "{sql}"
    );
    assert!(crate::dbms::sql_server::syntax::check_all(&sql).is_empty());
}

#[test]
fn procedure_metadata_round_trips_and_detects_model_edits() {
    let mut schema = Schema::from_plan(&crate::import::plan::ImportPlan {
        tables: vec![],
        links: vec![],
    });
    let old = serde_json::to_value(&schema).unwrap();
    assert!(old.get("procedures").is_none());
    assert!(
        serde_json::from_value::<Schema>(old)
            .unwrap()
            .procedures
            .is_empty()
    );
    schema.procedures.push(procedure());
    schema.remember_database_state();
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert!(schema == restored);
    schema.procedures[0].sql = Some("CREATE PROC Sales.Report AS SELECT 2;".into());
    assert!(schema.edited_since_database(&restored));
}

fn sequence() -> crate::ddl::metadata::SequenceDefinition {
    crate::ddl::metadata::SequenceDefinition {
        mariadb_definition: None,
        schema: "odd]schema".into(),
        name: "Order".into(),
        data_type: "bigint".into(),
        start: "10".into(),
        increment: "-2".into(),
        current_value: None,
        minimum: "-100".into(),
        maximum: "100".into(),
        cycle: true,
        cache: Some("50".into()),
        unsupported: Vec::new(),
        owned_by: None,
    }
}

#[test]
fn sequence_scripts_preserve_configuration_and_pass_syntax_checking() {
    let mut schema = Schema::from_plan(&crate::import::plan::ImportPlan {
        tables: vec![],
        links: vec![],
    });
    schema.sequences.push(sequence());
    for quoting in [IdentifierQuoting::Always, IdentifierQuoting::default()] {
        let sql = super::object_script::generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &super::object_script::ObjectScript::Sequence("odd]schema.Order".into()),
            quoting,
        )
        .unwrap();
        assert!(sql.contains("[odd]]schema].[Order]"), "{sql}");
        assert!(
            sql.contains(
                "AS bigint START WITH 10 INCREMENT BY -2 MINVALUE -100 MAXVALUE 100 CYCLE CACHE 50"
            ),
            "{sql}"
        );
        let errors = crate::dbms::sql_server::syntax::check_all(&sql);
        assert!(errors.is_empty(), "{sql}\n{errors:?}");
    }
    schema.sequences[0].cycle = false;
    schema.sequences[0].cache = None;
    let sql =
        crate::dbms::sql_server::script::sequence::generate(&schema, None, Default::default())
            .unwrap();
    assert!(sql.contains("NO CYCLE NO CACHE"), "{sql}");
    assert!(crate::dbms::sql_server::syntax::check_all(&sql).is_empty());
    assert!(
        super::object_script::generate(
            &schema,
            crate::system(Dbms::Sqlite),
            &super::object_script::ObjectScript::Sequences,
            Default::default()
        )
        .is_err()
    );
}

#[test]
fn sequence_scripts_reject_invalid_and_unsupported_metadata() {
    for (field, value) in [
        ("start", "101"),
        ("increment", "0"),
        ("minimum", "100"),
        ("maximum", "100; DROP TABLE x"),
        ("cache", "0"),
        ("data_type", "[dbo].[Alias]"),
    ] {
        let mut sequence = sequence();
        match field {
            "start" => sequence.start = value.into(),
            "increment" => sequence.increment = value.into(),
            "minimum" => sequence.minimum = value.into(),
            "maximum" => sequence.maximum = value.into(),
            "cache" => sequence.cache = Some(value.into()),
            _ => sequence.data_type = value.into(),
        }
        assert!(
            crate::dbms::sql_server::script::sequence::statement(&sequence, Default::default())
                .is_err(),
            "{field}"
        );
    }
    let mut sequence = sequence();
    sequence.data_type = "decimal(38,0)".into();
    sequence.maximum = "99999999999999999999999999999999999999".into();
    assert!(
        crate::dbms::sql_server::script::sequence::statement(&sequence, Default::default()).is_ok()
    );
}

#[test]
fn sequence_metadata_round_trips_and_detects_model_edits() {
    let mut schema = Schema::from_plan(&crate::import::plan::ImportPlan {
        tables: vec![],
        links: vec![],
    });
    let old = serde_json::to_value(&schema).unwrap();
    assert!(old.get("sequences").is_none());
    assert!(
        serde_json::from_value::<Schema>(old)
            .unwrap()
            .sequences
            .is_empty()
    );
    schema.sequences.push(sequence());
    schema.remember_database_state();
    let saved = serde_json::to_string(&schema).unwrap();
    let restored: Schema = serde_json::from_str(&saved).unwrap();
    assert!(schema == restored);
    schema.sequences[0].increment = "3".into();
    assert!(schema.edited_since_database(&restored));
}

#[test]
fn sequence_syntax_checks_malformed_options() {
    for sql in [
        "CREATE SEQUENCE dbo.s START WITH;",
        "CREATE SEQUENCE dbo.s INCREMENT 2;",
        "CREATE SEQUENCE dbo.s MINVALUE 1.5;",
        "CREATE SEQUENCE dbo.s NO UNKNOWN;",
        "CREATE SEQUENCE dbo.s CACHE 5 CACHE 10;",
        "CREATE SEQUENCE dbo.s CYCLE NO CYCLE;",
        "CREATE SEQUENCE;",
    ] {
        assert!(
            !crate::dbms::sql_server::syntax::check_all(sql).is_empty(),
            "{sql}"
        );
    }
    for sql in [
        "CREATE SEQUENCE dbo.s;",
        "CREATE SEQUENCE dbo.s AS decimal(38,0) INCREMENT BY -1 START WITH 10 NO MINVALUE NO MAXVALUE NO CYCLE CACHE;",
        "CREATE SEQUENCE dbo.s START WITH 1\nSELECT 1;",
    ] {
        assert!(
            crate::dbms::sql_server::syntax::check_all(sql).is_empty(),
            "{sql}"
        );
    }
}

fn generate(schema: &Schema, dbms: Dbms) -> Result<String, String> {
    super::generate(schema, crate::system(dbms), IdentifierQuoting::Always)
}

fn script_tables(schema: &Schema, dbms: Dbms) -> Result<String, String> {
    super::script_tables(schema, crate::system(dbms), IdentifierQuoting::Always)
}

#[test]
fn default_generation_quotes_only_required_sql_server_identifiers() {
    let mut schema = Schema {
        tables: vec![table(
            1,
            "Customer",
            vec![
                column(2, "Name", "[dbo].[Name]", false, false),
                column(3, "Order", "[ schema 2].[Select]", false, true),
                column(4, "odd]column", "[dbo].[odd]]type]", false, true),
            ],
        )],
        relationships: vec![],
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        views: vec![],
        refresh_baseline: None,
        island_names: vec![],
    };
    schema.tables[0].schema_name = Some(" schema 2".into());
    for sql in [
        super::generate(&schema, crate::system(Dbms::SqlServer), Default::default()).unwrap(),
        super::script_tables(&schema, crate::system(Dbms::SqlServer), Default::default()).unwrap(),
    ] {
        assert!(sql.contains("CREATE TABLE [ schema 2].Customer"), "{sql}");
        assert!(sql.contains("Name dbo.Name NOT NULL"), "{sql}");
        assert!(sql.contains("[Order] [ schema 2].[Select] NULL"), "{sql}");
        assert!(sql.contains("[odd]]column] dbo.[odd]]type] NULL"), "{sql}");
        assert!(!sql.contains("dbo.Name("), "{sql}");
    }
    let sql =
        super::script_tables(&schema, crate::system(Dbms::SqlServer), Default::default()).unwrap();
    assert!(sql.contains("EXEC(N'CREATE SCHEMA [ schema 2]')"), "{sql}");
    let sql = generate(&schema, Dbms::SqlServer).unwrap();
    assert!(sql.contains("[ schema 2].[Customer]"), "{sql}");
    assert!(sql.contains("[Name] [dbo].[Name] NOT NULL"), "{sql}");
}

#[test]
fn default_table_script_formats_modeled_names_but_preserves_stored_sql() {
    let mut schema = scripted_schema();
    schema.tables[1]
        .native
        .as_mut()
        .unwrap()
        .columns
        .get_mut("Code")
        .unwrap()
        .default = Some(("DF_Code".into(), "(N'[dbo].[Name] '' [literal]')".into()));
    let sql =
        super::script_tables(&schema, crate::system(Dbms::SqlServer), Default::default()).unwrap();
    for fragment in [
        "CREATE TABLE Sales.Parent",
        "CONSTRAINT PK_Parent PRIMARY KEY CLUSTERED (ID DESC)",
        "CREATE UNIQUE NONCLUSTERED INDEX UX_Parent_Code ON Sales.Parent (Code ASC)",
        "FOREIGN KEY (Code) REFERENCES Sales.Parent (Code)",
        "CREATE PRIMARY XML INDEX PXML_Detail ON Sales.Detail (Document)",
        "CONSTRAINT CK_Detail_Code CHECK (([Code]>=(0)))",
        "Total AS ([Code]*(2)) PERSISTED",
        "INCLUDE (rowguid) WHERE [Code]>0",
        "DEFAULT (N'[dbo].[Name] '' [literal]')",
    ] {
        assert!(sql.contains(fragment), "Missing {fragment} in {sql}");
    }
    for dependency in &schema.tables[1].native.as_ref().unwrap().dependencies {
        assert!(sql.contains(dependency), "{sql}");
    }
}

#[test]
fn firebird_scripts_modeled_tables_and_preserved_foreign_key_names() {
    let mut child = table(
        5,
        "Child",
        vec![
            column(6, "ID", "INTEGER", true, false),
            column(7, "PARENT_ID", "INTEGER", false, true),
        ],
    );
    child.native = Some(crate::ddl::metadata::TableDefinition {
        original_name: "Child".into(),
        dialect: "firebird".into(),
        foreign_keys: [(
            "FK_CHILD_PARENT".into(),
            crate::ddl::metadata::ForeignKeyDefinition {
                name: "FK_CHILD_PARENT".into(),
                delete_action: "RESTRICT".into(),
                update_action: "RESTRICT".into(),
                ..Default::default()
            },
        )]
        .into(),
        ..Default::default()
    });
    let schema = Schema {
        tables: vec![
            table(1, "Parent", vec![column(2, "ID", "INTEGER", true, false)]),
            child,
        ],
        relationships: vec![imported_link(8, 5, 7, 1, 2, "FK_CHILD_PARENT", 0, 1)],
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        views: vec![],
        refresh_baseline: None,
        island_names: vec![],
    };

    let sql = generate(&schema, Dbms::Firebird).unwrap();
    assert!(sql.contains("CREATE TABLE \"Parent\""), "{sql}");
    assert!(sql.contains("PRIMARY KEY (\"ID\")"), "{sql}");
    assert!(sql.contains("CREATE TABLE \"Child\""), "{sql}");
    assert!(sql.contains(
        "ALTER TABLE \"Child\" ADD CONSTRAINT \"FK_CHILD_PARENT\" FOREIGN KEY (\"PARENT_ID\") REFERENCES \"Parent\" (\"ID\");"
    ), "{sql}");
    let selected = crate::system(Dbms::Firebird)
        .script_tables(&schema, Some(1), IdentifierQuoting::Always)
        .unwrap();
    assert!(!selected.contains("ALTER TABLE"), "{selected}");

    let mut mixed_case = schema.clone();
    mixed_case.tables[0].name = "ParentCase".into();
    mixed_case.tables[0].columns[0].name = "Id".into();
    mixed_case.tables[1].columns[1].name = "parentId".into();
    let mixed_sql = super::script_tables(
        &mixed_case,
        crate::system(Dbms::Firebird),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        mixed_sql.contains("CREATE TABLE \"ParentCase\""),
        "{mixed_sql}"
    );
    assert!(mixed_sql.contains("\"Id\" INTEGER NOT NULL"), "{mixed_sql}");
    assert!(mixed_sql.contains("\"parentId\""), "{mixed_sql}");

    let mut incomplete = schema;
    incomplete.tables[1]
        .native
        .as_mut()
        .unwrap()
        .unsupported
        .push("CHECK constraint 'CK_CHILD' was not imported".into());
    assert!(
        super::script_tables(
            &incomplete,
            crate::system(Dbms::Firebird),
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("CK_CHILD")
    );
}

#[test]
fn default_sqlite_generation_executes_with_simple_reserved_and_escaped_names() {
    let schema = Schema {
        tables: vec![
            table(
                1,
                " schema 2",
                vec![
                    column(2, "Name", "TEXT", false, false),
                    column(3, "select", "INTEGER", false, true),
                    column(4, "a\"b", "TEXT", false, true),
                ],
            ),
            table(
                5,
                "plain_table",
                vec![column(6, "simple", "INTEGER", true, false)],
            ),
        ],
        relationships: vec![],
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        views: vec![],
        refresh_baseline: None,
        island_names: vec![],
    };
    let sql = super::generate(&schema, crate::system(Dbms::Sqlite), Default::default()).unwrap();
    assert!(sql.contains("CREATE TABLE \" schema 2\""), "{sql}");
    assert!(sql.contains("Name TEXT NOT NULL"), "{sql}");
    assert!(sql.contains("\"select\" INTEGER NULL"), "{sql}");
    assert!(sql.contains("\"a\"\"b\" TEXT NULL"), "{sql}");
    assert!(sql.contains("CREATE TABLE plain_table"), "{sql}");
    let connection = Connection::open_in_memory().unwrap();
    connection.execute_batch(&sql).unwrap();
    connection.execute("INSERT INTO \" schema 2\" (Name, \"select\", \"a\"\"b\") VALUES ('sample', 2, 'bracket]')", []).unwrap();
    assert_eq!(
        connection
            .query_row("SELECT Name FROM \" schema 2\"", [], |row| row
                .get::<_, String>(0))
            .unwrap(),
        "sample"
    );
    let sql = generate(&schema, Dbms::Sqlite).unwrap();
    assert!(sql.contains("CREATE TABLE \"plain_table\""), "{sql}");
    assert!(sql.contains("\"Name\" TEXT NOT NULL"), "{sql}");
}

#[test]
fn identifier_policy_preserves_required_escaping_and_dialect_keywords() {
    use super::identifier_quoting::{can_be_unquoted, reserved};
    for name in ["dbo", "Name", "_id", "Customer2"] {
        assert!(
            can_be_unquoted(name, crate::system(Dbms::SqlServer)),
            "{name}"
        );
        assert_eq!(
            IdentifierQuoting::WhenNeeded.quote(name, crate::system(Dbms::SqlServer)),
            name
        );
    }
    for name in [
        " schema 2",
        "Order",
        "select",
        "a.b",
        "a]b",
        "2table",
        "",
        "caf\u{e9}",
    ] {
        assert!(
            !can_be_unquoted(name, crate::system(Dbms::SqlServer)),
            "{name}"
        );
    }
    assert!(reserved("WITHIN", crate::system(Dbms::SqlServer)));
    assert!(reserved("RETURNING", crate::system(Dbms::Sqlite)));
    assert!(!reserved("Name", crate::system(Dbms::SqlServer)));
    assert_eq!(
        IdentifierQuoting::WhenNeeded
            .format_type("[dbo].[Name]", crate::system(Dbms::SqlServer))
            .unwrap(),
        "dbo.Name"
    );
    assert_eq!(
        IdentifierQuoting::WhenNeeded
            .format_type("[ schema 2].[a]]b]", crate::system(Dbms::SqlServer))
            .unwrap(),
        "[ schema 2].[a]]b]"
    );
    assert_eq!(
        IdentifierQuoting::Always
            .format_type("dbo.Name", crate::system(Dbms::SqlServer))
            .unwrap(),
        "[dbo].[Name]"
    );
    assert_eq!(
        IdentifierQuoting::Always
            .format_type("caf\u{e9}.Name", crate::system(Dbms::SqlServer))
            .unwrap(),
        "[caf\u{e9}].[Name]"
    );
    assert_eq!(
        IdentifierQuoting::WhenNeeded
            .format_type("caf\u{e9}.Name", crate::system(Dbms::SqlServer))
            .unwrap(),
        "[caf\u{e9}].Name"
    );
    assert!(
        IdentifierQuoting::WhenNeeded
            .format_type("[dbo].[unfinished", crate::system(Dbms::SqlServer))
            .is_err()
    );
    assert_eq!(
        IdentifierQuoting::WhenNeeded.quote("SEQ_SAMPLE", crate::system(Dbms::Firebird)),
        "SEQ_SAMPLE"
    );
    assert_eq!(
        IdentifierQuoting::WhenNeeded.quote("MixedCase", crate::system(Dbms::Firebird)),
        "\"MixedCase\""
    );
    assert_eq!(
        IdentifierQuoting::WhenNeeded.quote("customer", crate::system(Dbms::PostgreSql)),
        "customer"
    );
    assert_eq!(
        IdentifierQuoting::WhenNeeded.quote("Customer", crate::system(Dbms::PostgreSql)),
        "\"Customer\""
    );
}

fn column(id: u64, name: &str, data_type: &str, pk: bool, nullable: bool) -> Column {
    Column {
        id,
        name: name.into(),
        data_type: data_type.into(),
        length: None,
        primary_key: pk,
        nullable,
    }
}

fn table(id: u64, name: &str, columns: Vec<Column>) -> Table {
    Table {
        native: None,
        id,
        name: name.into(),
        schema_name: None,
        x: 0.0,
        y: 0.0,
        header_color: [0; 3],
        is_lookup: false,
        is_subtype: false,
        is_join: false,
        sync_key: false,
        specified_values: false,
        lookup_rows: Vec::new(),
        identity_overrides: Default::default(),
        row_version_columns: Default::default(),
        columns,
    }
}

fn link(id: u64, from_table: u64, from_column: u64, to_table: u64, to_column: u64) -> Relationship {
    Relationship {
        id,
        from_table,
        from_column,
        to_table,
        to_column,
        foreign_key: None,
    }
}

fn imported_link(
    id: u64,
    from_table: u64,
    from_column: u64,
    to_table: u64,
    to_column: u64,
    group: &str,
    ordinal: usize,
    count: usize,
) -> Relationship {
    let mut link = link(id, from_table, from_column, to_table, to_column);
    link.foreign_key = Some(crate::diagram::ForeignKeyPart {
        group: group.into(),
        ordinal,
        count,
        from_table,
        from_column,
        to_table,
        to_column,
        show_multiple_connectors: false,
    });
    link
}

fn scripted_schema() -> Schema {
    use crate::ddl::metadata::*;
    let mut parent = table(
        1,
        "Parent",
        vec![
            column(2, "ID", "int", true, false),
            column(3, "Code", "int", false, false),
        ],
    );
    parent.schema_name = Some("Sales".into());
    parent.native = Some(TableDefinition {
        original_name: parent.name.clone(),
        original_schema: parent.schema_name.clone(),
        original_columns: parent.columns.clone(),
        indexes: vec![
            IndexDefinition {
                name: "PK_Parent".into(),
                kind: "CLUSTERED".into(),
                primary: true,
                unique: true,
                columns: vec![("ID".into(), true)],
                ..Default::default()
            },
            IndexDefinition {
                name: "UX_Parent_Code".into(),
                kind: "NONCLUSTERED".into(),
                unique: true,
                columns: vec![("Code".into(), false)],
                ..Default::default()
            },
        ],
        ..Default::default()
    });
    let mut child = table(
        4,
        "Detail",
        vec![
            column(5, "ID", "int", true, false),
            column(6, "Code", "int", false, false),
            column(7, "Total", "decimal(18,2)", false, true),
            column(8, "rowguid", "uniqueidentifier", false, false),
            column(9, "Document", "xml", false, true),
            column(10, "Name", "[dbo].[Name]", false, false),
        ],
    );
    child.schema_name = Some("Sales".into());
    child.native = Some(TableDefinition {
        original_name: child.name.clone(),
        original_schema: child.schema_name.clone(),
        original_columns: child.columns.clone(),
        columns: [
            (
                "ID".into(),
                ColumnDefinition {
                    identity: Some("IDENTITY(10,2) NOT FOR REPLICATION".into()),
                    ..Default::default()
                },
            ),
            (
                "Code".into(),
                ColumnDefinition {
                    default: Some(("DF_Detail_Code".into(), "((0))".into())),
                    ..Default::default()
                },
            ),
            (
                "Total".into(),
                ColumnDefinition {
                    computed: Some("([Code]*(2))".into()),
                    persisted: true,
                    ..Default::default()
                },
            ),
            (
                "rowguid".into(),
                ColumnDefinition {
                    rowguid: true,
                    default: Some(("DF_Detail_guid".into(), "(newid())".into())),
                    ..Default::default()
                },
            ),
            (
                "Document".into(),
                ColumnDefinition {
                    xml_collection: Some("[Sales].[DocumentSchema]".into()),
                    ..Default::default()
                },
            ),
        ]
        .into(),
        checks: vec![CheckDefinition {
            name: "CK_Detail_Code".into(),
            expression: "([Code]>=(0))".into(),
            ..Default::default()
        }],
        indexes: vec![
            IndexDefinition {
                name: "PK_Detail".into(),
                kind: "CLUSTERED".into(),
                primary: true,
                unique: true,
                columns: vec![("ID".into(), false)],
                ..Default::default()
            },
            IndexDefinition {
                name: "IX_Detail_Code".into(),
                kind: "NONCLUSTERED".into(),
                columns: vec![("Code".into(), true)],
                included: vec!["rowguid".into()],
                filter: Some("[Code]>0".into()),
                ..Default::default()
            },
            IndexDefinition {
                name: "PXML_Detail".into(),
                kind: "XML".into(),
                columns: vec![("Document".into(), false)],
                ..Default::default()
            },
            IndexDefinition {
                name: "IXML_Detail_PATH".into(),
                kind: "XML".into(),
                xml_parent: Some("PXML_Detail".into()),
                options: "PATH".into(),
                columns: vec![("Document".into(), false)],
                ..Default::default()
            },
        ],
        foreign_keys: [(
            "fk".into(),
            ForeignKeyDefinition {
                name: "FK_Detail_Code".into(),
                delete_action: "CASCADE".into(),
                update_action: "NO_ACTION".into(),
                not_for_replication: true,
                ..Default::default()
            },
        )]
        .into(),
        dependencies: vec![
            "CREATE TYPE [dbo].[Name] FROM nvarchar(50) NOT NULL;".into(),
            "CREATE XML SCHEMA COLLECTION [Sales].[DocumentSchema] AS N'<schema />';".into(),
        ],
        storage: " ON [PRIMARY] TEXTIMAGE_ON [PRIMARY]".into(),
        ..Default::default()
    });
    Schema {
        tables: vec![parent, child],
        relationships: vec![imported_link(11, 4, 6, 1, 3, "fk", 0, 1)],
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    }
}

#[test]
fn table_trigger_scripts_preserve_bodies_settings_state_and_order() {
    use super::{
        identifier_quoting::IdentifierQuoting,
        metadata::TriggerDefinition,
        object_script::{ObjectScript, generate},
    };
    let mut schema = scripted_schema();
    let body = "-- \u{1f642}\r\nALTER TRIGGER Sales.tr_Detail ON Sales.Detail AFTER INSERT, UPDATE AS BEGIN SET NOCOUNT ON; PRINT N'O''Brien'; END";
    schema.tables[1]
        .native
        .as_mut()
        .unwrap()
        .triggers
        .push(TriggerDefinition {
            schema: "Sales".into(),
            name: "tr_Detail".into(),
            sql: Some(body.into()),
            ansi: false,
            quoted: true,
            disabled: true,
            orders: vec![
                ("INSERT".into(), "First".into()),
                ("UPDATE".into(), "Last".into()),
            ],
            mysql: None,
            unsupported: Vec::new(),
        });
    for quoting in [IdentifierQuoting::Always, IdentifierQuoting::WhenNeeded] {
        let sql = generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &ObjectScript::Trigger(4, "Sales.tr_Detail".into()),
            quoting,
        )
        .unwrap();
        assert!(sql.contains("SET ANSI_NULLS OFF;"));
        assert!(sql.contains("CREATE TRIGGER Sales.tr_Detail"));
        assert!(!sql.contains("ALTER TRIGGER"));
        assert!(sql.contains("PRINT N''O''''Brien''"));
        assert!(sql.contains(
            "@triggername = N'[Sales].[tr_Detail]', @order = N'First', @stmttype = N'INSERT'"
        ));
        assert!(sql.contains("@order = N'Last', @stmttype = N'UPDATE'"));
        assert!(sql.contains("DISABLE TRIGGER"));
        assert!(!sql.contains("CREATE TABLE"));
        assert!(
            crate::dbms::sql_server::syntax::check_all(&sql).is_empty(),
            "{sql}: {:?}",
            crate::dbms::sql_server::syntax::check_all(&sql)
        );
        assert_eq!(
            generate(
                &schema,
                crate::system(Dbms::SqlServer),
                &ObjectScript::Triggers(Some(4)),
                quoting
            )
            .unwrap(),
            sql
        );
    }
    assert!(
        generate(
            &schema,
            crate::system(Dbms::Sqlite),
            &ObjectScript::Triggers(None),
            IdentifierQuoting::Always
        )
        .is_err()
    );
    let old_json = serde_json::to_value(crate::ddl::metadata::TableDefinition::default()).unwrap();
    assert!(old_json.get("triggers").is_none());
    let old: crate::ddl::metadata::TableDefinition = serde_json::from_value(old_json).unwrap();
    assert!(old.triggers.is_empty());
    let object = ObjectScript::Trigger(4, "Sales.tr_Detail".into());
    schema.tables[1].name = "Renamed".into();
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &object,
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("renamed")
    );
    schema.tables[1].name = "Detail".into();
    schema.tables[1].columns[1].name = "ChangedCode".into();
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &object,
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("renamed")
    );
    schema.tables[1].columns[1].name = "Code".into();
    schema.tables[1].native.as_mut().unwrap().triggers[0].orders =
        vec![("INVALID".into(), "First".into())];
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &object,
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("execution-order")
    );
    let trigger = &mut schema.tables[1].native.as_mut().unwrap().triggers[0];
    trigger.orders.clear();
    trigger.disabled = false;
    trigger.sql = Some("/* stored */ CREATE OR ALTER TRIGGER Sales.tr_Detail ON Sales.Detail INSTEAD OF DELETE AS BEGIN RETURN; END".into());
    let sql = generate(
        &schema,
        crate::system(Dbms::SqlServer),
        &object,
        IdentifierQuoting::Always,
    )
    .unwrap();
    assert!(sql.contains("CREATE OR ALTER TRIGGER"));
    assert!(!sql.contains("DISABLE TRIGGER"));
    assert!(crate::dbms::sql_server::syntax::check_all(&sql).is_empty());
    let tables = crate::dbms::sql_server::script::table::generate_selected(
        &schema,
        IdentifierQuoting::Always,
        Some(4),
    )
    .unwrap();
    assert!(
        !tables.contains("CREATE OR ALTER TRIGGER"),
        "Table-only scripting must not silently add triggers"
    );
    schema.tables[1].native.as_mut().unwrap().triggers[0].sql = None;
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &object,
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("inaccessible")
    );
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &ObjectScript::Triggers(Some(4)),
            IdentifierQuoting::Always
        )
        .is_err()
    );
}

#[test]
fn key_constraint_scripts_exclude_ordinary_indexes_and_pass_syntax_checks() {
    use super::{
        identifier_quoting::IdentifierQuoting,
        object_script::{ObjectScript, generate},
    };
    let mut schema = scripted_schema();
    schema.tables[0].native.as_mut().unwrap().indexes[1].constraint = true;
    for quoting in [IdentifierQuoting::Always, IdentifierQuoting::WhenNeeded] {
        let sql = generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &ObjectScript::Keys(Some(1)),
            quoting,
        )
        .unwrap();
        assert!(sql.contains("PRIMARY KEY CLUSTERED"));
        assert!(sql.contains("UNIQUE NONCLUSTERED"));
        assert!(!sql.contains("CREATE TABLE") && !sql.contains("CREATE INDEX"));
        assert!(
            crate::dbms::sql_server::syntax::check_all(&sql).is_empty(),
            "{sql}"
        );
        let sql = generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &ObjectScript::Key(1, "UX_Parent_Code".into()),
            quoting,
        )
        .unwrap();
        assert!(sql.contains("UNIQUE NONCLUSTERED") && !sql.contains("PRIMARY KEY"));
    }
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &ObjectScript::Key(4, "IX_Detail_Code".into()),
            IdentifierQuoting::Always
        )
        .is_err()
    );
    assert!(
        generate(
            &schema,
            crate::system(Dbms::Sqlite),
            &ObjectScript::Keys(None),
            IdentifierQuoting::Always
        )
        .is_err()
    );
    let metadata = schema.tables[0].native.as_mut().unwrap();
    metadata.indexes[1].options = " WITH (FILLFACTOR = 80, PAD_INDEX = OFF)".into();
    metadata.indexes[1].storage = " ON [PRIMARY]".into();
    metadata.indexes[1].disabled = true;
    let sql = generate(
        &schema,
        crate::system(Dbms::SqlServer),
        &ObjectScript::Key(1, "UX_Parent_Code".into()),
        IdentifierQuoting::Always,
    )
    .unwrap();
    assert!(sql.contains("FILLFACTOR = 80") && sql.contains("ON [PRIMARY]"));
    assert!(sql.contains("ALTER INDEX [UX_Parent_Code] ON [Sales].[Parent] DISABLE;"));
    assert!(
        crate::dbms::sql_server::syntax::check_all(&sql).is_empty(),
        "{sql}"
    );
}

#[test]
fn object_foreign_key_scripts_preserve_actions_state_and_validate_mappings() {
    use super::{
        identifier_quoting::IdentifierQuoting,
        object_script::{ObjectScript, generate},
    };
    let object = ObjectScript::ForeignKey(4, "FK_Detail_Code".into());
    for action in ["NO_ACTION", "CASCADE", "SET_NULL", "SET_DEFAULT"] {
        for disabled in [false, true] {
            for untrusted in [false, true] {
                let mut schema = scripted_schema();
                let extra = schema.tables[1]
                    .native
                    .as_mut()
                    .unwrap()
                    .foreign_keys
                    .get_mut("fk")
                    .unwrap();
                extra.delete_action = action.into();
                extra.update_action = action.into();
                extra.disabled = disabled;
                extra.untrusted = untrusted;
                for quoting in [IdentifierQuoting::Always, IdentifierQuoting::WhenNeeded] {
                    let sql = generate(&schema, crate::system(Dbms::SqlServer), &object, quoting)
                        .unwrap();
                    assert!(sql.contains("NOT FOR REPLICATION"));
                    assert!(sql.contains(if disabled || untrusted {
                        "WITH NOCHECK ADD"
                    } else {
                        "WITH CHECK ADD"
                    }));
                    if action != "NO_ACTION" {
                        assert!(sql.contains(&format!("ON DELETE {}", action.replace('_', " "))));
                    }
                    assert!(
                        crate::dbms::sql_server::syntax::check_all(&sql).is_empty(),
                        "{sql}: {:?}",
                        crate::dbms::sql_server::syntax::check_all(&sql)
                    );
                    assert!(!sql.contains("CREATE TABLE") && !sql.contains("CREATE TYPE"));
                    assert_eq!(
                        generate(
                            &schema,
                            crate::system(Dbms::SqlServer),
                            &ObjectScript::ForeignKeys(Some(4)),
                            quoting
                        )
                        .unwrap(),
                        sql
                    );
                }
            }
        }
    }
    let mut schema = scripted_schema();
    assert!(
        generate(
            &schema,
            crate::system(Dbms::Sqlite),
            &object,
            IdentifierQuoting::Always
        )
        .is_err()
    );
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &ObjectScript::ForeignKeys(Some(1)),
            IdentifierQuoting::Always
        )
        .is_err()
    );
    schema.relationships.clear();
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &object,
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("missing column")
    );
    let mut schema = scripted_schema();
    schema.relationships[0].foreign_key.as_mut().unwrap().count = 2;
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &object,
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("incomplete")
    );
    let mut schema = scripted_schema();
    schema.tables[0].columns.remove(1);
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &object,
            IdentifierQuoting::Always
        )
        .is_err()
    );
    let mut schema = scripted_schema();
    schema.tables[1]
        .native
        .as_mut()
        .unwrap()
        .foreign_keys
        .get_mut("fk")
        .unwrap()
        .delete_action = "INVALID".into();
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &object,
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("action")
    );
    let mut schema = scripted_schema();
    let first = &mut schema.relationships[0];
    first.foreign_key.as_mut().unwrap().count = 2;
    let second = imported_link(12, 4, 5, 1, 2, "fk", 1, 2);
    schema.relationships.push(second);
    schema.relationships.reverse();
    schema.tables[0].name = "Order".into();
    schema.tables[1].columns[1].name = "ChangedCode".into();
    let sql = generate(
        &schema,
        crate::system(Dbms::SqlServer),
        &object,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        sql.contains("FOREIGN KEY (ChangedCode, ID) REFERENCES Sales.[Order] (Code, ID)"),
        "{sql}"
    );
    assert!(crate::dbms::sql_server::syntax::check_all(&sql).is_empty());
}

#[test]
fn object_default_scripts_preserve_expressions_and_reject_stale_targets() {
    use super::{
        identifier_quoting::IdentifierQuoting,
        object_script::{ObjectScript, generate},
    };
    let mut schema = scripted_schema();
    let object = ObjectScript::Default(4, "DF_Detail_Code".into());
    let sql = generate(
        &schema,
        crate::system(Dbms::SqlServer),
        &object,
        IdentifierQuoting::Always,
    )
    .unwrap();
    assert!(
        sql.contains(
            "ALTER TABLE [Sales].[Detail] ADD CONSTRAINT [DF_Detail_Code] DEFAULT ((0)) FOR [Code];"
        ),
        "{sql}"
    );
    assert!(!sql.contains("CREATE TABLE") && !sql.contains("DF_Detail_guid"));
    let folder = generate(
        &schema,
        crate::system(Dbms::SqlServer),
        &ObjectScript::Defaults(Some(4)),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(folder.contains("DEFAULT (newid()) FOR rowguid;"));
    assert!(folder.contains("DEFAULT ((0)) FOR Code;"));
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &ObjectScript::Defaults(Some(1)),
            IdentifierQuoting::Always
        )
        .is_err()
    );
    assert!(
        generate(
            &schema,
            crate::system(Dbms::Sqlite),
            &object,
            IdentifierQuoting::Always
        )
        .is_err()
    );
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &ObjectScript::Default(4, "missing".into()),
            IdentifierQuoting::Always
        )
        .is_err()
    );
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &ObjectScript::Defaults(Some(999)),
            IdentifierQuoting::Always
        )
        .is_err()
    );
    schema.tables[1].name = "Order".into();
    let sql = generate(
        &schema,
        crate::system(Dbms::SqlServer),
        &object,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(sql.contains("ALTER TABLE Sales.[Order]"));
    schema.tables[1].columns[1].name = "Changed".into();
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &object,
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("renamed/deleted")
    );
    schema.tables[1].columns.remove(1);
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &object,
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("deleted")
    );
    let mut schema = scripted_schema();
    schema.tables[1]
        .native
        .as_mut()
        .unwrap()
        .columns
        .get_mut("Code")
        .unwrap()
        .identity = Some("IDENTITY(1,1)".into());
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &object,
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("identity")
    );
    schema.tables[1]
        .native
        .as_mut()
        .unwrap()
        .columns
        .get_mut("Code")
        .unwrap()
        .identity = None;
    schema.tables[1]
        .native
        .as_mut()
        .unwrap()
        .columns
        .get_mut("Code")
        .unwrap()
        .default
        .as_mut()
        .unwrap()
        .1
        .clear();
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &object,
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("definition")
    );
}

#[test]
fn object_check_scripts_preserve_state_quoting_and_reject_stale_expressions() {
    use super::{
        identifier_quoting::IdentifierQuoting,
        object_script::{ObjectScript, generate},
    };
    for disabled in [false, true] {
        for untrusted in [false, true] {
            for replication in [false, true] {
                let mut schema = scripted_schema();
                let check = &mut schema.tables[1].native.as_mut().unwrap().checks[0];
                check.disabled = disabled;
                check.untrusted = untrusted;
                check.not_for_replication = replication;
                for quoting in [IdentifierQuoting::Always, IdentifierQuoting::WhenNeeded] {
                    let sql = generate(
                        &schema,
                        crate::system(Dbms::SqlServer),
                        &ObjectScript::Check(4, "CK_Detail_Code".into()),
                        quoting,
                    )
                    .unwrap();
                    let name = quoting.quote("CK_Detail_Code", crate::system(Dbms::SqlServer));
                    let target = if quoting == IdentifierQuoting::Always {
                        "[Sales].[Detail]"
                    } else {
                        "Sales.Detail"
                    };
                    assert!(sql.contains(&format!("ALTER TABLE {target} WITH {} ADD CONSTRAINT {name} CHECK {}(([Code]>=(0)));",
                        if disabled || untrusted { "NOCHECK" } else { "CHECK" },
                        if replication { "NOT FOR REPLICATION " } else { "" })), "{sql}");
                    assert!(sql.contains(&format!(
                        "ALTER TABLE {target} {} CONSTRAINT {name};",
                        if disabled { "NOCHECK" } else { "CHECK" }
                    )));
                    assert!(
                        !sql.contains("CREATE TABLE")
                            && !sql.contains("CREATE TYPE")
                            && !sql.contains("FOREIGN KEY")
                    );
                    assert_eq!(
                        generate(
                            &schema,
                            crate::system(Dbms::SqlServer),
                            &ObjectScript::Checks(Some(4)),
                            quoting
                        )
                        .unwrap(),
                        sql
                    );
                }
            }
        }
    }
    let mut schema = scripted_schema();
    let object = ObjectScript::Check(4, "CK_Detail_Code".into());
    assert!(
        generate(
            &schema,
            crate::system(Dbms::Sqlite),
            &object,
            IdentifierQuoting::Always
        )
        .is_err()
    );
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &ObjectScript::Checks(Some(1)),
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("No imported check")
    );
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &ObjectScript::Check(4, "missing".into()),
            IdentifierQuoting::Always
        )
        .is_err()
    );
    schema.tables[1].columns[1].name = "Changed".into();
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &object,
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("renamed/deleted")
    );
    schema.tables[1].columns[1].name = "Code".into();
    schema.tables[1].native.as_mut().unwrap().checks[0]
        .expression
        .clear();
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &object,
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("definition")
    );
}

#[test]
fn object_index_scripts_preserve_index_semantics_and_quoting_without_creating_tables() {
    use super::{
        identifier_quoting::IdentifierQuoting,
        object_script::{ObjectScript, generate},
    };
    let mut schema = scripted_schema();
    let metadata = schema.tables[1].native.as_mut().unwrap();
    metadata.indexes[1].disabled = true;
    metadata.indexes[1].options = " WITH (FILLFACTOR = 80)".into();
    metadata.indexes[1].storage = " ON [PRIMARY]".into();
    let sql = generate(
        &schema,
        crate::system(Dbms::SqlServer),
        &ObjectScript::Index(4, Some("IX_Detail_Code".into())),
        IdentifierQuoting::Always,
    )
    .unwrap();
    assert!(sql.contains("CREATE NONCLUSTERED INDEX [IX_Detail_Code] ON [Sales].[Detail] ([Code] DESC) INCLUDE ([rowguid]) WHERE [Code]>0 WITH (FILLFACTOR = 80) ON [PRIMARY];"), "{sql}");
    assert!(sql.contains("ALTER INDEX [IX_Detail_Code] ON [Sales].[Detail] DISABLE;"));
    assert!(!sql.contains("CREATE TABLE"));
    assert!(!sql.contains("PK_Detail"));
    let primary = generate(
        &schema,
        crate::system(Dbms::SqlServer),
        &ObjectScript::Index(1, Some("PK_Parent".into())),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        primary.contains(
            "ALTER TABLE Sales.Parent ADD CONSTRAINT PK_Parent PRIMARY KEY CLUSTERED (ID DESC);"
        ),
        "{primary}"
    );
    schema.tables[0].native.as_mut().unwrap().indexes[1].constraint = true;
    let unique = generate(
        &schema,
        crate::system(Dbms::SqlServer),
        &ObjectScript::Index(1, Some("UX_Parent_Code".into())),
        IdentifierQuoting::Always,
    )
    .unwrap();
    assert!(unique.contains("ADD CONSTRAINT [UX_Parent_Code] UNIQUE NONCLUSTERED ([Code] ASC);"));
    assert!(!unique.contains("CREATE UNIQUE"));
    schema.tables[0].columns[0].primary_key = false;
    schema.tables[0].columns[1].primary_key = true;
    let edited = generate(
        &schema,
        crate::system(Dbms::SqlServer),
        &ObjectScript::Index(1, Some("PK_Parent".into())),
        IdentifierQuoting::Always,
    )
    .unwrap();
    assert!(edited.contains("PRIMARY KEY CLUSTERED ([Code]);"));
    schema.tables[0].columns[1].nullable = true;
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &ObjectScript::Index(1, Some("PK_Parent".into())),
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("nullable")
    );
}

#[test]
fn object_index_scripts_use_edited_names_and_reject_deleted_or_stale_columns() {
    use super::{
        identifier_quoting::IdentifierQuoting,
        object_script::{ObjectScript, generate},
    };
    let mut schema = scripted_schema();
    let object = ObjectScript::Index(1, Some("UX_Parent_Code".into()));
    schema.tables[0].name = "Order".into();
    schema.tables[0].columns[1].name = "NewCode".into();
    let sql = generate(
        &schema,
        crate::system(Dbms::SqlServer),
        &object,
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(sql.contains("ON Sales.[Order] (NewCode ASC)"), "{sql}");
    schema.tables[0].columns.pop();
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &object,
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("deleted column")
    );
    let mut schema = scripted_schema();
    schema.tables[1].columns[1].name = "NewCode".into();
    let filtered = ObjectScript::Index(4, Some("IX_Detail_Code".into()));
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &filtered,
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("renamed/deleted")
    );
}

#[test]
fn object_index_scripts_isolate_unsupported_definitions_and_validate_missing_objects() {
    use super::{
        identifier_quoting::IdentifierQuoting,
        object_script::{ObjectScript, generate},
    };
    use crate::ddl::metadata::IndexDefinition;
    let mut schema = scripted_schema();
    let metadata = schema.tables[0].native.as_mut().unwrap();
    metadata
        .unsupported
        .push("COLUMNSTORE index 'Unsupported' cannot be scripted yet".into());
    metadata.indexes.push(IndexDefinition {
        name: "Unsupported".into(),
        kind: "COLUMNSTORE".into(),
        columns: vec![("ID".into(), false)],
        ..Default::default()
    });
    let script = |object| {
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &object,
            IdentifierQuoting::Always,
        )
    };
    assert!(script(ObjectScript::Index(1, Some("UX_Parent_Code".into()))).is_ok());
    assert!(
        script(ObjectScript::Index(1, Some("Unsupported".into())))
            .unwrap_err()
            .contains("COLUMNSTORE")
    );
    assert!(script(ObjectScript::Indexes(None)).is_err());
    assert!(script(ObjectScript::Index(999, Some("Missing".into()))).is_err());
    assert!(script(ObjectScript::Index(1, Some("Missing".into()))).is_err());
    assert!(script(ObjectScript::Index(1, None)).is_err());
    assert!(script(ObjectScript::Table(999)).is_err());
    let metadata = schema.tables[0].native.as_mut().unwrap();
    metadata
        .unsupported
        .push("partitioned index 'UX_Parent_Code' cannot be scripted yet".into());
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &ObjectScript::Index(1, Some("UX_Parent_Code".into())),
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("partitioned")
    );
}

#[test]
fn object_index_folders_preserve_xml_spatial_fulltext_and_disable_order() {
    use super::{
        identifier_quoting::IdentifierQuoting,
        object_script::{ObjectScript, generate},
    };
    use crate::ddl::metadata::{FullTextDefinition, IndexDefinition};
    let mut schema = scripted_schema();
    let child = &mut schema.tables[1];
    child
        .columns
        .push(column(12, "Location", "geography", false, true));
    let metadata = child.native.as_mut().unwrap();
    metadata.original_columns = child.columns.clone();
    metadata.indexes.swap(2, 3);
    metadata.indexes.push(IndexDefinition {
        name: "IX_Location".into(),
        kind: "SPATIAL".into(),
        columns: vec![("Location".into(), false)],
        options: " USING GEOGRAPHY_AUTO_GRID WITH (CELLS_PER_OBJECT = 16)".into(),
        ..Default::default()
    });
    metadata.fulltext = Some(FullTextDefinition {
        catalog: "Documents".into(),
        key: "PK_Detail".into(),
        tracking: "AUTO".into(),
        system_stoplist: true,
        enabled: false,
        columns: vec![("Name".into(), None, 1033, true)],
    });
    metadata.indexes[0].disabled = true;
    let sql = generate(
        &schema,
        crate::system(Dbms::SqlServer),
        &ObjectScript::Indexes(Some(4)),
        IdentifierQuoting::Always,
    )
    .unwrap();
    assert!(!sql.contains("CREATE TABLE"));
    assert!(!sql.contains("UX_Parent_Code"));
    assert!(sql.find("CREATE PRIMARY XML").unwrap() < sql.find("USING XML INDEX").unwrap());
    assert!(sql.contains("CREATE SPATIAL INDEX [IX_Location]"));
    assert!(sql.contains("LANGUAGE 1033 STATISTICAL_SEMANTICS"));
    assert!(sql.contains("ALTER FULLTEXT INDEX ON [Sales].[Detail] DISABLE;"));
    assert!(
        sql.find("CREATE FULLTEXT INDEX").unwrap() < sql.find("ALTER INDEX [PK_Detail]").unwrap()
    );
    let fulltext = generate(
        &schema,
        crate::system(Dbms::SqlServer),
        &ObjectScript::Index(4, None),
        IdentifierQuoting::Always,
    )
    .unwrap();
    assert_eq!(fulltext.matches("CREATE FULLTEXT INDEX").count(), 1);
    assert!(!fulltext.contains("ADD CONSTRAINT"));
    schema.tables[1]
        .native
        .as_mut()
        .unwrap()
        .unsupported
        .push("custom full-text stoplists/search property lists are not supported yet".into());
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &ObjectScript::Index(4, None),
            IdentifierQuoting::Always
        )
        .is_err()
    );
}

#[test]
fn object_single_table_scripts_keep_external_foreign_keys_without_creating_other_tables() {
    use super::{
        identifier_quoting::IdentifierQuoting,
        object_script::{ObjectScript, generate},
    };
    let mut schema = scripted_schema();
    schema.tables[0]
        .native
        .as_mut()
        .unwrap()
        .unsupported
        .push("temporal tables are not supported yet".into());
    let sql = generate(
        &schema,
        crate::system(Dbms::SqlServer),
        &ObjectScript::Table(4),
        IdentifierQuoting::Always,
    )
    .unwrap();
    assert_eq!(sql.matches("CREATE TABLE").count(), 1, "{sql}");
    assert!(sql.contains("CREATE TABLE [Sales].[Detail]"));
    assert!(sql.contains("REFERENCES [Sales].[Parent] ([Code])"));
    assert!(!sql.contains("CREATE TABLE [Sales].[Parent]"));
    assert!(!sql.contains("CREATE UNIQUE NONCLUSTERED INDEX [UX_Parent_Code]"));
    schema.tables[1].columns[5].data_type = "text".into();
    for table in &mut schema.tables {
        table.name = format!("{}.{}", table.schema_name.take().unwrap(), table.name);
    }
    let sql = generate(
        &schema,
        crate::system(Dbms::Sqlite),
        &ObjectScript::Table(4),
        IdentifierQuoting::Always,
    )
    .unwrap();
    assert_eq!(sql.matches("CREATE TABLE").count(), 1);
    assert!(sql.contains("REFERENCES \"Sales.Parent\" (\"Code\")"));
    assert!(
        generate(
            &schema,
            crate::system(Dbms::Sqlite),
            &ObjectScript::Indexes(None),
            IdentifierQuoting::Always
        )
        .is_err()
    );
}

#[test]
fn object_view_folder_scripts_escape_batch_definitions_and_report_inaccessible_views() {
    use super::{
        identifier_quoting::IdentifierQuoting,
        object_script::{ObjectScript, generate},
    };
    let mut schema = scripted_schema();
    schema.views.push(crate::diagram::models::DatabaseView {
        name: "Example".into(),
        schema_name: Some("dbo".into()),
        definition: Some("CREATE VIEW dbo.Example AS SELECT 'x' AS Value".into()),
        postgres_materialized: None, sql_server: None,
        triggers: Vec::new(),
    });
    let sql = generate(
        &schema,
        crate::system(Dbms::SqlServer),
        &ObjectScript::Views,
        IdentifierQuoting::Always,
    )
    .unwrap();
    assert!(sql.contains("EXEC(N'CREATE VIEW [dbo].[Example] AS SELECT ''x'' AS Value');"));
    schema.views[0].definition = None;
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &ObjectScript::Views,
            IdentifierQuoting::Always
        )
        .unwrap_err()
        .contains("inaccessible")
    );
}

#[test]
fn sql_server_model_script_preserves_imported_table_indexes() {
    let schema = scripted_schema();
    let sql = super::generate(&schema, crate::system(Dbms::SqlServer), IdentifierQuoting::Always).unwrap();
    assert!(sql.contains("CREATE UNIQUE NONCLUSTERED INDEX [UX_Parent_Code]"), "{sql}");
    assert!(sql.contains("INCLUDE ([rowguid]) WHERE [Code]>0"), "{sql}");
}

#[test]
fn table_script_preserves_representative_sql_server_definitions_and_order() {
    let schema = scripted_schema();
    let sql = script_tables(&schema, Dbms::SqlServer).unwrap();
    for fragment in [
        "CREATE SCHEMA [Sales]",
        "CREATE TYPE [dbo].[Name]",
        "[ID] int IDENTITY(10,2) NOT FOR REPLICATION NOT NULL",
        "[Total] AS ([Code]*(2)) PERSISTED",
        "[rowguid] uniqueidentifier ROWGUIDCOL NOT NULL CONSTRAINT [DF_Detail_guid] DEFAULT (newid())",
        "[Document] xml (CONTENT [Sales].[DocumentSchema]) NULL",
        "CONSTRAINT [PK_Parent] PRIMARY KEY CLUSTERED ([ID] DESC)",
        "CREATE UNIQUE NONCLUSTERED INDEX [UX_Parent_Code]",
        "INCLUDE ([rowguid]) WHERE [Code]>0",
        "CREATE PRIMARY XML INDEX [PXML_Detail]",
        "USING XML INDEX [PXML_Detail] FOR PATH",
        "CONSTRAINT [CK_Detail_Code] CHECK (([Code]>=(0)))",
        "ON DELETE CASCADE NOT FOR REPLICATION",
        "ON [PRIMARY] TEXTIMAGE_ON [PRIMARY]",
    ] {
        assert!(sql.contains(fragment), "Missing {fragment} in {sql}");
    }
    assert!(sql.find("CREATE TYPE").unwrap() < sql.find("CREATE TABLE").unwrap());
    assert!(sql.find("CREATE XML SCHEMA COLLECTION").unwrap() < sql.find("CREATE TABLE").unwrap());
    assert!(
        sql.find("CREATE UNIQUE NONCLUSTERED INDEX").unwrap()
            < sql.find("ADD CONSTRAINT [FK_Detail_Code]").unwrap()
    );
    assert!(!sql.contains("    UNIQUE ([Code])"));
    assert!(!sql.lines().any(|line| line.trim() == "GO"));
    assert_eq!(
        sql,
        script_tables(
            &serde_json::from_str::<Schema>(&serde_json::to_string(&schema).unwrap()).unwrap(),
            Dbms::SqlServer
        )
        .unwrap()
    );
}

#[test]
fn table_script_uses_physical_edits_and_rejects_stale_expression_or_index_references() {
    let mut schema = scripted_schema();
    schema.tables[0].name = "EditedParent".into();
    schema.tables[0].columns[1].name = "EditedCode".into();
    let sql = script_tables(&schema, Dbms::SqlServer).unwrap();
    assert!(sql.contains("ON [Sales].[EditedParent] ([EditedCode] ASC)"));
    assert!(sql.contains("REFERENCES [Sales].[EditedParent] ([EditedCode])"));
    schema.tables[1].columns[1].name = "Renamed".into();
    assert!(
        script_tables(&schema, Dbms::SqlServer)
            .unwrap_err()
            .contains("expressions")
    );
    schema.tables[1].columns[1].name = "Code".into();
    schema.tables[0].columns[0].primary_key = false;
    schema.tables[0].columns[1].primary_key = true;
    let sql = script_tables(&schema, Dbms::SqlServer).unwrap();
    assert!(sql.contains("CONSTRAINT [PK_Parent] PRIMARY KEY CLUSTERED ([EditedCode])"));
    schema.tables[0].columns[1].data_type = "varchar(max)".into();
    schema.relationships.clear();
    assert!(script_tables(&schema, Dbms::SqlServer).is_err());
}

#[test]
fn table_script_reports_unsupported_metadata_without_partial_success() {
    let mut schema = scripted_schema();
    schema.tables[0]
        .native
        .as_mut()
        .unwrap()
        .unsupported
        .push("partitioned tables are not supported yet".into());
    assert!(
        script_tables(&schema, Dbms::SqlServer)
            .unwrap_err()
            .contains("partitioned")
    );
    let mut schema = scripted_schema();
    schema.tables[1].columns[0].data_type = "bigint".into();
    assert!(
        script_tables(&schema, Dbms::SqlServer)
            .unwrap_err()
            .contains("Identity")
    );
}

#[test]
fn table_script_emits_spatial_fulltext_and_constraint_states_once() {
    use crate::ddl::metadata::*;
    let mut schema = scripted_schema();
    let child = &mut schema.tables[1];
    child
        .columns
        .push(column(12, "Location", "geography", false, true));
    let metadata = child.native.as_mut().unwrap();
    metadata.original_columns = child.columns.clone();
    metadata.indexes.push(IndexDefinition {
        name: "IX_Location".into(),
        kind: "SPATIAL".into(),
        columns: vec![("Location".into(), false)],
        options: " USING GEOGRAPHY_AUTO_GRID WITH (CELLS_PER_OBJECT = 16)".into(),
        ..Default::default()
    });
    metadata.fulltext = Some(FullTextDefinition {
        catalog: "Documents".into(),
        key: "PK_Detail".into(),
        tracking: "AUTO".into(),
        system_stoplist: true,
        enabled: false,
        columns: vec![("Name".into(), None, 1033, false)],
    });
    let foreign = metadata.foreign_keys.get_mut("fk").unwrap();
    foreign.disabled = true;
    foreign.untrusted = true;
    metadata.checks[0].untrusted = true;
    let sql = script_tables(&schema, Dbms::SqlServer).unwrap();
    assert!(sql.contains("CREATE SPATIAL INDEX [IX_Location] ON [Sales].[Detail] ([Location]) USING GEOGRAPHY_AUTO_GRID"));
    assert_eq!(sql.matches("CREATE FULLTEXT INDEX").count(), 1);
    assert!(sql.contains("([Name] LANGUAGE 1033) KEY INDEX [PK_Detail] ON [Documents] WITH (CHANGE_TRACKING = AUTO, STOPLIST = SYSTEM)"));
    assert!(sql.contains("ALTER FULLTEXT INDEX ON [Sales].[Detail] DISABLE"));
    assert!(sql.contains("WITH NOCHECK ADD CONSTRAINT [FK_Detail_Code]"));
    assert!(sql.contains("NOCHECK CONSTRAINT [FK_Detail_Code]"));
    assert!(sql.contains("WITH NOCHECK ADD CONSTRAINT [CK_Detail_Code]"));
}

#[test]
fn table_script_keeps_referenced_uniqueness_when_a_physical_primary_key_changes() {
    let mut schema = scripted_schema();
    schema.relationships[0].to_column = 2;
    schema.relationships[0]
        .foreign_key
        .as_mut()
        .unwrap()
        .to_column = 2;
    schema.tables[0].columns[0].primary_key = false;
    schema.tables[0].columns[1].primary_key = true;
    let sql = script_tables(&schema, Dbms::SqlServer).unwrap();
    assert!(sql.contains("    UNIQUE ([ID])"));
    assert!(sql.contains("REFERENCES [Sales].[Parent] ([ID])"));
}

#[test]
fn sql_server_generates_composite_and_unique_foreign_keys_separately() {
    let mut model = Schema {
        tables: vec![
            table(
                1,
                "SpecialOfferProduct",
                vec![
                    column(2, "SpecialOfferID", "int", true, false),
                    column(3, "ProductID", "int", true, false),
                    column(4, "Code", "int", false, false),
                ],
            ),
            table(
                5,
                "SalesOrderDetail",
                vec![
                    column(6, "Offer", "int", false, false),
                    column(7, "Product", "int", false, false),
                    column(8, "Code", "int", false, false),
                    column(9, "OtherOffer", "int", false, false),
                    column(10, "OtherProduct", "int", false, false),
                ],
            ),
        ],
        relationships: vec![
            imported_link(11, 5, 6, 1, 2, "first", 0, 2),
            imported_link(12, 5, 7, 1, 3, "first", 1, 2),
            imported_link(13, 5, 8, 1, 4, "unique", 0, 1),
            imported_link(14, 5, 9, 1, 2, "second", 0, 2),
            imported_link(15, 5, 10, 1, 3, "second", 1, 2),
        ],
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    };
    for table in &mut model.tables {
        table.schema_name = Some("Sales".into());
    }
    let serialized = serde_json::to_string(&model).unwrap();
    let restored: Schema = serde_json::from_str(&serialized).unwrap();
    let ddl = generate(&restored, Dbms::SqlServer).unwrap();
    assert!(ddl.contains("PRIMARY KEY ([SpecialOfferID], [ProductID])"));
    assert!(ddl.contains("UNIQUE ([Code])"));
    assert!(ddl.contains("FOREIGN KEY ([Offer], [Product]) REFERENCES [Sales].[SpecialOfferProduct] ([SpecialOfferID], [ProductID])"));
    assert!(ddl.contains("FOREIGN KEY ([OtherOffer], [OtherProduct]) REFERENCES [Sales].[SpecialOfferProduct] ([SpecialOfferID], [ProductID])"));
    assert!(ddl.contains("FOREIGN KEY ([Code]) REFERENCES [Sales].[SpecialOfferProduct] ([Code])"));
    let mut damaged = restored.clone();
    damaged.relationships.remove(1);
    assert!(
        generate(&damaged, Dbms::SqlServer)
            .unwrap_err()
            .contains("incomplete")
    );
    let mut damaged = restored;
    damaged.relationships[0].from_column = 9;
    assert!(
        generate(&damaged, Dbms::SqlServer)
            .unwrap_err()
            .contains("changed")
    );
}

#[test]
fn sqlite_imported_composite_and_unique_keys_generate_executable_constraints() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.db");
    let source = Connection::open(&path).unwrap();
    source
        .execute_batch(
            "CREATE TABLE parent (a INTEGER, b INTEGER, code TEXT UNIQUE, PRIMARY KEY (a, b));
         CREATE TABLE child (a INTEGER, b INTEGER, code TEXT,
             FOREIGN KEY (a, b) REFERENCES parent(a, b),
             FOREIGN KEY (code) REFERENCES parent(code));",
        )
        .unwrap();
    drop(source);
    let preview = crate::dbms::sqlite::import::infer_file(&path).unwrap();
    let model = Schema::from_plan(&preview.plan().unwrap());
    let ddl = generate(&model, Dbms::Sqlite).unwrap();
    assert!(ddl.contains("FOREIGN KEY (\"a\", \"b\") REFERENCES \"parent\" (\"a\", \"b\")"));
    assert!(ddl.contains("UNIQUE (\"code\")"));
    let target = Connection::open_in_memory().unwrap();
    target.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    target.execute_batch(&ddl).unwrap();
    target
        .execute_batch(
            "INSERT INTO parent VALUES (1, 2, 'x'); INSERT INTO child VALUES (1, 2, 'x');",
        )
        .unwrap();
    assert!(
        target
            .execute("INSERT INTO child VALUES (1, 3, 'x')", [])
            .is_err()
    );
    assert!(
        target
            .execute("INSERT INTO child VALUES (1, 2, 'missing')", [])
            .is_err()
    );
    assert!(
        target
            .execute("INSERT INTO parent VALUES (3, 4, 'x')", [])
            .is_err()
    );
}

fn schema() -> Schema {
    Schema {
        tables: vec![
            table(
                1,
                "parent\" table",
                vec![
                    column(2, "p\"k", "INTEGER", true, false),
                    column(3, "child", "INTEGER", false, true),
                ],
            ),
            table(
                4,
                "child",
                vec![
                    column(5, "id", "INTEGER", true, false),
                    column(6, "parent", "INTEGER", false, true),
                    column(7, "name", "VARCHAR", false, false),
                ],
            ),
        ],
        relationships: vec![
            link(8, 1, 3, 4, 5),
            link(9, 4, 6, 1, 2),
            link(10, 4, 5, 4, 5),
        ],
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    }
}

#[test]
fn sqlite_executes_cycles_and_enforces_foreign_keys() {
    let mut schema = schema();
    schema.tables[1].columns[2].length = Some(42);
    let ddl = generate(&schema, Dbms::Sqlite).unwrap();
    assert!(ddl.contains("\"parent\"\" table\""));
    assert!(ddl.contains("\"p\"\"k\" INTEGER NOT NULL"));
    assert!(ddl.contains("\"name\" VARCHAR(42) NOT NULL"));
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    db.execute_batch(&ddl).unwrap();
    db.execute_batch("INSERT INTO \"parent\"\" table\" VALUES (1, NULL); INSERT INTO child VALUES (2, 1, 'ok'); UPDATE \"parent\"\" table\" SET child = 2 WHERE \"p\"\"k\" = 1;").unwrap();
    assert!(
        db.execute("INSERT INTO child VALUES (3, 99, 'bad')", [])
            .is_err()
    );
    assert!(
        db.execute("INSERT INTO child VALUES (4, 1, NULL)", [])
            .is_err()
    );
}

#[test]
fn sqlite_composite_primary_key_executes_and_is_required() {
    let schema = Schema {
        tables: vec![table(
            1,
            "pair",
            vec![
                column(2, "a", "INTEGER", true, false),
                column(3, "b", "TEXT", true, false),
            ],
        )],
        relationships: vec![],
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    };
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(&generate(&schema, Dbms::Sqlite).unwrap())
        .unwrap();
    db.execute("INSERT INTO pair VALUES (1, 'x')", []).unwrap();
    assert!(db.execute("INSERT INTO pair VALUES (1, 'x')", []).is_err());
    assert!(
        db.execute("INSERT INTO pair VALUES (NULL, 'y')", [])
            .is_err()
    );
}

#[test]
fn sql_server_exact_ddl_with_schema_quoting_cycles_and_self_link() {
    let mut schema = schema();
    schema.tables[0].schema_name = Some("sa]les".into());
    schema.tables[0].name = "parent.name".into();
    schema.tables[0].columns[0].name = "p]k".into();
    schema.tables[1].schema_name = Some("dbo".into());
    schema.tables[1].name = "child".into();
    schema.tables[1].columns[2].data_type = "nvarchar(max)".into();
    schema.tables[0].columns[0].data_type = "int".into();
    schema.tables[0].columns[1].data_type = "int".into();
    schema.tables[1].columns[0].data_type = "int".into();
    schema.tables[1].columns[1].data_type = "int".into();
    assert_eq!(
        generate(&schema, Dbms::SqlServer).unwrap(),
        concat!(
            "CREATE TABLE [sa]]les].[parent.name] (\n",
            "    [p]]k] int NOT NULL,\n    [child] int NULL,\n    PRIMARY KEY ([p]]k])\n);\n\n",
            "CREATE TABLE [dbo].[child] (\n",
            "    [id] int NOT NULL,\n    [parent] int NULL,\n    [name] nvarchar(max) NOT NULL,\n",
            "    PRIMARY KEY ([id])\n);\n\n",
            "ALTER TABLE [sa]]les].[parent.name] ADD FOREIGN KEY ([child]) REFERENCES [dbo].[child] ([id]);\n\n",
            "ALTER TABLE [dbo].[child] ADD FOREIGN KEY ([parent]) REFERENCES [sa]]les].[parent.name] ([p]]k]);\n\n",
            "ALTER TABLE [dbo].[child] ADD FOREIGN KEY ([id]) REFERENCES [dbo].[child] ([id]);"
        )
    );
}

#[test]
fn rejects_invalid_relationships_and_unrepresentable_keys() {
    for dbms in [Dbms::Sqlite, Dbms::SqlServer] {
        let mut model = schema();
        model.relationships[0].to_table = 999;
        assert!(
            generate(&model, dbms)
                .unwrap_err()
                .contains("missing target table")
        );
        let mut model = schema();
        model.relationships[0].from_column = 999;
        assert!(
            generate(&model, dbms)
                .unwrap_err()
                .contains("missing source column")
        );
        let mut model = schema();
        model.relationships.push(link(11, 1, 3, 4, 5));
        assert!(
            generate(&model, dbms)
                .unwrap_err()
                .contains("Duplicate relationship")
        );
        let mut model = schema();
        model.tables[1].columns[1].primary_key = true;
        model.tables[1].columns[1].nullable = false;
        assert!(
            generate(&model, dbms)
                .unwrap_err()
                .contains("composite keys")
        );
        let mut model = schema();
        model.relationships[0].to_column = 6;
        assert!(
            generate(&model, dbms)
                .unwrap_err()
                .contains("sole primary key")
        );
    }
}

#[test]
fn rejects_bad_identifiers_ids_and_nullable_primary_keys() {
    for dbms in [Dbms::Sqlite, Dbms::SqlServer] {
        let mut model = schema();
        model.tables[0].name = " ".into();
        assert!(generate(&model, dbms).is_err());
        let mut model = schema();
        model.tables[0].columns[0].name = "bad\0name".into();
        assert!(generate(&model, dbms).is_err());
        let mut model = schema();
        model.tables[0].columns[1].name = model.tables[0].columns[0].name.to_uppercase();
        assert!(
            generate(&model, dbms)
                .unwrap_err()
                .contains("Duplicate column")
        );
        let mut model = schema();
        model.tables[1].name = model.tables[0].name.to_uppercase();
        assert!(
            generate(&model, dbms)
                .unwrap_err()
                .contains("Duplicate table")
        );
        let mut model = schema();
        model.tables[0].columns[0].nullable = true;
        assert!(generate(&model, dbms).unwrap_err().contains("nullable"));
        let mut model = schema();
        model.tables[0].columns[0].id = model.tables[0].id;
        assert!(generate(&model, dbms).unwrap_err().contains("Duplicate ID"));
    }
}

#[test]
fn validates_native_type_syntax_and_lengths() {
    let mut model = Schema {
        tables: vec![table(1, "t", vec![column(2, "value", "int", false, true)])],
        relationships: vec![],
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    };
    for ty in [
        "",
        "int; DROP TABLE t",
        "int) NOT NULL",
        "int --comment",
        "int /*x*/",
        "int NULL",
        "int(2) DEFAULT 1",
        "int(1,2,3)",
        "int(1); SELECT 1",
    ] {
        model.tables[0].columns[0].data_type = ty.into();
        assert!(generate(&model, Dbms::Sqlite).is_err(), "{ty}");
        assert!(generate(&model, Dbms::SqlServer).is_err(), "{ty}");
    }
    for ty in [
        "nvarchar(max)",
        "decimal(18, 4)",
        "time(7)",
        "datetime2(3)",
        "float(53)",
        "double precision",
        "[my schema].[my]]type]",
        "[my schema].[my(type]",
    ] {
        model.tables[0].columns[0].data_type = ty.into();
        assert!(generate(&model, Dbms::SqlServer).is_ok(), "{ty}");
    }
    for ty in [
        "int(4)",
        "decimal(max)",
        "time(8)",
        "float(54)",
        "nvarchar(4001)",
        "dbo..foo",
    ] {
        model.tables[0].columns[0].data_type = ty.into();
        assert!(generate(&model, Dbms::SqlServer).is_err(), "{ty}");
    }
    model.tables[0].columns[0].data_type = "decimal(18,4)".into();
    model.tables[0].columns[0].length = Some(5);
    assert!(
        generate(&model, Dbms::SqlServer)
            .unwrap_err()
            .contains("already has parameters")
    );
    assert!(
        generate(&model, Dbms::Sqlite)
            .unwrap_err()
            .contains("already has parameters")
    );
    model.tables[0].columns[0].data_type = "VARCHAR".into();
    assert!(
        generate(&model, Dbms::Sqlite)
            .unwrap()
            .contains("VARCHAR(5)")
    );
    assert!(
        generate(&model, Dbms::SqlServer)
            .unwrap()
            .contains("VARCHAR(5)")
    );
    model.tables[0].columns[0].length = Some(0);
    assert!(generate(&model, Dbms::Sqlite).is_err());
}

#[test]
fn sql_server_rejects_incompatible_foreign_key_types() {
    let mut model = schema();
    model.tables[0].columns[1].data_type = "bigint".into();
    assert!(
        generate(&model, Dbms::SqlServer)
            .unwrap_err()
            .contains("incompatible")
    );
}

#[test]
fn sql_server_rejects_non_indexable_key_types() {
    let mut model = schema();
    model.tables[0].columns[0].data_type = "nvarchar(max)".into();
    assert!(
        generate(&model, Dbms::SqlServer)
            .unwrap_err()
            .contains("cannot be used as a key")
    );
    model.tables[0].columns[0].data_type = "xml".into();
    assert!(
        generate(&model, Dbms::SqlServer)
            .unwrap_err()
            .contains("cannot be used as a key")
    );
}

fn synonym(
    server: Option<&str>,
    database: Option<&str>,
    schema: Option<&str>,
    object: Option<&str>,
) -> crate::ddl::metadata::SynonymDefinition {
    crate::ddl::metadata::SynonymDefinition {
        schema: "odd]schema".into(),
        name: "Order".into(),
        base_object_name: "[raw target]".into(),
        server: server.map(Into::into),
        database: database.map(Into::into),
        base_schema: schema.map(Into::into),
        object: object.map(Into::into),
    }
}

#[test]
fn synonym_scripts_requote_every_target_shape_and_pass_syntax_checking() {
    let mut schema = Schema::from_plan(&crate::import::plan::ImportPlan {
        tables: vec![],
        links: vec![],
    });
    for (definition, always, minimal) in [
        (
            synonym(None, None, None, Some("Customer")),
            "[Customer]",
            "Customer",
        ),
        (
            synonym(None, None, Some("Sales"), Some("Customer")),
            "[Sales].[Customer]",
            "Sales.Customer",
        ),
        (
            synonym(None, Some("Other DB"), Some("dbo"), Some("Table")),
            "[Other DB].[dbo].[Table]",
            "[Other DB].dbo.[Table]",
        ),
        (
            synonym(None, Some("Other"), None, Some("Customer")),
            "[Other]..[Customer]",
            "Other..Customer",
        ),
        (
            synonym(Some("Linked"), Some("Other"), Some("dbo"), Some("x]y")),
            "[Linked].[Other].[dbo].[x]]y]",
            "Linked.Other.dbo.[x]]y]",
        ),
        (
            synonym(Some("Linked"), Some("Other"), None, Some("Customer")),
            "[Linked].[Other]..[Customer]",
            "Linked.Other..Customer",
        ),
    ] {
        schema.synonyms = vec![definition];
        for (quoting, target) in [
            (IdentifierQuoting::Always, always),
            (IdentifierQuoting::default(), minimal),
        ] {
            let sql = super::object_script::generate(
                &schema,
                crate::system(Dbms::SqlServer),
                &super::object_script::ObjectScript::Synonym("odd]schema.Order".into()),
                quoting,
            )
            .unwrap();
            assert!(
                sql.contains(&format!(
                    "CREATE SYNONYM [odd]]schema].[Order] FOR {target};"
                )),
                "{sql}"
            );
            assert!(sql.contains("IF SCHEMA_ID(N'odd]schema') IS NULL"), "{sql}");
            let errors = crate::dbms::sql_server::syntax::check_all(&sql);
            assert!(errors.is_empty(), "{sql}\n{errors:?}");
        }
    }
    let all = crate::dbms::sql_server::script::synonym::generate(&schema, None, Default::default())
        .unwrap();
    assert!(
        all.starts_with("-- Synonym targets are resolved when used"),
        "{all}"
    );
    assert!(
        super::object_script::generate(
            &schema,
            crate::system(Dbms::Sqlite),
            &super::object_script::ObjectScript::Synonyms,
            Default::default()
        )
        .is_err()
    );
    assert!(
        crate::dbms::sql_server::script::synonym::generate(
            &schema,
            Some("dbo.Missing"),
            Default::default()
        )
        .is_err()
    );
}

#[test]
fn synonym_scripts_reject_unparseable_or_incomplete_targets() {
    for definition in [
        synonym(None, None, None, None),
        synonym(Some("Linked"), None, Some("dbo"), Some("Customer")),
        synonym(None, None, Some(" "), Some("Customer")),
        synonym(None, None, None, Some("")),
    ] {
        let error =
            crate::dbms::sql_server::script::synonym::statement(&definition, Default::default())
                .unwrap_err();
        assert!(error.contains("[raw target]"), "{error}");
    }
    let mut unnamed = synonym(None, None, None, Some("Customer"));
    unnamed.name = " ".into();
    assert!(
        crate::dbms::sql_server::script::synonym::statement(&unnamed, Default::default()).is_err()
    );
}

#[test]
fn synonym_metadata_round_trips_and_detects_model_edits() {
    let mut schema = Schema::from_plan(&crate::import::plan::ImportPlan {
        tables: vec![],
        links: vec![],
    });
    let old = serde_json::to_value(&schema).unwrap();
    assert!(old.get("synonyms").is_none());
    let baseline = schema.definition_key(true);
    assert!(
        serde_json::from_value::<Schema>(old)
            .unwrap()
            .synonyms
            .is_empty()
    );
    schema
        .synonyms
        .push(synonym(None, Some("Other"), None, Some("Customer")));
    assert_ne!(baseline, schema.definition_key(true));
    schema.remember_database_state();
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert!(schema == restored);
    schema.synonyms[0].object = Some("Supplier".into());
    assert!(schema.edited_since_database(&restored));
}

#[test]
fn synonym_syntax_checks_malformed_statements() {
    for sql in [
        "CREATE SYNONYM;",
        "CREATE SYNONYM dbo.s;",
        "CREATE SYNONYM dbo.s FOR;",
        "CREATE SYNONYM dbo.s TO dbo.t;",
        "CREATE SYNONYM dbo.s FOR a.b.c.d.e;",
        "CREATE SYNONYM dbo.s FOR a.;",
        "CREATE SYNONYM dbo.s FOR a..;",
        "CREATE SYNONYM a.b.c FOR dbo.t;",
    ] {
        assert!(
            !crate::dbms::sql_server::syntax::check_all(sql).is_empty(),
            "{sql}"
        );
    }
    for sql in [
        "CREATE SYNONYM s FOR t;",
        "CREATE SYNONYM [dbo].[s] FOR [srv].[db].[dbo].[t];",
        "CREATE SYNONYM dbo.s FOR db..t;",
        "create synonym dbo.s for srv.db..t\nSELECT 1;",
    ] {
        assert!(
            crate::dbms::sql_server::syntax::check_all(sql).is_empty(),
            "{sql}"
        );
    }
}

fn catalog_schema() -> Schema {
    use crate::ddl::metadata::*;
    let mut schema = Schema::from_plan(&crate::import::plan::ImportPlan {
        tables: vec![],
        links: vec![],
    });
    let column = |name: &str, data_type: &str| TableTypeColumn {
        name: name.into(),
        data_type: data_type.into(),
        type_schema: None,
        nullable: false,
        collation: None,
        identity: None,
        default: None,
        computed: None,
        persisted: false,
        rowguid: false,
    };
    schema.catalog = DatabaseCatalog {
        schemas: vec![SchemaDefinition { name: "Sales".into(), owner: "dbo".into() },
            SchemaDefinition { name: "odd]name".into(), owner: "Reporter".into() }],
        data_types: vec![DataTypeDefinition { schema: "dbo".into(), name: "Phone".into(), base_type: "nvarchar(25)".into(), nullable: true, unsupported: vec![] },
            DataTypeDefinition { schema: "dbo".into(), name: "Flag".into(), base_type: "bit".into(), nullable: false, unsupported: vec![] }],
        table_types: vec![TableTypeDefinition {
            schema: "dbo".into(), name: "OrderLines".into(),
            columns: vec![
                TableTypeColumn { identity: Some(("1".into(), "1".into())), ..column("Id", "int") },
                TableTypeColumn { collation: Some("Latin1_General_CI_AS".into()), nullable: true, ..column("Note", "nvarchar(max)") },
                TableTypeColumn { type_schema: Some("dbo".into()), ..column("Phone", "Phone") },
                TableTypeColumn { default: Some("((1))".into()), ..column("Quantity", "decimal(18,2)") },
                TableTypeColumn { computed: Some("([Quantity]*(2))".into()), persisted: true, ..column("Twice", "") },
            ],
            indexes: vec![
                TableTypeIndex { name: "PK__x".into(), primary: true, unique_constraint: false, clustered: true, hash_buckets: None,
                    columns: vec![TableTypeIndexColumn { name: "Id".into(), descending: false }] },
                TableTypeIndex { name: "UQ__x".into(), primary: false, unique_constraint: true, clustered: false, hash_buckets: None,
                    columns: vec![TableTypeIndexColumn { name: "Phone".into(), descending: true }] },
                TableTypeIndex { name: "IX_Quantity".into(), primary: false, unique_constraint: false, clustered: false, hash_buckets: None,
                    columns: vec![TableTypeIndexColumn { name: "Quantity".into(), descending: false }] },
            ],
            checks: vec!["([Quantity]>(0))".into()], memory_optimized: false, unsupported: vec![],
        }, TableTypeDefinition {
            schema: "dbo".into(), name: "Keys".into(), columns: vec![column("Id", "int")],
            indexes: vec![TableTypeIndex { name: "PK__k".into(), primary: true, unique_constraint: false, clustered: false,
                hash_buckets: Some("1024".into()), columns: vec![TableTypeIndexColumn { name: "Id".into(), descending: false }] }],
            checks: vec![], memory_optimized: true, unsupported: vec![],
        }],
        xml_schema_collections: vec![XmlSchemaCollection { schema: "Production".into(), name: "Manuals".into(),
            content: Some("<xsd:schema xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" targetNamespace=\"urn:it's\"/>".into()) }],
        database_triggers: vec![DatabaseTrigger { name: "ddlLog".into(), ansi: true, quoted: false, disabled: true, unsupported: vec![],
            sql: Some("-- audit\nCREATE TRIGGER [ddlLog] ON DATABASE FOR DDL_DATABASE_LEVEL_EVENTS AS\nBEGIN\n  PRINT 'x';\nEND".into()) }],
        partition_functions: vec![PartitionFunction { name: "pfDates".into(), parameter_type: "date".into(), parameter_type_schema: None, range_right: true,
            values: vec![Some(PartitionValue { base_type: "date".into(), value: "2024-01-01".into() }), None] },
            PartitionFunction { name: "pfIds".into(), parameter_type: "int".into(), parameter_type_schema: None, range_right: false,
            values: vec![Some(PartitionValue { base_type: "int".into(), value: "-5".into() }), Some(PartitionValue { base_type: "int".into(), value: "100".into() })] }],
        partition_schemes: vec![PartitionScheme { name: "psDates".into(), function: "pfDates".into(),
            filegroups: vec!["PRIMARY".into(), "FG 2".into(), "PRIMARY".into()] }],
        ..Default::default()
    };
    schema
}

#[test]
fn catalog_scripts_cover_every_database_object_kind_and_pass_syntax_checking() {
    use super::{
        metadata::CatalogKind,
        object_script::{ObjectScript, generate},
    };
    let schema = catalog_schema();
    let expected: [(CatalogKind, &[&str]); 7] = [
        (
            CatalogKind::Schema,
            &[
                "IF SCHEMA_ID(N'Sales') IS NULL EXEC(N'CREATE SCHEMA [Sales]');",
                "-- Owner Reporter is not scripted.\nIF SCHEMA_ID(N'odd]name') IS NULL EXEC(N'CREATE SCHEMA [odd]]name]');",
            ],
        ),
        (
            CatalogKind::DataType,
            &[
                "CREATE TYPE [dbo].[Phone] FROM nvarchar(25) NULL;",
                "CREATE TYPE [dbo].[Flag] FROM bit NOT NULL;",
            ],
        ),
        (
            CatalogKind::TableType,
            &[
                "CREATE TYPE [dbo].[OrderLines] AS TABLE (",
                "    [Id] int IDENTITY(1,1) NOT NULL,",
                "    [Note] nvarchar(max) COLLATE Latin1_General_CI_AS NULL,",
                "    [Phone] [dbo].[Phone] NOT NULL,",
                "    [Quantity] decimal(18,2) NOT NULL DEFAULT ((1)),",
                "    [Twice] AS ([Quantity]*(2)) PERSISTED NOT NULL,",
                "    PRIMARY KEY CLUSTERED ([Id] ASC),",
                "    UNIQUE NONCLUSTERED ([Phone] DESC),",
                "    INDEX [IX_Quantity] NONCLUSTERED ([Quantity] ASC),",
                "    CHECK ([Quantity]>(0))\n);",
                "    PRIMARY KEY NONCLUSTERED HASH ([Id]) WITH (BUCKET_COUNT = 1024)\n)\nWITH (MEMORY_OPTIMIZED = ON);",
            ],
        ),
        (
            CatalogKind::XmlSchemaCollection,
            &[
                "CREATE XML SCHEMA COLLECTION [Production].[Manuals] AS N'<xsd:schema",
                "urn:it''s",
            ],
        ),
        (
            CatalogKind::DatabaseTrigger,
            &[
                "SET QUOTED_IDENTIFIER OFF;",
                "EXEC(N'-- audit",
                "CREATE TRIGGER [ddlLog] ON DATABASE",
                "PRINT ''x'';",
                "DISABLE TRIGGER [ddlLog] ON DATABASE;",
            ],
        ),
        (
            CatalogKind::PartitionFunction,
            &[
                "CREATE PARTITION FUNCTION [pfDates](date) AS RANGE RIGHT FOR VALUES (N'2024-01-01', NULL);",
                "CREATE PARTITION FUNCTION [pfIds](int) AS RANGE LEFT FOR VALUES (-5, 100);",
            ],
        ),
        (
            CatalogKind::PartitionScheme,
            &[
                "CREATE PARTITION SCHEME [psDates] AS PARTITION [pfDates] TO ([PRIMARY], [FG 2], [PRIMARY]);",
            ],
        ),
    ];
    for (kind, fragments) in expected {
        for quoting in [IdentifierQuoting::Always, IdentifierQuoting::default()] {
            let sql = generate(
                &schema,
                crate::system(Dbms::SqlServer),
                &ObjectScript::Catalog(kind, None),
                quoting,
            )
            .unwrap();
            if quoting == IdentifierQuoting::Always {
                for fragment in fragments {
                    assert!(
                        sql.contains(fragment),
                        "{kind:?}: missing {fragment}\n{sql}"
                    );
                }
            }
            let errors = crate::dbms::sql_server::syntax::check_all(&sql);
            assert!(errors.is_empty(), "{kind:?}\n{sql}\n{errors:?}");
        }
        let first = schema.catalog.names(kind).remove(0);
        let single = generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &ObjectScript::Catalog(kind, Some(first.clone())),
            IdentifierQuoting::default(),
        )
        .unwrap();
        assert!(
            crate::dbms::sql_server::syntax::check_all(&single).is_empty(),
            "{single}"
        );
        assert!(
            generate(
                &schema,
                crate::system(Dbms::Sqlite),
                &ObjectScript::Catalog(kind, None),
                Default::default()
            )
            .is_err()
        );
        assert!(
            generate(
                &schema,
                crate::system(Dbms::SqlServer),
                &ObjectScript::Catalog(kind, Some("missing.x".into())),
                Default::default()
            )
            .unwrap_err()
            .contains("no longer exists")
        );
        let empty = Schema::from_plan(&crate::import::plan::ImportPlan {
            tables: vec![],
            links: vec![],
        });
        assert!(
            generate(
                &empty,
                crate::system(Dbms::SqlServer),
                &ObjectScript::Catalog(kind, None),
                Default::default()
            )
            .unwrap_err()
            .contains("Refresh")
        );
    }
}

#[test]
fn catalog_scripts_refuse_metadata_they_cannot_reproduce() {
    use super::{
        metadata::*,
        object_script::{ObjectScript, generate},
    };
    let fails = |schema: &Schema, kind: CatalogKind, text: &str| {
        let error = generate(
            schema,
            crate::system(Dbms::SqlServer),
            &ObjectScript::Catalog(kind, None),
            Default::default(),
        )
        .unwrap_err();
        assert!(error.contains(text), "{error}");
    };
    let mut schema = catalog_schema();
    schema.catalog.data_types[0]
        .unsupported
        .push("bound rules or defaults are not supported yet".into());
    fails(&schema, CatalogKind::DataType, "bound rules");
    schema.catalog.table_types[0]
        .unsupported
        .push("sparse column 'x' is not supported yet".into());
    fails(&schema, CatalogKind::TableType, "sparse column");
    schema.catalog.xml_schema_collections[0].content = None;
    fails(&schema, CatalogKind::XmlSchemaCollection, "VIEW DEFINITION");
    schema.catalog.database_triggers[0].sql =
        Some("CREATE TRIGGER Renamed ON DATABASE FOR CREATE_TABLE AS PRINT 1".into());
    fails(&schema, CatalogKind::DatabaseTrigger, "renamed");
    schema.catalog.database_triggers[0].sql = None;
    fails(&schema, CatalogKind::DatabaseTrigger, "encrypted");
    schema.catalog.partition_functions[1].values[0] = Some(PartitionValue {
        base_type: "int".into(),
        value: "1; DROP TABLE x".into(),
    });
    fails(
        &schema,
        CatalogKind::PartitionFunction,
        "unsupported boundary",
    );
    schema.catalog.partition_functions[1].values[0] = Some(PartitionValue {
        base_type: "sql_variant".into(),
        value: "1".into(),
    });
    fails(
        &schema,
        CatalogKind::PartitionFunction,
        "unsupported boundary",
    );
    schema.catalog.partition_schemes[0].filegroups.clear();
    fails(
        &schema,
        CatalogKind::PartitionScheme,
        "invalid imported metadata",
    );
    let mut trigger = catalog_schema();
    trigger.catalog.database_triggers[0].sql =
        Some("CREATE OR ALTER TRIGGER ddlLog ON DATABASE FOR CREATE_TABLE AS PRINT 1".into());
    assert!(
        generate(
            &trigger,
            crate::system(Dbms::SqlServer),
            &ObjectScript::Catalog(CatalogKind::DatabaseTrigger, None),
            Default::default()
        )
        .is_ok()
    );
    trigger.catalog.partition_functions[1].values[0] = Some(PartitionValue {
        base_type: "varbinary".into(),
        value: "0x0A".into(),
    });
    let sql = generate(
        &trigger,
        crate::system(Dbms::SqlServer),
        &ObjectScript::Catalog(CatalogKind::PartitionFunction, Some("pfIds".into())),
        Default::default(),
    )
    .unwrap();
    assert!(sql.contains("FOR VALUES (0x0A, 100);"), "{sql}");
}

#[test]
fn catalog_metadata_round_trips_and_detects_model_edits() {
    let mut schema = Schema::from_plan(&crate::import::plan::ImportPlan {
        tables: vec![],
        links: vec![],
    });
    let old = serde_json::to_value(&schema).unwrap();
    assert!(old.get("catalog").is_none());
    let baseline = schema.definition_key(true);
    assert!(
        serde_json::from_value::<Schema>(old)
            .unwrap()
            .catalog
            .is_empty()
    );
    schema.catalog = catalog_schema().catalog;
    assert_ne!(baseline, schema.definition_key(true));
    schema.remember_database_state();
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert!(schema == restored);
    schema.catalog.partition_schemes[0]
        .filegroups
        .push("FG3".into());
    assert!(schema.edited_since_database(&restored));
}

#[test]
fn catalog_syntax_checks_malformed_statements() {
    for sql in [
        "CREATE TYPE dbo.t;",
        "CREATE TYPE a.b.c FROM int;",
        "CREATE TYPE dbo.t FROM int NOT;",
        "CREATE TYPE dbo.t AS TABLE ();",
        "CREATE TYPE dbo.t AS TABLE (a int,);",
        "CREATE TYPE dbo.t AS TABLE (a int IDENTITY(1));",
        "CREATE TYPE dbo.t AS TABLE (CONSTRAINT c a int);",
        "CREATE TYPE dbo.t AS TABLE (INDEX ix NONCLUSTERED);",
        "CREATE TYPE dbo.t AS TABLE (a int) WITH (MEMORY_OPTIMIZED);",
        "CREATE XML SCHEMA COLLECTION dbo.x;",
        "CREATE XML SCHEMA dbo.x AS N'';",
        "CREATE PARTITION FUNCTION pf(int) AS RANGE FOR VALUES 1;",
        "CREATE PARTITION FUNCTION a.pf(int) AS RANGE LEFT FOR VALUES (1);",
        "CREATE PARTITION FUNCTION pf AS RANGE LEFT FOR VALUES (1);",
        "CREATE PARTITION SCHEME ps AS PARTITION pf TO ();",
        "CREATE PARTITION SCHEME ps AS pf TO ([PRIMARY]);",
    ] {
        assert!(
            !crate::dbms::sql_server::syntax::check_all(sql).is_empty(),
            "{sql}"
        );
    }
    for sql in [
        "create type t from varchar(10)\nSELECT 1;",
        "CREATE TYPE dbo.t AS TABLE (a int NOT NULL PRIMARY KEY);",
        "CREATE TYPE dbo.t AS TABLE (a int, CONSTRAINT pk PRIMARY KEY (a), INDEX ix (a DESC));",
        "CREATE PARTITION FUNCTION pf(datetime2(3)) AS RANGE FOR VALUES ();",
        "CREATE PARTITION SCHEME ps AS PARTITION pf ALL TO ([PRIMARY]);",
    ] {
        assert!(
            crate::dbms::sql_server::syntax::check_all(sql).is_empty(),
            "{sql}"
        );
    }
}

#[test]
fn postgres_generation_quotes_mixed_case_names_and_keeps_native_types() {
    let mut schema = Schema {
        tables: vec![
            table(
                1,
                "category",
                vec![
                    column(11, "category_id", "integer", true, false),
                    column(12, "name", "text", false, false),
                ],
            ),
            table(
                2,
                "Film",
                vec![
                    column(21, "film_id", "integer", true, false),
                    column(22, "category_id", "integer", false, false),
                    column(23, "rating", "public.mpaa_rating", false, true),
                    column(24, "special_features", "text[]", false, true),
                    column(25, "rental_rate", "numeric(4,2)", false, false),
                    column(
                        26,
                        "last_update",
                        "timestamp(6) with time zone",
                        false,
                        false,
                    ),
                    column(27, "Title", "character varying(255)", false, false),
                ],
            ),
        ],
        relationships: vec![link(30, 2, 22, 1, 11)],
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        views: vec![],
        refresh_baseline: None,
        island_names: vec![],
    };
    schema.tables[0].schema_name = Some("public".into());
    schema.tables[1].schema_name = Some("Sales".into());
    for sql in [
        super::generate(&schema, crate::system(Dbms::PostgreSql), Default::default()).unwrap(),
        super::script_tables(&schema, crate::system(Dbms::PostgreSql), Default::default()).unwrap(),
    ] {
        for fragment in [
            "CREATE SCHEMA IF NOT EXISTS \"Sales\";",
            "CREATE TABLE public.category (",
            "CREATE TABLE \"Sales\".\"Film\" (",
            "rating public.mpaa_rating NULL",
            "special_features text[] NULL",
            "rental_rate numeric(4,2) NOT NULL",
            "last_update timestamp(6) with time zone NOT NULL",
            "\"Title\" character varying(255) NOT NULL",
            "PRIMARY KEY (film_id)",
            "ALTER TABLE \"Sales\".\"Film\" ADD FOREIGN KEY (category_id) REFERENCES public.category (category_id);",
        ] {
            assert!(sql.contains(fragment), "{fragment}\n{sql}");
        }
        assert!(!sql.contains("[Sales]") && !sql.contains("[Film]"), "{sql}");
    }
}

#[test]
fn postgres_types_reject_sql_clauses_and_malformed_modifiers() {
    for valid in [
        "integer",
        "character varying(45)",
        "public.mpaa_rating",
        "text[]",
        "int4[][]",
        "timestamp(6) with time zone",
        "numeric(5,2)",
        "\"Odd Type\"",
        "double precision",
    ] {
        assert!(
            crate::dbms::postgres::dialect::validate_type(valid).is_ok(),
            "{valid}"
        );
    }
    for invalid in [
        "",
        "int; drop table film",
        "integer not null",
        "varchar(abc)",
        "text default 'x'",
        "numeric(5,)",
        ".integer",
        "integer.",
        "\"unclosed",
        "(5)",
        "text[x]",
    ] {
        assert!(
            crate::dbms::postgres::dialect::validate_type(invalid).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn registry_requires_exactly_one_system_per_dbms() {
    use er_diagrams::test_support::dbms::{
        Registry, postgres::Postgres, sql_server::SqlServer, sqlite::Sqlite,
    };
    use std::sync::Arc;
    let missing = Registry::new(vec![Arc::new(SqlServer), Arc::new(Sqlite)])
        .err()
        .unwrap();
    assert_eq!(missing, "No database system is registered for PostgreSQL.");
    let duplicate = Registry::new(vec![
        Arc::new(SqlServer),
        Arc::new(Sqlite),
        Arc::new(Postgres),
        Arc::new(Sqlite),
    ])
    .err()
    .unwrap();
    assert_eq!(
        duplicate,
        "More than one database system is registered for SQLite."
    );
    let registry = Registry::builtin();
    for dbms in Dbms::ALL {
        assert_eq!(registry.get(dbms).dbms(), dbms);
    }
    let servers: Vec<_> = registry
        .systems()
        .filter(|system| system.capabilities().server)
        .map(|system| system.label())
        .collect();
    assert_eq!(
        servers,
        [
            "SQL Server",
            "PostgreSQL",
            "MySQL",
            "MariaDB",
            "ClickHouse",
            "Firebird",
            "libSQL (remote)",
            "Turso (remote)",
            "SurrealDB (server)"
        ]
    );
    assert!(
        registry
            .get(Dbms::Sqlite)
            .file_source("x.db".into())
            .is_some()
    );
    assert!(
        registry
            .get(Dbms::SqlServer)
            .file_source("x.db".into())
            .is_none()
    );
}
