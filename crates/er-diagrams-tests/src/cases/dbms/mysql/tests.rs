use er_diagrams::test_support::{
    dbms::{self, Dialect, query::QueryBackend},
    ddl::identifier_quoting::IdentifierQuoting,
    diagram::models::{DatabaseSource, Dbms, PgSslMode},
    vault::Profile,
};

#[test]
fn mysql_family_database_creation_validates_and_separates_objects() {
    use er_diagrams::test_support::diagram::{Diagram, models::Schema};
    let registry = dbms::Registry::builtin();
    let mut diagram = Diagram::new();
    diagram.add_table();
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.tables = diagram.tables;
    for dbms in [Dbms::MySql, Dbms::MariaDb] {
        let system = registry.get(dbms);
        let options = [
            ("character_set".into(), "utf8mb4".into()),
            ("collation".into(), "utf8mb4_bin".into()),
        ].into_iter().collect();
        let sql = system.database_creation_script("name`test", &options, &schema, "CREATE TABLE t (x int);\rSELECT 1;").unwrap().unwrap();
        assert!(sql.contains("CREATE DATABASE `name``test` CHARACTER SET = utf8mb4 COLLATE = utf8mb4_bin;"), "{sql}");
        assert!(sql.contains("-- CREATE TABLE t (x int);\n-- SELECT 1;"), "{sql}");
        assert!(!sql.lines().any(|line| line.starts_with("CREATE TABLE") || line.starts_with("SELECT")));
        let defaults = system.database_creation_script("db", &Default::default(), &schema, "").unwrap().unwrap();
        assert!(defaults.contains("CREATE DATABASE `db`;"), "{defaults}");
        for (key, value) in [("character_set", "utf8; DROP DATABASE x"), ("collation", "utf8mb4_bin--"), ("encoding", "utf8"), ("collation", "")] {
            assert!(system.validate_database_creation_options(&[(key.into(), value.into())].into_iter().collect()).is_err());
        }
        for name in ["", "db ", "db\nx", "db\\x", "db😀"] {
            assert!(system.database_creation_script(name, &options, &schema, "").is_err(), "{name:?}");
        }
        assert!(system.database_creation_script(&"x".repeat(65), &options, &schema, "").is_err());
        let mut qualified = schema.clone();
        qualified.tables[0].schema_name = Some("other".into());
        assert!(system.database_creation_script("db", &options, &qualified, "").unwrap_err().contains("different database"));
        qualified.tables[0].schema_name = Some("db".into());
        assert!(system.database_creation_script("db", &options, &qualified, "").is_ok());
        qualified.tables[0].native = Some(Default::default());
        assert!(system.database_creation_script("db", &options, &qualified, "").unwrap_err().contains("imported tables"));
        let mut with_view = schema.clone();
        with_view.views.push(er_diagrams::test_support::diagram::models::DatabaseView {
            name: "v".into(), schema_name: None, definition: None,
            postgres_materialized: None, sql_server: None, triggers: Vec::new(),
        });
        assert!(system.database_creation_script("db", &options, &with_view, "").unwrap_err().contains("views"));
    }
}

#[test]
fn mysql_family_mariadb_sequences_validate_native_definitions() {
    use er_diagrams::test_support::{
        ddl::object_script::{self, ObjectScript},
        diagram::models::Schema,
    };
    let parse = dbms::mysql::import::sequences::parse;
    let sql = "CREATE SEQUENCE `odd``sequence` start with 10 minvalue -100 maxvalue 100 increment by -2 cache 20 cycle ENGINE=InnoDB";
    let sequence = parse(sql).unwrap();
    assert_eq!(sequence.name, "odd`sequence");
    assert_eq!(sequence.start, "10");
    assert_eq!(sequence.increment, "-2");
    assert_eq!(sequence.minimum, "-100");
    assert_eq!(sequence.maximum, "100");
    assert_eq!(sequence.cache.as_deref(), Some("20"));
    assert!(sequence.cycle);
    let mut schema: Schema = serde_json::from_value(serde_json::json!({"tables":[], "relationships":[]})).unwrap();
    schema.sequences.push(sequence);
    schema.refresh_baseline = Some(schema.definition_key(true));
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert!(schema == restored);
    let registry = dbms::Registry::builtin();
    assert!(registry.get(Dbms::MariaDb).capabilities().sequences);
    assert!(!registry.get(Dbms::MySql).capabilities().sequences);
    for selection in [ObjectScript::Sequence("odd`sequence".into()), ObjectScript::Sequences] {
        let script = object_script::generate(&restored, registry.get(Dbms::MariaDb), &selection, IdentifierQuoting::WhenNeeded).unwrap();
        assert!(script.contains(sql), "{script}");
        assert!(script.contains("not live counters"));
        assert!(object_script::generate(&restored, registry.get(Dbms::MySql), &selection, IdentifierQuoting::Always).is_err());
    }
    let generate = |schema: &Schema| object_script::generate(schema, registry.get(Dbms::MariaDb), &ObjectScript::Sequences, IdentifierQuoting::Always);
    for case in ["name", "increment", "cycle", "sql", "owner", "current", "duplicate"] {
        let mut invalid = restored.clone();
        match case {
            "name" => invalid.sequences[0].name = "other".into(),
            "increment" => invalid.sequences[0].increment = "7".into(),
            "cycle" => invalid.sequences[0].cycle = false,
            "sql" => invalid.sequences[0].mariadb_definition = None,
            "owner" => invalid.sequences[0].owned_by = Some(Default::default()),
            "current" => invalid.sequences[0].current_value = Some("30".into()),
            "duplicate" => invalid.sequences.push(invalid.sequences[0].clone()),
            _ => unreachable!(),
        }
        invalid.refresh_baseline = Some(invalid.definition_key(true));
        assert!(generate(&invalid).is_err(), "{case}");
    }
    let mut stale = restored.clone();
    stale.sequences[0].start = "20".into();
    assert!(generate(&stale).is_err());
    for invalid in [
        "CREATE SEQUENCE s",
        "CREATE OR REPLACE SEQUENCE s start with 1",
        "CREATE SEQUENCE s start with 1; DROP TABLE t",
        "CREATE SEQUENCE s start with 1 minvalue 10 maxvalue 1 increment by 1 nocache nocycle",
        "CREATE SEQUENCE s start with 1 minvalue 1 maxvalue 10 increment by 1 cache -2 nocycle",
        "CREATE SEQUENCE s start with 1 start with 2 minvalue 1 maxvalue 10 increment by 1 nocache nocycle",
    ] {
        assert!(parse(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn mysql_family_defaults_preserve_native_expressions() {
    use dbms::mysql::import::metadata::clauses::stored_defaults;
    let sql = "CREATE TABLE `t` (`a` int DEFAULT -12 COMMENT 'test', \
        `b` varchar(100) DEFAULT 'it''s a,b' COLLATE utf8mb4_bin, \
        `c` timestamp(6) DEFAULT current_timestamp(6) ON UPDATE current_timestamp(6), \
        `d` int DEFAULT (abs(-3) + length('a,b')) NOT NULL, \
        `e` int DEFAULT NULL, `f` bit(2) DEFAULT b'01', \
        `g` int GENERATED ALWAYS AS (`a`+1) STORED, CONSTRAINT `ck` CHECK (`a` > 0))";
    assert_eq!(stored_defaults(sql).unwrap(), vec![
        ("a".into(), "-12".into()), ("b".into(), "'it''s a,b'".into()),
        ("c".into(), "current_timestamp(6)".into()),
        ("d".into(), "(abs(-3) + length('a,b'))".into()),
        ("e".into(), "NULL".into()), ("f".into(), "b'01'".into()),
    ]);
    assert!(stored_defaults("CREATE TABLE t (`a` int DEFAULT)").is_err());
    assert!(stored_defaults("CREATE TABLE t (`a` int DEFAULT 1 DEFAULT 2)").is_err());
    assert!(stored_defaults("CREATE TABLE t (`a` int DEFAULT (1)").is_err());
    assert_eq!(stored_defaults("CREATE TABLE `t` (`a` int DEFAULT 7 /*!80023 INVISIBLE */)").unwrap(),
        vec![("a".into(), "7".into())]);
}

#[test]
fn mysql_family_keys_validate_native_metadata() {
    use er_diagrams::test_support::{
        ddl::{metadata::{IndexDefinition, TableDefinition}, object_script::{self, ObjectScript}},
        diagram::models::Schema,
    };
    let mut schema: Schema = serde_json::from_value(serde_json::json!({
        "tables":[{"id":1,"name":"t","x":0,"y":0,"columns":[]}], "relationships":[]
    })).unwrap();
    schema.tables[0].native = Some(TableDefinition {
        dialect: "mysql".into(),
        definition: Some("CREATE TABLE `t` (`id` int, PRIMARY KEY (`id`), UNIQUE KEY `u` (`id`), KEY `ordinary` (`id`))".into()),
        indexes: [
            ("PRIMARY", "PRIMARY KEY (`id`)", true, true),
            ("u", "UNIQUE KEY `u` (`id`)", false, true),
            ("ordinary", "KEY `ordinary` (`id`)", false, false),
        ].into_iter().map(|(name, sql, primary, unique)| IndexDefinition {
            name: name.into(), definition: Some(sql.into()), primary, unique,
            constraint: unique, ..Default::default()
        }).collect(),
        ..Default::default()
    });
    schema.refresh_baseline = Some(schema.definition_key(true));
    let registry = dbms::Registry::builtin();
    for kind in [Dbms::MySql, Dbms::MariaDb] {
        assert!(registry.get(kind).capabilities().key_constraints);
        let generate = |schema: &Schema, object: ObjectScript| object_script::generate(
            schema, registry.get(kind), &object, IdentifierQuoting::WhenNeeded);
        let script = generate(&schema, ObjectScript::Keys(None)).unwrap();
        assert_eq!(script.matches("ALTER TABLE").count(), 2);
        assert!(!script.contains("ADD KEY `ordinary`"));
        for object in [ObjectScript::Key(1, "ordinary".into()), ObjectScript::Key(1, "missing".into()), ObjectScript::Keys(Some(999))] {
            assert!(generate(&schema, object).is_err());
        }
        for case in ["primary", "unique", "clause", "ordinary", "duplicate"] {
            let mut invalid = schema.clone();
            let indexes = &mut invalid.tables[0].native.as_mut().unwrap().indexes;
            match case {
                "primary" => indexes[0].primary = false,
                "unique" => indexes[1].unique = false,
                "clause" => indexes[1].definition = Some("KEY `u` (`id`)".into()),
                "ordinary" => { indexes[2].constraint = true; indexes[2].unique = true; }
                "duplicate" => indexes.push(indexes[0].clone()),
                _ => unreachable!(),
            }
            invalid.refresh_baseline = Some(invalid.definition_key(true));
            assert!(generate(&invalid, ObjectScript::Keys(None)).is_err(), "{case}");
        }
        let mut stale = schema.clone();
        stale.tables[0].name.push_str("_changed");
        assert!(generate(&stale, ObjectScript::Keys(None)).is_err());
    }
}

#[test]
fn mysql_family_table_scripts_keep_external_dependencies_out() {
    use er_diagrams::test_support::{ddl::metadata::TableDefinition, diagram::models::Schema};
    let mut schema: Schema = serde_json::from_value(serde_json::json!({
        "tables": [
            {"id":1,"name":"parent","x":0,"y":0,"columns":[
                {"id":11,"name":"id","data_type":"INTEGER","length":null,"nullable":false,"primary_key":true}
            ]},
            {"id":2,"name":"cross_database_child","x":0,"y":0,"columns":[
                {"id":22,"name":"parent_id","data_type":"INTEGER","length":null,"nullable":false,"primary_key":false}
            ]},
            {"id":3,"name":"parent","schema_name":"dependency","x":0,"y":0,"columns":[
                {"id":33,"name":"id","data_type":"INTEGER","length":null,"nullable":false,"primary_key":true}
            ]}
        ],
        "relationships": [
            {"id":4,"from_table":2,"from_column":22,"to_table":3,"to_column":33}
        ]
    })).unwrap();
    schema.tables[0].native = Some(TableDefinition {
        dialect: "mysql".into(),
        definition: Some("CREATE TABLE `parent` (`id` int NOT NULL PRIMARY KEY)".into()),
        ..Default::default()
    });
    schema.tables[1].native = Some(TableDefinition {
        dialect: "mysql".into(),
        definition: Some(
            "CREATE TABLE `cross_database_child` (`parent_id` int NOT NULL, \
            CONSTRAINT `cross_database_fk` FOREIGN KEY (`parent_id`) \
            REFERENCES `dependency`.`parent` (`id`))"
                .into(),
        ),
        ..Default::default()
    });
    schema.tables[2].native = Some(TableDefinition {
        dialect: "mysql".into(),
        original_name: "parent".into(),
        original_schema: Some("dependency".into()),
        unsupported: vec!["External dependency; not recreated.".into()],
        ..Default::default()
    });
    schema.refresh_baseline = Some(schema.definition_key(true));
    let script = dbms::mysql::script::table::generate(
        &schema,
        IdentifierQuoting::WhenNeeded,
        &dbms::mysql::MySql,
        None,
    )
    .unwrap();
    assert!(script.contains("CREATE TABLE `parent`"));
    assert!(script.contains("CREATE TABLE `cross_database_child`"));
    assert!(!script.contains("CREATE TABLE `dependency`.`parent`"));
    assert!(
        dbms::mysql::script::table::generate(
            &schema,
            IdentifierQuoting::WhenNeeded,
            &dbms::mysql::MySql,
            Some(3),
        )
        .is_err()
    );
}

#[test]
fn mysql_family_scripts_structured_database_names() {
    use er_diagrams::test_support::diagram::models::Schema;
    let schema: Schema = serde_json::from_value(serde_json::json!({
        "tables": [{
            "id":1,"name":"parent","schema_name":"dependency","x":0,"y":0,
            "columns":[{"id":11,"name":"id","data_type":"INTEGER","length":null,"nullable":false,"primary_key":true}]
        }],
        "relationships": []
    })).unwrap();
    for dialect in [&dbms::mysql::MySql as &dyn Dialect, &dbms::mysql::MariaDb] {
        let script = dbms::mysql::script::table::generate(
            &schema,
            IdentifierQuoting::Always,
            dialect,
            None,
        ).unwrap();
        assert!(script.contains("CREATE TABLE `dependency`.`parent`"), "{script}");
    }
}

#[test]
fn mysql_family_grants_validate_accounts_targets_and_scope() {
    use er_diagrams::test_support::{
        ddl::{metadata::{CatalogKind, RelationGrantDefinition}, object_script::{self, ObjectScript}},
        diagram::models::Schema,
    };
    let mut schema: Schema = serde_json::from_value(serde_json::json!({
        "tables":[{"id":1,"name":"t.name`","x":0,"y":0,
            "columns":[{"id":2,"name":"c`ol","data_type":"INTEGER","length":null,"nullable":true,"primary_key":false}]}],
        "relationships":[],
        "views":[{"name":"view`name","definition":"CREATE VIEW `view``name` AS SELECT 1 AS `c``ol`"}]
    })).unwrap();
    schema.catalog.relation_grants = vec![
        RelationGrantDefinition {
            relation: "t.name`".into(), field: Some("c`ol".into()),
            privilege: "SELECT".into(), grantee: "'reader`name'@'local%host'".into(),
            grantor: String::new(), grant_option: Some(1), grantee_type: None,
        },
        RelationGrantDefinition {
            relation: "view`name".into(), field: None,
            privilege: "SHOW VIEW".into(), grantee: "'reader'@'localhost'".into(),
            grantor: String::new(), grant_option: Some(0), grantee_type: None,
        },
    ];
    schema.refresh_baseline = Some(schema.definition_key(true));
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert!(schema == restored);
    let registry = dbms::Registry::builtin();
    for kind in [Dbms::MySql, Dbms::MariaDb] {
        assert!(registry.get(kind).capabilities().relation_grants);
        let generate = |schema: &Schema, selected| object_script::generate(
            schema, registry.get(kind), &ObjectScript::Catalog(CatalogKind::RelationGrant, selected), IdentifierQuoting::WhenNeeded);
        let script = generate(&restored, None).unwrap();
        assert!(script.contains("GRANT SELECT (`c``ol`) ON `t.name``` TO `reader``name`@`local%host` WITH GRANT OPTION;"), "{script}");
        assert!(script.contains("GRANT SHOW VIEW ON `view``name` TO `reader`@`localhost`;"), "{script}");
        assert!(script.contains("not a complete security backup") && script.contains("additive"));
        let leaf = generate(&restored, Some(restored.catalog.relation_grants[0].display_name())).unwrap();
        assert!(leaf.contains("GRANT SELECT") && !leaf.contains("GRANT SHOW VIEW"));
        assert!(generate(&restored, Some("missing".into())).is_err());
        for case in ["account", "anonymous", "role", "quote", "backslash", "option", "grantor", "type",
            "privilege", "scope", "table", "column", "duplicate", "ambiguous"] {
            let mut invalid = restored.clone();
            let grant = &mut invalid.catalog.relation_grants[0];
            match case {
                "account" => grant.grantee = "reader; DROP TABLE t".into(),
                "anonymous" => grant.grantee = "''@'localhost'".into(),
                "role" => grant.grantee = "'role'@''".into(),
                "quote" => grant.grantee = "'read''er'@'localhost'".into(),
                "backslash" => grant.grantee = "'read\\er'@'localhost'".into(),
                "option" => grant.grant_option = Some(2),
                "grantor" => grant.grantor = "unmodeled".into(),
                "type" => grant.grantee_type = Some(13),
                "privilege" => grant.privilege = "ALL PRIVILEGES".into(),
                "scope" => grant.privilege = "DELETE".into(),
                "table" => grant.relation = "missing".into(),
                "column" => grant.field = Some("missing".into()),
                "duplicate" => invalid.catalog.relation_grants.push(invalid.catalog.relation_grants[0].clone()),
                "ambiguous" => invalid.tables.push(invalid.tables[0].clone()),
                _ => unreachable!(),
            }
            invalid.refresh_baseline = Some(invalid.definition_key(true));
            assert!(generate(&invalid, None).is_err(), "{case}");
        }
        let mut stale = restored.clone();
        stale.catalog.relation_grants[0].grant_option = Some(0);
        assert!(generate(&stale, None).is_err());
        let mut empty = restored.clone();
        empty.catalog.relation_grants.clear();
        empty.refresh_baseline = Some(empty.definition_key(true));
        assert!(generate(&empty, None).is_err());
    }
}

#[test]
fn mysql_family_database_grants_validate_scope_and_metadata() {
    use er_diagrams::test_support::{
        ddl::{metadata::{CatalogKind, DatabaseGrantDefinition}, object_script::{self, ObjectScript}},
        diagram::models::Schema,
    };
    let mut schema: Schema = serde_json::from_value(serde_json::json!({
        "tables": [], "relationships": []
    })).unwrap();
    schema.catalog.database_grants = vec![DatabaseGrantDefinition {
        database: "db.name`".into(),
        grantee: "'reader`name'@'localhost'".into(),
        privilege: "CREATE ROUTINE".into(),
        grant_option: Some(1),
    }];
    schema.refresh_baseline = Some(schema.definition_key(true));
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    let registry = dbms::Registry::builtin();
    for kind in [Dbms::MySql, Dbms::MariaDb] {
        assert!(registry.get(kind).capabilities().database_grants);
        let generate = |schema: &Schema, selected| object_script::generate(
            schema, registry.get(kind), &ObjectScript::Catalog(CatalogKind::DatabaseGrant, selected),
            IdentifierQuoting::WhenNeeded);
        let script = generate(&restored, None).unwrap();
        assert!(script.contains("GRANT CREATE ROUTINE ON `db.name```.* TO `reader``name`@`localhost` WITH GRANT OPTION;"), "{script}");
        let leaf = generate(&restored, Some(restored.catalog.database_grants[0].display_name())).unwrap();
        assert_eq!(script, leaf);
        assert!(generate(&restored, Some("missing".into())).is_err());
        let mut wildcard_database = restored.clone();
        wildcard_database.catalog.database_grants[0].database = "db_%_name".into();
        wildcard_database.refresh_baseline = Some(wildcard_database.definition_key(true));
        let wildcard_script = generate(&wildcard_database, None).unwrap();
        assert!(wildcard_script.contains("ON `db\\_\\%\\_name`.*"), "{wildcard_script}");
        for case in ["account", "database", "wildcard-backslash", "privilege", "option", "duplicate", "empty"] {
            let mut invalid = restored.clone();
            match case {
                "account" => invalid.catalog.database_grants[0].grantee = "'role'@''".into(),
                "database" => invalid.catalog.database_grants[0].database.clear(),
                "wildcard-backslash" => invalid.catalog.database_grants[0].database = "db\\_".into(),
                "privilege" => invalid.catalog.database_grants[0].privilege = "ALL PRIVILEGES".into(),
                "option" => invalid.catalog.database_grants[0].grant_option = Some(2),
                "duplicate" => invalid.catalog.database_grants.push(invalid.catalog.database_grants[0].clone()),
                "empty" => invalid.catalog.database_grants.clear(),
                _ => unreachable!(),
            }
            invalid.refresh_baseline = Some(invalid.definition_key(true));
            assert!(generate(&invalid, None).is_err(), "{case}");
        }
        let mut stale = restored.clone();
        stale.catalog.database_grants[0].grant_option = Some(0);
        assert!(generate(&stale, None).is_err());
        if kind == Dbms::MySql {
            let mut mariadb_privilege = restored.clone();
            mariadb_privilege.catalog.database_grants[0].privilege = "DELETE HISTORY".into();
            mariadb_privilege.refresh_baseline = Some(mariadb_privilege.definition_key(true));
            assert!(generate(&mariadb_privilege, None).is_err());
        }
    }
}

#[test]
fn mysql_family_routine_grants_validate_kind_scope_and_identity() {
    use er_diagrams::test_support::{
        ddl::{metadata::{CatalogKind, ObjectGrantDefinition}, object_script::{self, ObjectScript}},
        diagram::models::Schema,
    };
    let mut schema: Schema = serde_json::from_value(serde_json::json!({
        "tables": [], "relationships": [],
        "procedures": [{"schema":"","name":"r.name`","sql":null,"ansi":false,"quoted":false,"startup":false,"unsupported":[]}],
        "functions": [{"schema":"","name":"r.name`","kind":"MYSQL_FUNCTION","sql":null,"ansi":false,"quoted":false,"unsupported":[]}]
    })).unwrap();
    schema.catalog.object_grants = vec![
        ObjectGrantDefinition {
            object: "r.name`".into(), object_type: 5, privilege: "EXECUTE".into(),
            grantee: "'reader`name'@'localhost'".into(), grantor: String::new(),
            grant_option: Some(0), field: None, grantee_type: None,
        },
        ObjectGrantDefinition {
            object: "r.name`".into(), object_type: 15, privilege: "ALTER ROUTINE".into(),
            grantee: "'reader`name'@'localhost'".into(), grantor: String::new(),
            grant_option: Some(1), field: None, grantee_type: None,
        },
    ];
    schema.refresh_baseline = Some(schema.definition_key(true));
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    let registry = dbms::Registry::builtin();
    for kind in [Dbms::MySql, Dbms::MariaDb] {
        assert!(registry.get(kind).capabilities().routine_grants);
        let generate = |schema: &Schema, selected| object_script::generate(
            schema, registry.get(kind), &ObjectScript::Catalog(CatalogKind::ObjectGrant, selected),
            IdentifierQuoting::WhenNeeded);
        let script = generate(&restored, None).unwrap();
        assert!(script.contains("GRANT EXECUTE ON PROCEDURE `r.name``` TO `reader``name`@`localhost`;"), "{script}");
        assert!(script.contains("GRANT ALTER ROUTINE ON FUNCTION `r.name``` TO `reader``name`@`localhost` WITH GRANT OPTION;"), "{script}");
        let script = generate(&restored, Some(restored.catalog.object_grants[0].display_name())).unwrap();
        assert!(script.contains("ON PROCEDURE") && !script.contains("ON FUNCTION"));
        assert!(generate(&restored, Some("missing".into())).is_err());
        for object_type in [5, 15] {
            let mut grant_only = restored.clone();
            grant_only.catalog.object_grants.truncate(1);
            grant_only.catalog.object_grants[0].object_type = object_type;
            grant_only.catalog.object_grants[0].privilege = "GRANT OPTION".into();
            grant_only.catalog.object_grants[0].grant_option = Some(1);
            grant_only.refresh_baseline = Some(grant_only.definition_key(true));
            let script = generate(&grant_only, None).unwrap();
            let routine_kind = if object_type == 5 { "PROCEDURE" } else { "FUNCTION" };
            assert!(script.contains(&format!("GRANT USAGE ON {routine_kind} `r.name``` TO `reader``name`@`localhost` WITH GRANT OPTION;")), "{script}");
            assert!(!script.contains("GRANT EXECUTE") && !script.contains("GRANT ALTER ROUTINE"));
            let leaf = generate(&grant_only, Some(grant_only.catalog.object_grants[0].display_name())).unwrap();
            assert_eq!(script, leaf);
            for option in [None, Some(0), Some(2)] {
                let mut invalid = grant_only.clone();
                invalid.catalog.object_grants[0].grant_option = option;
                invalid.refresh_baseline = Some(invalid.definition_key(true));
                assert!(generate(&invalid, None).is_err());
            }
        }
        for case in ["account", "kind", "privilege", "grant-only", "field", "grantee-type",
            "grantor", "option", "missing", "qualified", "duplicate", "ambiguous", "empty"] {
            let mut invalid = restored.clone();
            let grant = &mut invalid.catalog.object_grants[0];
            match case {
                "account" => grant.grantee = "'role'@''".into(),
                "kind" => grant.object_type = 0,
                "privilege" => grant.privilege = "SELECT".into(),
                "grant-only" => grant.privilege = "GRANT OPTION".into(),
                "field" => grant.field = Some("column".into()),
                "grantee-type" => grant.grantee_type = Some(13),
                "grantor" => grant.grantor = "unmodeled".into(),
                "option" => grant.grant_option = None,
                "missing" => invalid.procedures.clear(),
                "qualified" => invalid.procedures[0].schema = "other".into(),
                "duplicate" => invalid.catalog.object_grants.push(invalid.catalog.object_grants[0].clone()),
                "ambiguous" => invalid.procedures.push(invalid.procedures[0].clone()),
                "empty" => invalid.catalog.object_grants.clear(),
                _ => unreachable!(),
            }
            invalid.refresh_baseline = Some(invalid.definition_key(true));
            assert!(generate(&invalid, None).is_err(), "{case}");
        }
        let mut stale = restored.clone();
        stale.catalog.object_grants[0].grant_option = Some(1);
        assert!(generate(&stale, None).is_err());
    }
}

#[test]
fn mysql_family_sequence_grants_validate_engine_scope_and_identity() {
    use er_diagrams::test_support::{
        ddl::{metadata::{CatalogKind, RelationGrantDefinition, SequenceDefinition}, object_script::{self, ObjectScript}},
        diagram::models::Schema,
    };
    let mut schema: Schema = serde_json::from_value(serde_json::json!({
        "tables": [], "relationships": []
    })).unwrap();
    schema.sequences.push(SequenceDefinition {
        name: "seq.name`".into(),
        ..Default::default()
    });
    schema.catalog.relation_grants.push(RelationGrantDefinition {
        relation: "seq.name`".into(), field: None,
        privilege: "INSERT".into(), grantee: "'reader'@'localhost'".into(),
        grantor: String::new(), grant_option: Some(1), grantee_type: None,
    });
    schema.refresh_baseline = Some(schema.definition_key(true));
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    let registry = dbms::Registry::builtin();
    let generate = |schema: &Schema, kind, selected| object_script::generate(
        schema, registry.get(kind), &ObjectScript::Catalog(CatalogKind::RelationGrant, selected),
        IdentifierQuoting::WhenNeeded);
    for selected in [None, Some(restored.catalog.relation_grants[0].display_name())] {
        let script = generate(&restored, Dbms::MariaDb, selected.clone()).unwrap();
        assert!(script.contains("GRANT INSERT ON `seq.name``` TO `reader`@`localhost` WITH GRANT OPTION;"), "{script}");
        assert!(generate(&restored, Dbms::MySql, selected).is_err());
    }
    for case in ["column", "qualified", "duplicate", "missing", "collision"] {
        let mut invalid = restored.clone();
        match case {
            "column" => invalid.catalog.relation_grants[0].field = Some("next_not_cached_value".into()),
            "qualified" => invalid.sequences[0].schema = "other".into(),
            "duplicate" => invalid.sequences.push(invalid.sequences[0].clone()),
            "missing" => invalid.sequences.clear(),
            "collision" => invalid.views.push(serde_json::from_value(serde_json::json!({
                "name":"seq.name`", "definition":"SELECT 1"
            })).unwrap()),
            _ => unreachable!(),
        }
        invalid.refresh_baseline = Some(invalid.definition_key(true));
        assert!(generate(&invalid, Dbms::MariaDb, None).is_err(), "{case}");
    }
    schema.sequences[0].name.push_str("_changed");
    assert!(generate(&schema, Dbms::MariaDb, None).is_err());
}

#[test]
fn mysql_family_index_clauses_preserve_native_options() {
    use dbms::mysql::import::metadata::indexes::stored_index_clause;
    let sql = "CREATE TABLE `t` (`id` int, `text` varchar(80), \
        PRIMARY KEY (`id`), UNIQUE KEY `odd``name` (`text`(12)) COMMENT 'a,b', \
        KEY `expression` ((lower(`text`))), FULLTEXT KEY `search` (`text`)) ENGINE=InnoDB";
    for (name, expected) in [
        ("PRIMARY", "PRIMARY KEY (`id`)"),
        ("odd`name", "UNIQUE KEY `odd``name` (`text`(12)) COMMENT 'a,b'"),
        ("expression", "KEY `expression` ((lower(`text`)))"),
        ("search", "FULLTEXT KEY `search` (`text`)"),
    ] {
        assert_eq!(stored_index_clause(sql, name).unwrap(), expected);
    }
    assert!(stored_index_clause(sql, "missing").is_err());
    assert!(stored_index_clause("CREATE TABLE t (id int, KEY k(id), KEY k(id))", "k").is_err());
}

#[test]
fn mysql_family_constraint_clauses_preserve_checks_actions_and_enforcement() {
    use dbms::mysql::import::metadata::clauses::{check_expression, stored_constraint_clause};
    let sql = "CREATE TABLE `t` (`id` int, `parent` int, \
        CONSTRAINT `positive``id` CHECK ((`id` > 0) AND length('a,b') > 0) /*!80016 NOT ENFORCED */, \
        CONSTRAINT `parent_fk` FOREIGN KEY (`parent`) REFERENCES `parent_table` (`id`) ON DELETE CASCADE ON UPDATE RESTRICT)";
    let check = stored_constraint_clause(sql, "positive`id", false).unwrap();
    assert!(check.ends_with("/*!80016 NOT ENFORCED */"), "{check}");
    let (expression, disabled) = check_expression(&check).unwrap();
    assert_eq!(expression, "(`id` > 0) AND length('a,b') > 0");
    assert!(disabled);
    let foreign = stored_constraint_clause(sql, "parent_fk", true).unwrap();
    assert!(foreign.ends_with("ON DELETE CASCADE ON UPDATE RESTRICT"), "{foreign}");
    assert!(stored_constraint_clause(sql, "positive`id", true).is_err());
    assert!(stored_constraint_clause(sql, "missing", false).is_err());
    assert!(stored_constraint_clause("CREATE TABLE t (id int, CONSTRAINT c CHECK(id>0), CONSTRAINT c CHECK(id>1))", "c", false).is_err());
    assert!(stored_constraint_clause("CREATE TABLE t (id int, CONSTRAINT c CHECK(id>0)", "c", false).is_err());
}

#[test]
fn mysql_family_views_order_dependencies_and_validate_definitions() {
    use er_diagrams::test_support::{
        ddl::object_script::{self, ObjectScript},
        diagram::models::Schema,
    };
    let mut schema: Schema = serde_json::from_value(serde_json::json!({
        "tables": [], "relationships": [], "views": [
            {"name": "a_dependent", "definition": "CREATE ALGORITHM=UNDEFINED DEFINER=`user`@`host` SQL SECURITY DEFINER VIEW `a_dependent` AS SELECT id FROM `sample`.`z_base` WITH CASCADED CHECK OPTION"},
            {"name": "z_base", "definition": "CREATE VIEW `z_base` AS SELECT 1 AS id"},
            {"name": "quote`view", "definition": "CREATE VIEW `quote``view` AS SELECT 'it''s working' AS id"}
        ]
    })).unwrap();
    let registry = dbms::Registry::builtin();
    for kind in [Dbms::MySql, Dbms::MariaDb] {
        let generate = |schema: &Schema| object_script::generate(schema, registry.get(kind), &ObjectScript::Views, IdentifierQuoting::WhenNeeded);
        let sql = generate(&schema).unwrap();
        assert!(sql.find("CREATE VIEW `z_base`").unwrap() < sql.find("VIEW `a_dependent`").unwrap(), "{sql}");
        assert!(sql.contains("WITH CASCADED CHECK OPTION") && sql.contains("DEFINER=`user`@`host`")
            && sql.contains("CREATE VIEW `quote``view`") && sql.contains("'it''s working'"), "{sql}");
        for (definition, message) in [
            ("CREATE VIEW other AS SELECT 1", "different view"),
            ("CREATE VIEW a_dependent AS SELECT * FROM a_dependent", "circular"),
            ("CREATE VIEW a_dependent AS SELECT 1; DROP TABLE parent", "one SELECT"),
            ("CREATE VIEW a_dependent AS WITH z_base AS (SELECT * FROM z_base) SELECT * FROM z_base", "shadows"),
        ] {
            let mut invalid = schema.clone();
            invalid.views[0].definition = Some(definition.into());
            let error = generate(&invalid).unwrap_err();
            assert!(error.contains(message), "{error}");
        }
        let mut missing = schema.clone();
        missing.views[0].definition = None;
        assert!(generate(&missing).unwrap_err().contains("inaccessible"));
        let mut duplicate = schema.clone();
        duplicate.views.push(duplicate.views[1].clone());
        assert!(generate(&duplicate).unwrap_err().contains("Ambiguous"));
    }
    schema.views[0].definition = Some("CREATE VIEW `a_dependent` AS SELECT id FROM `z_base` WITH LOCAL CHECK OPTION".into());
    assert!(object_script::generate(&schema, registry.get(Dbms::MySql), &ObjectScript::Views, IdentifierQuoting::WhenNeeded).is_ok());
}

#[test]
fn mysql_family_triggers_preserve_context_order_and_reject_inconsistent_metadata() {
    use er_diagrams::test_support::{
        ddl::{metadata::{MySqlTrigger, TableDefinition, TriggerDefinition}, object_script::{self, ObjectScript}},
        diagram::models::Schema,
    };
    let mut schema: Schema = serde_json::from_value(serde_json::json!({
        "tables": [{"id":1, "name":"source", "x":0, "y":0, "columns":[]}], "relationships":[]
    })).unwrap();
    schema.tables[0].native = Some(TableDefinition {
        dialect: "mysql".into(),
        triggers: [("a_second", 2), ("z_first", 1)].into_iter().map(|(name, action_order)| {
            TriggerDefinition {
                name: name.into(),
                sql: Some(format!("CREATE DEFINER=`user`@`host` TRIGGER {name} BEFORE INSERT ON source FOR EACH ROW SET NEW.id=NEW.id+1")),
                mysql: Some(MySqlTrigger {
                    timing: "BEFORE".into(), event: "INSERT".into(), action_order,
                    statement: "SET NEW.id=NEW.id+1".into(), sql_mode: "ANSI_QUOTES,NO_BACKSLASH_ESCAPES".into(),
                    character_set_client: "utf8mb4".into(), collation_connection: "utf8mb4_general_ci".into(),
                    database_collation: "utf8mb4_unicode_ci".into(),
                }),
                ..Default::default()
            }
        }).collect(),
        ..Default::default()
    });
    schema.refresh_baseline = Some(schema.definition_key(true));
    let registry = dbms::Registry::builtin();
    for kind in [Dbms::MySql, Dbms::MariaDb] {
        assert!(registry.get(kind).capabilities().table_triggers);
        let generate = |schema: &Schema, selection: ObjectScript| object_script::generate(
            schema, registry.get(kind), &selection, IdentifierQuoting::WhenNeeded);
        let sql = generate(&schema, ObjectScript::Triggers(None)).unwrap();
        assert!(sql.find("TRIGGER z_first").unwrap() < sql.find("TRIGGER a_second").unwrap(), "{sql}");
        assert!(!sql.contains(" FOLLOWS ") && !sql.contains(" PRECEDES "));
        assert!(sql.contains("@@SESSION.sql_mode") && sql.contains("character_set_client = @er_diagrams_module_charset"));
        assert!(generate(&schema, ObjectScript::Trigger(1, "z_first".into())).unwrap().contains(" PRECEDES `a_second`"));
        assert!(generate(&schema, ObjectScript::Trigger(1, "a_second".into())).unwrap().contains(" FOLLOWS `z_first`"));
        for case in ["body", "identity", "charset", "order", "context", "unsupported", "missing-sql", "duplicate", "replace"] {
            let mut invalid = schema.clone();
            let native = invalid.tables[0].native.as_mut().unwrap();
            let trigger = &mut native.triggers[0];
            match case {
                "body" => trigger.mysql.as_mut().unwrap().statement = "SET NEW.id=0".into(),
                "identity" => trigger.sql = Some(trigger.sql.as_ref().unwrap().replace("a_second", "other")),
                "charset" => trigger.mysql.as_mut().unwrap().character_set_client = "latin1".into(),
                "order" => trigger.mysql.as_mut().unwrap().action_order = 1,
                "context" => trigger.mysql = None,
                "unsupported" => trigger.unsupported.push("unknown option".into()),
                "missing-sql" => trigger.sql = None,
                "duplicate" => native.triggers.push(native.triggers[0].clone()),
                "replace" => trigger.sql = Some(trigger.sql.as_ref().unwrap().replacen("CREATE", "CREATE OR REPLACE", 1)),
                _ => unreachable!(),
            }
            invalid.refresh_baseline = Some(invalid.definition_key(true));
            assert!(generate(&invalid, ObjectScript::Triggers(None)).is_err(), "{case}");
        }
        let mut stale = schema.clone();
        stale.tables[0].name.push_str("_changed");
        assert!(generate(&stale, ObjectScript::Triggers(None)).is_err());
        assert!(generate(&schema, ObjectScript::Trigger(1, "missing".into())).is_err());
        assert!(generate(&schema, ObjectScript::Triggers(Some(u64::MAX))).is_err());
    }
}

#[test]
fn mysql_family_routines_preserve_native_sql_and_validate_metadata() {
    use er_diagrams::test_support::{
        ddl::{metadata::{MySqlRoutine, ProcedureDefinition, UserFunction}, object_script::{self, ObjectScript}},
        diagram::models::Schema,
    };
    let mut schema: Schema = serde_json::from_value(serde_json::json!({"tables":[], "relationships":[]})).unwrap();
    let context = MySqlRoutine {
        sql_mode: "ANSI_QUOTES,NO_BACKSLASH_ESCAPES,PIPES_AS_CONCAT".into(),
        character_set_client: "utf8mb4".into(), collation_connection: "utf8mb4_general_ci".into(),
        database_collation: "utf8mb4_unicode_ci".into(),
    };
    schema.procedures.push(ProcedureDefinition {
        schema: String::new(), name: "p(`name".into(),
        sql: Some("CREATE DEFINER=`u(ser`@`host` PROCEDURE `p(``name` (OUT `value` int) SQL SECURITY INVOKER COMMENT 'a,b' BEGIN SET `value`=1; SELECT 'it''s working'; END".into()),
        ansi: false, quoted: false, startup: false, unsupported: Vec::new(), mysql: Some(context.clone()),
    });
    schema.functions.push(UserFunction {
        schema: String::new(), name: "f.name".into(), kind: "MYSQL_FUNCTION".into(),
        sql: Some("CREATE DEFINER=`user`@`host` FUNCTION `f.name`() RETURNS varchar(100) DETERMINISTIC NO SQL RETURN 'path\\value' || ', done'".into()),
        ansi: false, quoted: false, unsupported: Vec::new(), mysql: Some(context),
    });
    schema.refresh_baseline = Some(schema.definition_key(true));
    let legacy: ProcedureDefinition = serde_json::from_value(serde_json::json!({
        "schema":"", "name":"legacy", "sql":null, "ansi":false, "quoted":false, "startup":false, "unsupported":[]
    })).unwrap();
    assert!(legacy.mysql.is_none());
    assert!(serde_json::to_value(&legacy).unwrap().get("mysql").is_none());
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert!(schema == restored);
    let registry = dbms::Registry::builtin();
    for kind in [Dbms::MySql, Dbms::MariaDb] {
        assert!(registry.get(kind).capabilities().routines);
        let generate = |schema: &Schema, selection: ObjectScript| object_script::generate(
            schema, registry.get(kind), &selection, IdentifierQuoting::WhenNeeded);
        for selection in [ObjectScript::Procedure("p(`name".into()), ObjectScript::Procedures] {
            let sql = generate(&restored, selection).unwrap();
            assert!(sql.contains(schema.procedures[0].sql.as_deref().unwrap()), "{sql}");
            assert!(sql.contains("character_set_client = @er_diagrams_module_charset"), "{sql}");
        }
        for selection in [ObjectScript::Function("f.name".into()), ObjectScript::Functions] {
            let sql = generate(&restored, selection).unwrap();
            assert!(sql.contains(schema.functions[0].sql.as_deref().unwrap()), "{sql}");
        }
        for case in ["name", "kind", "missing-sql", "missing-context", "charset", "collation", "unsupported", "duplicate", "replace", "startup", "schema"] {
            let mut invalid = restored.clone();
            let procedure = &mut invalid.procedures[0];
            match case {
                "name" => procedure.name = "different".into(),
                "kind" => procedure.sql = Some(procedure.sql.as_ref().unwrap().replace("PROCEDURE", "FUNCTION")),
                "missing-sql" => procedure.sql = None,
                "missing-context" => procedure.mysql = None,
                "charset" => procedure.mysql.as_mut().unwrap().character_set_client = "latin1".into(),
                "collation" => procedure.mysql.as_mut().unwrap().database_collation.clear(),
                "unsupported" => procedure.unsupported.push("unavailable".into()),
                "duplicate" => invalid.procedures.push(invalid.procedures[0].clone()),
                "replace" => procedure.sql = Some(procedure.sql.as_ref().unwrap().replacen("CREATE", "CREATE OR REPLACE", 1)),
                "startup" => procedure.startup = true,
                "schema" => procedure.schema = "other".into(),
                _ => unreachable!(),
            }
            invalid.refresh_baseline = Some(invalid.definition_key(true));
            assert!(generate(&invalid, ObjectScript::Procedures).is_err(), "{case}");
        }
        for case in ["kind", "missing-context", "name", "duplicate"] {
            let mut invalid = restored.clone();
            match case {
                "kind" => invalid.functions[0].kind = "PG_FUNCTION".into(),
                "missing-context" => invalid.functions[0].mysql = None,
                "name" => invalid.functions[0].name = "different".into(),
                "duplicate" => invalid.functions.push(invalid.functions[0].clone()),
                _ => unreachable!(),
            }
            invalid.refresh_baseline = Some(invalid.definition_key(true));
            assert!(generate(&invalid, ObjectScript::Functions).is_err(), "{case}");
        }
        assert!(generate(&restored, ObjectScript::Function("missing".into())).is_err());
        assert!(generate(&restored, ObjectScript::Procedure("missing".into())).is_err());
        let mut stale = restored.clone();
        stale.functions[0].name.push_str("_changed");
        assert!(generate(&stale, ObjectScript::Functions).is_err());
        assert!(generate(&stale, ObjectScript::Procedures).is_err());
    }
}

#[test]
#[ignore = "creates and drops isolated databases using saved MySQL and MariaDB connections"]
fn mysql_family_saved_server_round_trip() {
    use er_diagrams::test_support::{
        ddl::object_script::{self, ObjectScript},
        editor::explorer::physical_schema,
        vault::Vault,
    };
    let path = std::env::var_os("ER_DIAGRAMS_TEST_VAULT")
        .expect("set ER_DIAGRAMS_TEST_VAULT to the auto-unlock-enabled vault path");
    let vault = Vault::unlock(std::path::Path::new(&path), None).expect("unlock saved connections");
    for (kind, selector) in [
        (Dbms::MySql, "ER_DIAGRAMS_TEST_MYSQL_PROFILE"),
        (Dbms::MariaDb, "ER_DIAGRAMS_TEST_MARIADB_PROFILE"),
    ] {
        let name = std::env::var(selector).ok();
        let profiles: Vec<_> = vault.profiles.iter()
            .filter(|profile| profile.dbms == kind)
            .filter(|profile| name.as_ref().is_none_or(|name| profile.name == *name))
            .collect();
        assert_eq!(profiles.len(), 1, "select exactly one saved {} connection using {selector}; saved names: {:?}",
            kind.label(), profiles.iter().map(|profile| &profile.name).collect::<Vec<_>>());
        let mut profile = profiles[0].clone();
        profile.database = "information_schema".into();
        let mut admin = dbms::mysql::query::MySqlBackend::new(profile.clone(), kind);
        admin.connect().expect("connect to saved MySQL-family server");
        let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
        let database = format!("er_mysql_test_{}_{unique}", std::process::id());
        let dependency_database = format!("{database}_dep");
        let execute = |backend: &mut dbms::mysql::query::MySqlBackend, sql: &str| {
            let result = backend.execute(sql);
            if result.failed { Err(result.message) } else { Ok(result) }
        };
        execute(&mut admin, &format!("CREATE DATABASE `{database}` CHARACTER SET utf8mb4 COLLATE utf8mb4_bin")).expect("create isolated test database");
        execute(&mut admin, &format!("CREATE DATABASE `{dependency_database}`"))
            .expect("create isolated dependency database");
        println!("Created temporary {} database {database}.", kind.label());
        profile.database = database.clone();
        let grant_account = format!("er_g_{}_{unique}", std::process::id());
        let limited_account = format!("er_l_{}_{unique}", std::process::id());
        let escaped_database = database.replace('_', "\\_");
        let mut grant_account_created = false;
        let mut limited_account_created = false;
        let result: Result<(), String> = (|| {
            let mut client = dbms::mysql::query::MySqlBackend::new(profile.clone(), kind);
            client.connect()?;
            execute(&mut client,
                "CREATE TABLE `parent` (`id` int NOT NULL PRIMARY KEY, `text``value` varchar(50) NOT NULL DEFAULT 'it''s working', \
                 `doubled` int GENERATED ALWAYS AS (`id` * 2) STORED, \
                 KEY `prefix``index` (`text``value`(12)) COMMENT 'prefix, test', \
                 CONSTRAINT `positive``id` CHECK (`id` > 0)) ENGINE=InnoDB; \
                 CREATE TABLE `child` (`id` int NOT NULL AUTO_INCREMENT PRIMARY KEY, `parent_id` int NOT NULL, \
                 `status` int NOT NULL DEFAULT 3, KEY `parent_index` (`parent_id`, `status`), \
                 CONSTRAINT `parent_fk` FOREIGN KEY (`parent_id`) REFERENCES `parent` (`id`) ON DELETE CASCADE ON UPDATE CASCADE) ENGINE=InnoDB; \
                 INSERT INTO `parent` (`id`) VALUES (7); INSERT INTO `child` (`id`, `parent_id`) VALUES (1, 7); \
                 CREATE VIEW `z_base` AS SELECT `id`, `text``value`, `doubled` FROM `parent`; \
                 CREATE ALGORITHM=MERGE SQL SECURITY INVOKER VIEW `a_dependent` AS SELECT `id`, `text``value`, `doubled` FROM `z_base` WITH CASCADED CHECK OPTION; \
                 CREATE VIEW `quote``view` AS SELECT 'it''s quoted' AS `text``value`;"
            )?;
            let preview = dbms::mysql::import::import(&profile, kind)?;
            let properties = preview.database_properties.as_ref().ok_or("missing database collation")?;
            if properties.get("character_set").map(String::as_str) != Some("utf8mb4")
                || properties.get("collation").map(String::as_str) != Some("utf8mb4_bin") {
                return Err("database character set or collation did not match the live fixture".into());
            }
            if preview.tables.len() != 2 || preview.views.len() != 3 || preview.links.len() != 1 {
                return Err("fixture import returned incorrect object counts".into());
            }
            let schema = physical_schema(&preview)?;
            let saved = serde_json::to_string(&schema).map_err(|error| error.to_string())?;
            let restored = serde_json::from_str(&saved).map_err(|error| error.to_string())?;
            let registry = dbms::Registry::builtin();
            let system = registry.get(kind);
            let parent = schema.tables.iter().find(|table| table.name == "parent").ok_or("missing parent table")?;
            let child = schema.tables.iter().find(|table| table.name == "child").ok_or("missing child table")?;
            let check_script = object_script::generate(&restored, system,
                &ObjectScript::Check(parent.id, "positive`id".into()), IdentifierQuoting::WhenNeeded)?;
            let foreign_script = object_script::generate(&restored, system,
                &ObjectScript::ForeignKey(child.id, "parent_fk".into()), IdentifierQuoting::WhenNeeded)?;
            let checks = object_script::generate(&restored, system, &ObjectScript::Checks(None), IdentifierQuoting::Always)?;
            let foreign_keys = object_script::generate(&restored, system, &ObjectScript::ForeignKeys(None), IdentifierQuoting::Always)?;
            if !checks.contains("positive``id") || !foreign_keys.contains("ON DELETE CASCADE ON UPDATE CASCADE") {
                return Err("constraint-folder scripts omitted native definitions or actions".into());
            }
            execute(&mut client, if kind == Dbms::MariaDb {
                "ALTER TABLE `parent` DROP CONSTRAINT `positive``id`; ALTER TABLE `child` DROP FOREIGN KEY `parent_fk`;"
            } else {
                "ALTER TABLE `parent` DROP CHECK `positive``id`; ALTER TABLE `child` DROP FOREIGN KEY `parent_fk`;"
            })?;
            execute(&mut client, &check_script)?;
            execute(&mut client, &foreign_script)?;
            let constraint_reimport = dbms::mysql::import::import(&profile, kind)?;
            if constraint_reimport.table_definitions != preview.table_definitions {
                return Err("individual check/foreign-key replay changed native table metadata".into());
            }
            for selection in [ObjectScript::Check(parent.id, "missing".into()), ObjectScript::ForeignKey(child.id, "missing".into())] {
                if object_script::generate(&restored, system, &selection, IdentifierQuoting::WhenNeeded).is_ok() {
                    return Err("constraint scripting accepted a missing selection".into());
                }
            }
            let index_script = object_script::generate(&restored, system,
                &ObjectScript::Index(parent.id, Some("prefix`index".into())), IdentifierQuoting::WhenNeeded)?;
            let all_indexes = object_script::generate(&restored, system, &ObjectScript::Indexes(None), IdentifierQuoting::WhenNeeded)?;
            if !all_indexes.contains("PRIMARY KEY") || !all_indexes.contains("parent_index") {
                return Err("index-folder script omitted imported indexes".into());
            }
            execute(&mut client, "ALTER TABLE `parent` DROP INDEX `prefix``index`")?;
            execute(&mut client, &index_script)?;
            let index_reimport = dbms::mysql::import::import(&profile, kind)?;
            if index_reimport.table_definitions != preview.table_definitions {
                return Err("individual prefix-index replay changed native table metadata".into());
            }
            let mut edited = schema.clone();
            edited.tables[0].columns[0].name.push_str("_changed");
            if object_script::generate(&edited, system, &ObjectScript::Indexes(None), IdentifierQuoting::WhenNeeded).is_ok() {
                return Err("index scripting accepted stale imported metadata".into());
            }
            for selection in [ObjectScript::Checks(None), ObjectScript::ForeignKeys(None)] {
                if object_script::generate(&edited, system, &selection, IdentifierQuoting::WhenNeeded).is_ok() {
                    return Err("constraint scripting accepted stale imported metadata".into());
                }
            }
            if object_script::generate(&restored, system, &ObjectScript::Index(parent.id, Some("missing".into())), IdentifierQuoting::WhenNeeded).is_ok()
                || object_script::generate(&restored, system, &ObjectScript::Index(parent.id, None), IdentifierQuoting::WhenNeeded).is_ok()
            {
                return Err("index scripting accepted an invalid index selection".into());
            }
            let mut inconsistent = schema.clone();
            let index = inconsistent.tables.iter_mut().find(|table| table.id == parent.id).unwrap()
                .native.as_mut().unwrap().indexes.iter_mut().find(|index| index.name == "prefix`index").unwrap();
            index.definition = Some("KEY `different` (`id`)".into());
            inconsistent.refresh_baseline = Some(inconsistent.definition_key(true));
            if object_script::generate(&inconsistent, system, &ObjectScript::Index(parent.id, Some("prefix`index".into())), IdentifierQuoting::WhenNeeded).is_ok() {
                return Err("index scripting accepted inconsistent native clauses".into());
            }
            for change_enforcement in [false, true] {
                let mut inconsistent = schema.clone();
                let check = inconsistent.tables.iter_mut().find(|table| table.id == parent.id).unwrap()
                    .native.as_mut().unwrap().checks.iter_mut().find(|check| check.name == "positive`id").unwrap();
                if change_enforcement {
                    check.disabled = !check.disabled;
                } else {
                    check.expression = "id < 0".into();
                }
                inconsistent.refresh_baseline = Some(inconsistent.definition_key(true));
                if object_script::generate(&inconsistent, system, &ObjectScript::Check(parent.id, "positive`id".into()), IdentifierQuoting::WhenNeeded).is_ok() {
                    return Err("check scripting accepted inconsistent native metadata".into());
                }
            }
            let table_script = system.script_tables(&restored, None, IdentifierQuoting::WhenNeeded)?;
            let view_script = object_script::generate(&restored, system, &ObjectScript::Views, IdentifierQuoting::WhenNeeded)?;
            execute(&mut client, "DROP VIEW `a_dependent`, `z_base`, `quote``view`; DROP TABLE `child`; DROP TABLE `parent`;")?;
            execute(&mut client, &table_script)?;
            execute(&mut client, "INSERT INTO `parent` (`id`) VALUES (7); INSERT INTO `child` (`id`, `parent_id`) VALUES (1, 7);")?;
            execute(&mut client, &view_script)?;
            let replayed = dbms::mysql::import::import(&profile, kind)?;
            if replayed.tables.len() != 2 || replayed.views.len() != 3 || replayed.links.len() != 1 {
                return Err("recreated object counts differ".into());
            }
            for original in &preview.table_definitions {
                let recreated = replayed.table_definitions.iter().find(|table| table.original_name == original.original_name)
                    .ok_or("recreated table metadata not found")?;
                if recreated.definition != original.definition || recreated.indexes != original.indexes {
                    return Err(format!("native table DDL or indexes changed: {}; before {}; after {}",
                        original.original_name, serde_json::json!([original.definition, original.indexes]),
                        serde_json::json!([recreated.definition, recreated.indexes])));
                }
            }
            for original in &preview.views {
                if !replayed.views.iter().any(|view| view.identity() == original.identity() && view.definition == original.definition) {
                    return Err(format!("view identity, security options or definition changed: {}", original.name));
                }
            }
            let data = execute(&mut client, "SELECT v.`id`, v.`text``value`, v.`doubled`, c.`status` FROM `a_dependent` v JOIN `child` c ON c.`parent_id` = v.`id`")?;
            if data.sets.first().map(|set| set.rows.as_slice()) != Some(&[vec!["7".into(), "it's working".into(), "14".into(), "3".into()]][..]) {
                return Err("recreated views, generated columns or defaults returned different data".into());
            }
            for (sql, constraint) in [
                ("INSERT INTO `parent` (`id`) VALUES (-1)", "positive`id"),
                ("INSERT INTO `child` (`id`, `parent_id`) VALUES (2, 999)", "parent_fk"),
            ] {
                let mut rejected = dbms::mysql::query::MySqlBackend::new(profile.clone(), kind);
                rejected.connect()?;
                let result = rejected.execute(sql);
                rejected.close();
                if !result.failed || !(result.message.contains(constraint)
                    || result.message.contains(&constraint.replace('`', "``"))) {
                    return Err(format!("expected violation of {constraint}, got: {}", result.message));
                }
            }
            execute(&mut client, "UPDATE `parent` SET `id`=8 WHERE `id`=7")?;
            let data = execute(&mut client, "SELECT `parent_id` FROM `child`")?;
            if data.sets.first().map(|set| set.rows.as_slice()) != Some(&[vec!["8".into()]][..]) {
                return Err("recreated foreign key did not cascade updates".into());
            }
            execute(&mut client, "DELETE FROM `parent` WHERE `id`=8")?;
            let data = execute(&mut client, "SELECT COUNT(*) FROM `child`")?;
            if data.sets.first().map(|set| set.rows.as_slice()) != Some(&[vec!["0".into()]][..]) {
                return Err("recreated foreign key did not cascade deletes".into());
            }
            execute(&mut client, "CREATE TABLE `inline_check` (`value` int CHECK (`value` > 0)) ENGINE=InnoDB")?;
            let inline_preview = dbms::mysql::import::import(&profile, kind)?;
            let inline_schema = physical_schema(&inline_preview)?;
            let inline_table = inline_schema.tables.iter().find(|table| table.name == "inline_check").ok_or("missing inline-check table")?;
            let native = inline_table.native.as_ref().ok_or("missing inline-check metadata")?;
            if native.checks.len() != 1 || native.checks[0].disabled || native.checks[0].expression.is_empty() {
                return Err("inline CHECK metadata was not preserved".into());
            }
            let clause = dbms::mysql::import::metadata::clauses::stored_constraint_clause(
                native.definition.as_deref().ok_or("missing inline-check DDL")?, &native.checks[0].name, false);
            let script = object_script::generate(&inline_schema, system,
                &ObjectScript::Check(inline_table.id, native.checks[0].name.clone()), IdentifierQuoting::WhenNeeded);
            if clause.is_ok() != script.is_ok() {
                return Err("inline CHECK scripting did not match native clause availability".into());
            }
            if clause.is_err() && object_script::generate(&inline_schema, system,
                &ObjectScript::Checks(None), IdentifierQuoting::WhenNeeded).is_ok() {
                return Err("check-folder scripting silently omitted an inline CHECK".into());
            }
            execute(&mut client, "DROP TABLE `inline_check`")?;
            execute(&mut client, concat!(
                "CREATE TABLE `key_fixture` (`id` int NOT NULL, `text` varchar(100) NOT NULL, `part` int NOT NULL, ",
                "PRIMARY KEY (`id`, `part`), UNIQUE KEY `odd``unique` (`text`(12), `part`) COMMENT 'unique, native', ",
                "KEY `ordinary` (`part`)) ENGINE=InnoDB; ",
                "INSERT INTO `key_fixture` VALUES (1, 'abcdefghijklX', 2);"
            ))?;
            let key_preview = dbms::mysql::import::import(&profile, kind)?;
            let key_schema = physical_schema(&key_preview)?;
            let key_schema: er_diagrams::test_support::diagram::models::Schema =
                serde_json::from_str(&serde_json::to_string(&key_schema).map_err(|error| error.to_string())?)
                    .map_err(|error| error.to_string())?;
            let fixture = key_schema.tables.iter().find(|table| table.name == "key_fixture").ok_or("missing key fixture")?;
            let native = fixture.native.as_ref().ok_or("missing key metadata")?;
            if native.indexes.iter().filter(|index| index.constraint).count() != 2 {
                return Err("primary/unique indexes were not imported as key constraints".into());
            }
            let folder = object_script::generate(&key_schema, system, &ObjectScript::Keys(Some(fixture.id)), IdentifierQuoting::Always)?;
            if folder.contains("ADD KEY `ordinary`") || !folder.contains("UNIQUE KEY `odd``unique`") || !folder.contains("PRIMARY KEY") {
                return Err("key-folder selection omitted keys or included ordinary indexes".into());
            }
            object_script::generate(&key_schema, system, &ObjectScript::Keys(None), IdentifierQuoting::WhenNeeded)?;
            for name in ["PRIMARY", "odd`unique"] {
                let script = object_script::generate(&key_schema, system,
                    &ObjectScript::Key(fixture.id, name.into()), IdentifierQuoting::WhenNeeded)?;
                execute(&mut client, if name == "PRIMARY" { "ALTER TABLE `key_fixture` DROP PRIMARY KEY" }
                    else { "ALTER TABLE `key_fixture` DROP INDEX `odd``unique`" })?;
                execute(&mut client, &script)?;
            }
            let individual = dbms::mysql::import::import(&profile, kind)?;
            if individual.table_definitions != key_preview.table_definitions {
                return Err("individual key replay changed native table definitions".into());
            }
            execute(&mut client, "ALTER TABLE `key_fixture` DROP PRIMARY KEY, DROP INDEX `odd``unique`")?;
            execute(&mut client, &folder)?;
            let replayed = dbms::mysql::import::import(&profile, kind)?;
            if replayed.table_definitions != key_preview.table_definitions {
                return Err("key-folder replay changed native table definitions".into());
            }
            for (sql, name) in [
                ("INSERT INTO `key_fixture` VALUES (1, 'different', 2)", "PRIMARY"),
                ("INSERT INTO `key_fixture` VALUES (2, 'abcdefghijklY', 2)", "odd"),
            ] {
                let mut rejected = dbms::mysql::query::MySqlBackend::new(profile.clone(), kind);
                rejected.connect()?;
                let result = rejected.execute(sql);
                rejected.close();
                if !result.failed || !result.message.contains(name) {
                    return Err(format!("recreated key did not reject duplicate data: {}", result.message));
                }
            }
            for name in ["ordinary", "missing"] {
                if object_script::generate(&key_schema, system, &ObjectScript::Key(fixture.id, name.into()), IdentifierQuoting::WhenNeeded).is_ok() {
                    return Err("key scripting accepted a non-key or missing selection".into());
                }
            }
            execute(&mut client, "DROP TABLE `key_fixture`")?;
            execute(&mut client, concat!(
                "CREATE TABLE `default_fixture` (`id` int PRIMARY KEY, ",
                "`text``value` varchar(100) NOT NULL DEFAULT 'it''s a,b\\\\path \u{e9}' COMMENT 'preserved', ",
                "`negative` int NOT NULL DEFAULT -12, `optional` int DEFAULT NULL, ",
                "`bits` bit(2) DEFAULT b'01', ",
                "`created` timestamp(6) NOT NULL DEFAULT current_timestamp(6) ON UPDATE current_timestamp(6), ",
                "`expression` int DEFAULT (abs(-3) + 2)) ENGINE=InnoDB;",
            ))?;
            let defaults_preview = dbms::mysql::import::import(&profile, kind)?;
            let defaults_schema = physical_schema(&defaults_preview)?;
            let defaults_schema: er_diagrams::test_support::diagram::models::Schema =
                serde_json::from_str(&serde_json::to_string(&defaults_schema).map_err(|error| error.to_string())?)
                    .map_err(|error| error.to_string())?;
            let fixture = defaults_schema.tables.iter().find(|table| table.name == "default_fixture").ok_or("missing default fixture")?;
            let native = fixture.native.as_ref().ok_or("missing default metadata")?;
            if native.columns.values().filter(|column| column.default.is_some()).count() != 6 {
                return Err("default import returned incorrect object counts".into());
            }
            let folder = object_script::generate(&defaults_schema, system,
                &ObjectScript::Defaults(Some(fixture.id)), IdentifierQuoting::Always)?;
            object_script::generate(&defaults_schema, system, &ObjectScript::Defaults(None), IdentifierQuoting::WhenNeeded)?;
            execute(&mut client, "SET @default_fixture_mode=@@SESSION.sql_mode; SET SESSION sql_mode='NO_BACKSLASH_ESCAPES,ANSI_QUOTES'")?;
            let caller_context = execute(&mut client, "SELECT @@SESSION.sql_mode, @@SESSION.character_set_client, @@SESSION.collation_connection")?;
            for name in native.columns.keys() {
                let script = object_script::generate(&defaults_schema, system,
                    &ObjectScript::Default(fixture.id, name.clone()), IdentifierQuoting::WhenNeeded)?;
                execute(&mut client, &format!("ALTER TABLE `default_fixture` ALTER COLUMN `{}` DROP DEFAULT", name.replace('`', "``")))?;
                execute(&mut client, &script)?;
            }
            // Deliberately change a target default: SET DEFAULT must restore it, not append an attribute.
            execute(&mut client, "ALTER TABLE `default_fixture` ALTER COLUMN `negative` SET DEFAULT 99")?;
            execute(&mut client, &folder)?;
            let restored_context = execute(&mut client, "SELECT @@SESSION.sql_mode, @@SESSION.character_set_client, @@SESSION.collation_connection")?;
            if caller_context.sets.first().map(|set| &set.rows) != restored_context.sets.first().map(|set| &set.rows) {
                return Err("default replay changed caller session context".into());
            }
            let replayed = dbms::mysql::import::import(&profile, kind)?;
            if replayed.table_definitions != defaults_preview.table_definitions {
                return Err(format!("default replay changed native table definitions or other column attributes: before {}; after {}",
                    native.definition.as_deref().unwrap_or("missing"),
                    replayed.table_definitions.iter().find(|table| table.original_name == "default_fixture").and_then(|table| table.definition.as_deref()).unwrap_or("missing")));
            }
            execute(&mut client, "INSERT INTO `default_fixture` (`id`) VALUES (1)")?;
            let data = execute(&mut client, "SELECT `text``value`, `negative`, `optional`, `bits`+0, `expression`, `created` IS NOT NULL FROM `default_fixture`")?;
            if data.sets.first().map(|set| set.rows.as_slice()) != Some(&[
                vec!["it's a,b\\path \u{e9}".into(), "-12".into(), "NULL".into(), "1".into(), "5".into(), "1".into()],
            ][..]) {
                return Err("recreated defaults produced different values".into());
            }
            if object_script::generate(&defaults_schema, system, &ObjectScript::Default(fixture.id, "missing".into()), IdentifierQuoting::WhenNeeded).is_ok() {
                return Err("default scripting accepted a missing selection".into());
            }
            let mut inconsistent = defaults_schema.clone();
            inconsistent.tables.iter_mut().find(|table| table.id == fixture.id).unwrap()
                .native.as_mut().unwrap().columns.get_mut("negative").unwrap().default.as_mut().unwrap().1 = "99".into();
            inconsistent.refresh_baseline = Some(inconsistent.definition_key(true));
            if object_script::generate(&inconsistent, system, &ObjectScript::Defaults(None), IdentifierQuoting::WhenNeeded).is_ok() {
                return Err("default scripting accepted inconsistent native metadata".into());
            }
            let mut stale = defaults_schema.clone();
            stale.tables[0].name.push_str("_changed");
            if object_script::generate(&stale, system, &ObjectScript::Defaults(None), IdentifierQuoting::WhenNeeded).is_ok()
                || object_script::generate(&defaults_schema, system, &ObjectScript::Defaults(Some(u64::MAX)), IdentifierQuoting::WhenNeeded).is_ok() {
                return Err("default scripting accepted stale metadata or a missing table".into());
            }
            execute(&mut client, "SET SESSION sql_mode=@default_fixture_mode")?;
            execute(&mut client, "DROP TABLE `default_fixture`")?;
            execute(&mut client, concat!(
                "CREATE TABLE `trigger_source` (`id` int PRIMARY KEY, `value` int NOT NULL); ",
                "CREATE TABLE `trigger_log` (`value` int, `message` varchar(100)) CHARACTER SET utf8mb4; ",
                "SET @fixture_mode=@@SESSION.sql_mode; ",
                "SET SESSION sql_mode='ANSI_QUOTES,NO_BACKSLASH_ESCAPES,PIPES_AS_CONCAT'; ",
                "CREATE TRIGGER `z_first``trigger` BEFORE INSERT ON `trigger_source` FOR EACH ROW SET NEW.`value`=NEW.`value`+2; ",
                "CREATE TRIGGER `a_second` BEFORE INSERT ON `trigger_source` FOR EACH ROW SET NEW.`value`=NEW.`value`*3; ",
                "CREATE TRIGGER `audit_trigger` AFTER INSERT ON `trigger_source` FOR EACH ROW BEGIN ",
                "INSERT INTO `trigger_log` VALUES (NEW.`value`, 'h\u{e9}llo\\path' || ', done'); ",
                "INSERT INTO `trigger_log` VALUES (-NEW.`value`, 'second statement'); END; ",
                "SET SESSION sql_mode=@fixture_mode;",
            ))?;
            let trigger_preview = dbms::mysql::import::import(&profile, kind)?;
            let trigger_schema = physical_schema(&trigger_preview)?;
            let trigger_schema: er_diagrams::test_support::diagram::models::Schema = serde_json::from_str(&serde_json::to_string(&trigger_schema).map_err(|error| error.to_string())?)
                .map_err(|error| error.to_string())?;
            let source = trigger_schema.tables.iter().find(|table| table.name == "trigger_source").ok_or("missing trigger table")?;
            let triggers = &source.native.as_ref().ok_or("missing trigger metadata")?.triggers;
            if triggers.len() != 3 || triggers.iter().any(|trigger| !trigger.schema.is_empty()) {
                return Err("trigger import returned incorrect object counts".into());
            }
            let all_triggers = object_script::generate(&trigger_schema, system, &ObjectScript::Triggers(None), IdentifierQuoting::WhenNeeded)?;
            let per_table = object_script::generate(&trigger_schema, system, &ObjectScript::Triggers(Some(source.id)), IdentifierQuoting::WhenNeeded)?;
            if per_table != all_triggers {
                return Err("trigger-folder scripts differed for the only table with triggers".into());
            }
            let caller_context = execute(&mut client, "SELECT @@SESSION.sql_mode, @@SESSION.character_set_client, @@SESSION.collation_connection")?;
            for name in ["z_first`trigger", "a_second", "audit_trigger"] {
                let script = object_script::generate(&trigger_schema, system,
                    &ObjectScript::Trigger(source.id, name.into()), IdentifierQuoting::WhenNeeded)?;
                execute(&mut client, &format!("DROP TRIGGER `{}`", name.replace('`', "``")))?;
                execute(&mut client, &script)?;
            }
            let individual_replay = dbms::mysql::import::import(&profile, kind)?;
            if individual_replay.table_definitions != trigger_preview.table_definitions {
                return Err("individual trigger replay changed definitions, order or creation context".into());
            }
            let audit_script = object_script::generate(&trigger_schema, system,
                &ObjectScript::Trigger(source.id, "audit_trigger".into()), IdentifierQuoting::Always)?;
            let original_collation = &triggers[0].mysql.as_ref().ok_or("missing trigger context")?.database_collation;
            let different_collation = if original_collation == "utf8mb4_general_ci" { "utf8mb4_unicode_ci" } else { "utf8mb4_general_ci" };
            execute(&mut client, "DROP TRIGGER `audit_trigger`")?;
            execute(&mut admin, &format!("ALTER DATABASE `{database}` COLLATE {different_collation}"))?;
            let mut rejected = dbms::mysql::query::MySqlBackend::new(profile.clone(), kind);
            rejected.connect()?;
            let rejection = rejected.execute(&audit_script);
            rejected.close();
            execute(&mut admin, &format!("ALTER DATABASE `{database}` COLLATE `{}`", original_collation.replace('`', "``")))?;
            if !rejection.failed || !rejection.message.to_ascii_lowercase().contains("subquery returns more than 1 row") {
                return Err(format!("trigger replay did not reject a different database collation: {}", rejection.message));
            }
            execute(&mut client, &audit_script)?;
            execute(&mut client, "DROP TRIGGER `z_first``trigger`; DROP TRIGGER `a_second`; DROP TRIGGER `audit_trigger`;")?;
            execute(&mut client, &all_triggers)?;
            let restored_context = execute(&mut client, "SELECT @@SESSION.sql_mode, @@SESSION.character_set_client, @@SESSION.collation_connection")?;
            if caller_context.sets.first().map(|set| &set.rows) != restored_context.sets.first().map(|set| &set.rows) {
                return Err("trigger replay changed caller session context".into());
            }
            let replayed = dbms::mysql::import::import(&profile, kind)?;
            if replayed.table_definitions != trigger_preview.table_definitions {
                let before = trigger_preview.table_definitions.iter().flat_map(|table| &table.triggers)
                    .map(|trigger| (&trigger.name, &trigger.sql, trigger.mysql.as_ref().map(|settings| (
                        &settings.sql_mode, &settings.character_set_client, &settings.collation_connection, &settings.database_collation, settings.action_order))))
                    .collect::<Vec<_>>();
                let after = replayed.table_definitions.iter().flat_map(|table| &table.triggers)
                    .map(|trigger| (&trigger.name, &trigger.sql, trigger.mysql.as_ref().map(|settings| (
                        &settings.sql_mode, &settings.character_set_client, &settings.collation_connection, &settings.database_collation, settings.action_order))))
                    .collect::<Vec<_>>();
                return Err(format!("trigger replay changed native definitions, order or creation context: before {}; after {}",
                    serde_json::json!(before), serde_json::json!(after)));
            }
            execute(&mut client, "INSERT INTO `trigger_source` VALUES (1, 4)")?;
            let data = execute(&mut client, "SELECT `value`, `message` FROM `trigger_log` ORDER BY `value` DESC")?;
            if data.sets.first().map(|set| set.rows.as_slice()) != Some(&[
                vec!["18".into(), "h\u{e9}llo\\path, done".into()],
                vec!["-18".into(), "second statement".into()],
            ][..]) {
                return Err("trigger replay changed order, compound body, SQL mode or Unicode behavior".into());
            }
            for selection in [ObjectScript::Trigger(source.id, "missing".into()), ObjectScript::Triggers(Some(u64::MAX))] {
                if object_script::generate(&trigger_schema, system, &selection, IdentifierQuoting::WhenNeeded).is_ok() {
                    return Err("trigger scripting accepted a missing selection".into());
                }
            }
            let mut edited = trigger_schema.clone();
            edited.tables[0].name.push_str("_changed");
            if object_script::generate(&edited, system, &ObjectScript::Triggers(None), IdentifierQuoting::WhenNeeded).is_ok() {
                return Err("trigger scripting accepted stale imported metadata".into());
            }
            execute(&mut client, "DROP TABLE `trigger_source`; DROP TABLE `trigger_log`;")?;
            execute(&mut client, concat!(
                "SET @fixture_mode=@@SESSION.sql_mode; ",
                "SET SESSION sql_mode='ANSI_QUOTES,NO_BACKSLASH_ESCAPES,PIPES_AS_CONCAT'; ",
                "CREATE FUNCTION `z_base``function` (`input` int) RETURNS int DETERMINISTIC NO SQL SQL SECURITY INVOKER ",
                "COMMENT 'base, it''s native' RETURN `input`+2; ",
                "CREATE FUNCTION `a_dependent_function` (`input` int) RETURNS int DETERMINISTIC NO SQL SQL SECURITY DEFINER ",
                "RETURN `z_base``function`(`input`)*3; ",
                "CREATE FUNCTION `text_function` () RETURNS varchar(100) CHARACTER SET utf8mb4 DETERMINISTIC NO SQL ",
                "RETURN 'h\u{e9}llo\\path' || ', done'; ",
                "CREATE PROCEDURE `z_base``procedure` (IN `input` int, OUT `output` int, INOUT `accumulator` int) ",
                "SQL SECURITY INVOKER COMMENT 'compound; native' BEGIN ",
                "SET `output`=`a_dependent_function`(`input`); SET `accumulator`=`accumulator`+`output`; END; ",
                "CREATE PROCEDURE `a_dependent_procedure` (IN `input` int, OUT `output` int) ",
                "BEGIN DECLARE `accumulator` int DEFAULT 10; CALL `z_base``procedure`(`input`, `output`, `accumulator`); ",
                "SET `output`=`accumulator`; END; ",
                "SET SESSION sql_mode=@fixture_mode;",
            ))?;
            let routine_preview = dbms::mysql::import::import(&profile, kind)?;
            if routine_preview.procedures.len() != 2 || routine_preview.functions.len() != 3 || !routine_preview.warnings.is_empty() {
                return Err("routine import returned incorrect object counts or incomplete metadata".into());
            }
            let routine_schema = physical_schema(&routine_preview)?;
            let routine_schema: er_diagrams::test_support::diagram::models::Schema =
                serde_json::from_str(&serde_json::to_string(&routine_schema).map_err(|error| error.to_string())?)
                    .map_err(|error| error.to_string())?;
            let functions = object_script::generate(&routine_schema, system, &ObjectScript::Functions, IdentifierQuoting::WhenNeeded)?;
            let procedures = object_script::generate(&routine_schema, system, &ObjectScript::Procedures, IdentifierQuoting::Always)?;
            let caller_context = execute(&mut client, "SELECT @@SESSION.sql_mode, @@SESSION.character_set_client, @@SESSION.collation_connection")?;
            for name in ["z_base`function", "a_dependent_function", "text_function"] {
                let script = object_script::generate(&routine_schema, system,
                    &ObjectScript::Function(name.into()), IdentifierQuoting::WhenNeeded)?;
                execute(&mut client, &format!("DROP FUNCTION `{}`", name.replace('`', "``")))?;
                execute(&mut client, &script)?;
            }
            for name in ["z_base`procedure", "a_dependent_procedure"] {
                let script = object_script::generate(&routine_schema, system,
                    &ObjectScript::Procedure(name.into()), IdentifierQuoting::WhenNeeded)?;
                execute(&mut client, &format!("DROP PROCEDURE `{}`", name.replace('`', "``")))?;
                execute(&mut client, &script)?;
            }
            let individually_replayed = dbms::mysql::import::import(&profile, kind)?;
            if individually_replayed.procedures != routine_preview.procedures || individually_replayed.functions != routine_preview.functions {
                return Err("individual routine replay changed native definitions or creation context".into());
            }
            execute(&mut client, "DROP FUNCTION `z_base``function`; DROP FUNCTION `a_dependent_function`; DROP FUNCTION `text_function`; \
                DROP PROCEDURE `z_base``procedure`; DROP PROCEDURE `a_dependent_procedure`;")?;
            execute(&mut client, &functions)?;
            execute(&mut client, &procedures)?;
            let replayed = dbms::mysql::import::import(&profile, kind)?;
            if replayed.procedures != routine_preview.procedures || replayed.functions != routine_preview.functions {
                return Err("routine-folder replay changed native definitions or creation context".into());
            }
            let restored_context = execute(&mut client, "SELECT @@SESSION.sql_mode, @@SESSION.character_set_client, @@SESSION.collation_connection")?;
            if caller_context.sets.first().map(|set| &set.rows) != restored_context.sets.first().map(|set| &set.rows) {
                return Err("routine replay changed caller session context".into());
            }
            execute(&mut client, "SET @routine_output=0; CALL `a_dependent_procedure`(4, @routine_output)")?;
            let data = execute(&mut client, "SELECT @routine_output, `a_dependent_function`(4), `text_function`()")?;
            if data.sets.first().map(|set| set.rows.as_slice()) != Some(&[
                vec!["28".into(), "18".into(), "h\u{e9}llo\\path, done".into()],
            ][..]) {
                return Err("recreated routines changed parameters, compound bodies, SQL modes or Unicode results".into());
            }
            for selection in [ObjectScript::Function("missing".into()), ObjectScript::Procedure("missing".into())] {
                if object_script::generate(&routine_schema, system, &selection, IdentifierQuoting::WhenNeeded).is_ok() {
                    return Err("routine scripting accepted a missing selection".into());
                }
            }
            execute(&mut client, "DROP VIEW `a_dependent`, `z_base`, `quote``view`; DROP TABLE `child`; DROP TABLE `parent`;")?;
            let routine_only = dbms::mysql::import::import(&profile, kind)?;
            if !routine_only.tables.is_empty() || routine_only.procedures != routine_preview.procedures || routine_only.functions != routine_preview.functions {
                return Err("routine-only database import lost native routine metadata".into());
            }
            let routine_only_schema = physical_schema(&routine_only)?;
            object_script::generate(&routine_only_schema, system, &ObjectScript::Functions, IdentifierQuoting::WhenNeeded)?;
            object_script::generate(&routine_only_schema, system, &ObjectScript::Procedures, IdentifierQuoting::WhenNeeded)?;
            if kind == Dbms::MariaDb {
                execute(&mut client, concat!(
                    "CREATE SEQUENCE `z_ascending``sequence` START WITH 10 INCREMENT BY 3 MINVALUE 1 MAXVALUE 100 CACHE 20 NOCYCLE ENGINE=InnoDB; ",
                    "CREATE SEQUENCE `a_descending_sequence` START WITH -2 INCREMENT BY -2 MINVALUE -6 MAXVALUE -2 NOCACHE CYCLE ENGINE=InnoDB; ",
                    "SELECT NEXT VALUE FOR `z_ascending``sequence`;",
                ))?;
                let sequences_preview = dbms::mysql::import::import(&profile, kind)?;
                if sequences_preview.sequences.len() != 2 || !sequences_preview.tables.is_empty() {
                    return Err("MariaDB sequences were missing or imported as ordinary tables".into());
                }
                let sequence_schema = physical_schema(&sequences_preview)?;
                let sequence_schema: er_diagrams::test_support::diagram::models::Schema =
                    serde_json::from_str(&serde_json::to_string(&sequence_schema).map_err(|error| error.to_string())?)
                        .map_err(|error| error.to_string())?;
                let folder = object_script::generate(&sequence_schema, system, &ObjectScript::Sequences, IdentifierQuoting::Always)?;
                for name in ["z_ascending`sequence", "a_descending_sequence"] {
                    let script = object_script::generate(&sequence_schema, system, &ObjectScript::Sequence(name.into()), IdentifierQuoting::WhenNeeded)?;
                    execute(&mut client, &format!("DROP SEQUENCE `{}`", name.replace('`', "``")))?;
                    execute(&mut client, &script)?;
                }
                let individual = dbms::mysql::import::import(&profile, kind)?;
                if individual.sequences != sequences_preview.sequences {
                    return Err("individual MariaDB sequence replay changed configured metadata".into());
                }
                execute(&mut client, "DROP SEQUENCE `z_ascending``sequence`, `a_descending_sequence`")?;
                execute(&mut client, &folder)?;
                let replayed = dbms::mysql::import::import(&profile, kind)?;
                if replayed.sequences != sequences_preview.sequences {
                    return Err("MariaDB sequence-folder replay changed native definitions".into());
                }
                for expected in [vec!["10".into(), "-2".into()], vec!["13".into(), "-4".into()],
                    vec!["16".into(), "-6".into()], vec!["19".into(), "-2".into()]] {
                    let data = execute(&mut client, "SELECT NEXT VALUE FOR `z_ascending``sequence`, NEXT VALUE FOR `a_descending_sequence`")?;
                    if data.sets.first().map(|set| set.rows.as_slice()) != Some(&[expected][..]) {
                        return Err("recreated MariaDB sequences changed configured starts, increments or cycle behavior".into());
                    }
                }
                execute(&mut client, "DROP FUNCTION `z_base``function`; DROP FUNCTION `a_dependent_function`; DROP FUNCTION `text_function`; \
                    DROP PROCEDURE `z_base``procedure`; DROP PROCEDURE `a_dependent_procedure`;")?;
                let only_sequences = dbms::mysql::import::import(&profile, kind)?;
                if !only_sequences.tables.is_empty() || !only_sequences.functions.is_empty()
                    || !only_sequences.procedures.is_empty() || only_sequences.sequences != sequences_preview.sequences {
                    return Err("sequence-only MariaDB import lost configured sequence metadata".into());
                }
                let schema = physical_schema(&only_sequences)?;
                object_script::generate(&schema, system, &ObjectScript::Sequences, IdentifierQuoting::WhenNeeded)?;
                execute(&mut client, "CREATE TABLE `sequence_default` (`id` bigint NOT NULL DEFAULT (NEXT VALUE FOR `z_ascending``sequence`) PRIMARY KEY)")?;
                let with_default = dbms::mysql::import::import(&profile, kind)?;
                if with_default.tables.len() != 1 || with_default.sequences.len() != 2 {
                    return Err("sequence-backed table import lost tables or sequences".into());
                }
                let schema = physical_schema(&with_default)?;
                let table = schema.tables.first().ok_or("missing sequence-backed table")?;
                let script = object_script::generate(&schema, system,
                    &ObjectScript::Default(table.id, "id".into()), IdentifierQuoting::WhenNeeded)?;
                execute(&mut client, "ALTER TABLE `sequence_default` ALTER COLUMN `id` DROP DEFAULT")?;
                execute(&mut client, &script)?;
                execute(&mut client, "INSERT INTO `sequence_default` () VALUES ()")?;
                let data = execute(&mut client, "SELECT `id` FROM `sequence_default`")?;
                if data.sets.first().map(|set| set.rows.as_slice()) != Some(&[vec!["22".into()]][..]) {
                    return Err("recreated MariaDB sequence-backed default returned an incorrect value".into());
                }
                execute(&mut client, "DROP TABLE `sequence_default`; CREATE SEQUENCE `multi_primary_sequence` INCREMENT BY 0 NOCACHE")?;
                let multi_primary = dbms::mysql::import::import(&profile, kind)?;
                let schema = physical_schema(&multi_primary)?;
                let script = object_script::generate(&schema, system,
                    &ObjectScript::Sequence("multi_primary_sequence".into()), IdentifierQuoting::WhenNeeded)?;
                execute(&mut client, "DROP SEQUENCE `multi_primary_sequence`")?;
                execute(&mut client, &script)?;
                let replayed = dbms::mysql::import::import(&profile, kind)?;
                if replayed.sequences != multi_primary.sequences {
                    return Err("MariaDB multi-primary increment-zero sequence replay changed its definition".into());
                }
            }
            execute(&mut admin, &format!("CREATE USER `{grant_account}`@`localhost` ACCOUNT LOCK"))?;
            grant_account_created = true;
            execute(&mut client, &format!(concat!(
                "CREATE TABLE `grant``table` (`id` int, `visible``column` int, `secret` int); ",
                "INSERT INTO `grant``table` VALUES (1, 7, 99); ",
                "CREATE TABLE `grant_plain` (`id` int); ",
                "CREATE VIEW `grant_view` AS SELECT `visible``column` FROM `grant``table`; ",
                "GRANT INSERT ON `grant``table` TO `{grant_account}`@`localhost`; ",
                "GRANT SELECT (`visible``column`), UPDATE (`visible``column`) ON `grant``table` TO `{grant_account}`@`localhost` WITH GRANT OPTION; ",
                "GRANT DELETE ON `grant_plain` TO `{grant_account}`@`localhost`; ",
                "GRANT SELECT ON `grant_view` TO `{grant_account}`@`localhost` WITH GRANT OPTION;"
            ), grant_account=grant_account))?;
            if kind == Dbms::MariaDb {
                execute(&mut client, &format!(concat!(
                    "CREATE SEQUENCE `grant``sequence` START WITH 100 NOCACHE; ",
                    "CREATE SEQUENCE `denied_grant_sequence` START WITH 200 NOCACHE; ",
                    "GRANT SELECT ON `grant``sequence` TO `{grant_account}`@`localhost`; ",
                    "GRANT INSERT ON `grant``sequence` TO `{grant_account}`@`localhost` WITH GRANT OPTION; ",
                    "GRANT SELECT ON `denied_grant_sequence` TO `{grant_account}`@`localhost`;"
                ), grant_account=grant_account))?;
            }
            let grants_preview = dbms::mysql::import::import(&profile, kind)?;
            let grants = &grants_preview.catalog.relation_grants;
            let expected_grants = if kind == Dbms::MariaDb { 8 } else { 5 };
            if grants.len() != expected_grants || !grants.iter().any(|grant| grant.field.as_deref() == Some("visible`column"))
                || !grants.iter().any(|grant| grant.grant_option == Some(0))
                || !grants.iter().any(|grant| grant.grant_option == Some(1)) {
                return Err(format!("visible table/column grants were not imported correctly: {}", serde_json::json!(grants)));
            }
            let grants_schema = physical_schema(&grants_preview)?;
            let grants_schema: er_diagrams::test_support::diagram::models::Schema =
                serde_json::from_str(&serde_json::to_string(&grants_schema).map_err(|error| error.to_string())?)
                    .map_err(|error| error.to_string())?;
            use er_diagrams::test_support::ddl::metadata::CatalogKind;
            let folder = object_script::generate(&grants_schema, system,
                &ObjectScript::Catalog(CatalogKind::RelationGrant, None), IdentifierQuoting::Always)?;
            let mut revoke_grants = format!(concat!(
                "REVOKE ALL PRIVILEGES ON `grant``table` FROM `{grant_account}`@`localhost`; ",
                "REVOKE GRANT OPTION ON `grant``table` FROM `{grant_account}`@`localhost`; ",
                "REVOKE DELETE ON `grant_plain` FROM `{grant_account}`@`localhost`; ",
                "REVOKE SELECT, GRANT OPTION ON `grant_view` FROM `{grant_account}`@`localhost`;"
            ), grant_account=grant_account);
            if kind == Dbms::MariaDb {
                revoke_grants.push_str(&format!(concat!(
                    " REVOKE SELECT, INSERT, GRANT OPTION ON `grant``sequence` FROM `{grant_account}`@`localhost`; ",
                    "REVOKE SELECT ON `denied_grant_sequence` FROM `{grant_account}`@`localhost`;"
                ), grant_account=grant_account));
            }
            execute(&mut client, &revoke_grants)?;
            let revoked = dbms::mysql::import::import(&profile, kind)?;
            if !revoked.catalog.relation_grants.is_empty() {
                return Err(format!("fixture privileges were not fully revoked: {}", serde_json::json!(revoked.catalog.relation_grants)));
            }
            for grant in grants {
                let script = object_script::generate(&grants_schema, system,
                    &ObjectScript::Catalog(CatalogKind::RelationGrant, Some(grant.display_name())), IdentifierQuoting::WhenNeeded)?;
                execute(&mut client, &script)?;
            }
            let individually_replayed = dbms::mysql::import::import(&profile, kind)?;
            if individually_replayed.catalog.relation_grants != *grants {
                return Err("individual table/column grants changed privileges or grant options".into());
            }
            execute(&mut client, &revoke_grants)?;
            execute(&mut client, &folder)?;
            let replayed = dbms::mysql::import::import(&profile, kind)?;
            if replayed.catalog.relation_grants != *grants {
                return Err(format!("table/column grant replay changed privileges or grant options: before {}; after {}",
                    serde_json::json!(grants), serde_json::json!(replayed.catalog.relation_grants)));
            }
            execute(&mut client, &format!(concat!(
                "CREATE DEFINER=`{grant_account}`@`localhost` SQL SECURITY DEFINER VIEW `allowed_grant_view` AS SELECT `visible``column` FROM `grant``table`; ",
                "CREATE DEFINER=`{grant_account}`@`localhost` SQL SECURITY DEFINER VIEW `denied_grant_view` AS SELECT `secret` FROM `grant``table`;"
            ), grant_account=grant_account))?;
            let data = execute(&mut client, "SELECT * FROM `allowed_grant_view`")?;
            if data.sets.first().map(|set| set.rows.as_slice()) != Some(&[vec!["7".into()]][..]) {
                return Err("recreated column grant did not permit the selected column".into());
            }
            let mut denied = dbms::mysql::query::MySqlBackend::new(profile.clone(), kind);
            denied.connect()?;
            let denial = denied.execute("SELECT * FROM `denied_grant_view`");
            denied.close();
            if !denial.failed {
                return Err("column-grant replay exposed an ungranted column".into());
            }
            if kind == Dbms::MariaDb {
                execute(&mut client, &format!(concat!(
                    "CREATE DEFINER=`{grant_account}`@`localhost` FUNCTION `allowed_sequence_grant`() RETURNS bigint ",
                    "SQL SECURITY DEFINER RETURN NEXT VALUE FOR `grant``sequence`; ",
                    "CREATE DEFINER=`{grant_account}`@`localhost` FUNCTION `denied_sequence_grant`() RETURNS bigint ",
                    "SQL SECURITY DEFINER RETURN NEXT VALUE FOR `denied_grant_sequence`; ",
                    "GRANT EXECUTE ON FUNCTION `allowed_sequence_grant` TO `{grant_account}`@`localhost`; ",
                    "GRANT EXECUTE ON FUNCTION `denied_sequence_grant` TO `{grant_account}`@`localhost`;"
                ), grant_account=grant_account))?;
                let data = execute(&mut client, "SELECT `allowed_sequence_grant`()")?;
                if data.sets.first().map(|set| set.rows.as_slice()) != Some(&[vec!["100".into()]][..]) {
                    return Err("recreated MariaDB sequence grant did not permit NEXT VALUE".into());
                }
                let mut denied = dbms::mysql::query::MySqlBackend::new(profile.clone(), kind);
                denied.connect()?;
                let denial = denied.execute("SELECT `denied_sequence_grant`()");
                denied.close();
                if !denial.failed
                    || !denial.message.to_ascii_lowercase().contains("insert command denied")
                    || !denial.message.contains("denied_grant_sequence")
                {
                    return Err(format!("SELECT-only sequence grant did not deny NEXT VALUE at the sequence: {}", denial.message));
                }
            }
            execute(&mut client, &format!(concat!(
                "CREATE FUNCTION `Grant``Routine`() RETURNS int DETERMINISTIC NO SQL SQL SECURITY INVOKER RETURN 42; ",
                "CREATE PROCEDURE `Grant``Routine`() SQL SECURITY INVOKER SELECT 43; ",
                "CREATE FUNCTION `grant_option_only`() RETURNS int DETERMINISTIC NO SQL SQL SECURITY INVOKER RETURN 44; ",
                "CREATE PROCEDURE `grant_option_only`() SQL SECURITY INVOKER SELECT 45; ",
                "CREATE FUNCTION `denied_routine_target`() RETURNS int DETERMINISTIC NO SQL SQL SECURITY INVOKER RETURN 99; ",
                "GRANT EXECUTE, ALTER ROUTINE ON FUNCTION `Grant``Routine` TO `{grant_account}`@`localhost` WITH GRANT OPTION; ",
                "GRANT EXECUTE ON PROCEDURE `Grant``Routine` TO `{grant_account}`@`localhost`; ",
                "GRANT EXECUTE ON FUNCTION `grant_option_only` TO `{grant_account}`@`localhost` WITH GRANT OPTION; ",
                "REVOKE EXECUTE ON FUNCTION `grant_option_only` FROM `{grant_account}`@`localhost`; ",
                "GRANT ALTER ROUTINE ON PROCEDURE `grant_option_only` TO `{grant_account}`@`localhost` WITH GRANT OPTION; ",
                "REVOKE ALTER ROUTINE ON PROCEDURE `grant_option_only` FROM `{grant_account}`@`localhost`;"
            ), grant_account=grant_account))?;
            let routine_preview = dbms::mysql::import::import(&profile, kind)?;
            if routine_preview.warnings.iter().any(|warning| warning.contains("mysql.procs_priv")) {
                return Err("live test login cannot read the routine-privilege catalog".into());
            }
            let account_display = format!("'{grant_account}'@'localhost'");
            let fixture_grants = routine_preview.catalog.object_grants.iter()
                .filter(|grant| ["Grant`Routine", "grant_option_only"].contains(&grant.object.as_str()) && grant.grantee == account_display)
                .collect::<Vec<_>>();
            if fixture_grants.len() != 5
                || fixture_grants.iter().filter(|grant| grant.object == "grant_option_only" && grant.privilege == "GRANT OPTION" && grant.grant_option == Some(1)).count() != 2
                || !fixture_grants.iter().any(|grant| grant.object_type == 15 && grant.privilege == "ALTER ROUTINE" && grant.grant_option == Some(1))
                || !fixture_grants.iter().any(|grant| grant.object_type == 5 && grant.grant_option == Some(0)) {
                return Err(format!("routine grants were not imported faithfully: {}", serde_json::json!(fixture_grants)));
            }
            let routine_schema = physical_schema(&routine_preview)?;
            let routine_schema: er_diagrams::test_support::diagram::models::Schema =
                serde_json::from_str(&serde_json::to_string(&routine_schema).map_err(|error| error.to_string())?)
                    .map_err(|error| error.to_string())?;
            let folder = object_script::generate(&routine_schema, system,
                &ObjectScript::Catalog(CatalogKind::ObjectGrant, None), IdentifierQuoting::Always)?;
            let revoke = format!(concat!(
                "REVOKE EXECUTE, ALTER ROUTINE, GRANT OPTION ON FUNCTION `Grant``Routine` FROM `{grant_account}`@`localhost`; ",
                "REVOKE EXECUTE ON PROCEDURE `Grant``Routine` FROM `{grant_account}`@`localhost`; ",
                "REVOKE GRANT OPTION ON FUNCTION `grant_option_only` FROM `{grant_account}`@`localhost`; ",
                "REVOKE GRANT OPTION ON PROCEDURE `grant_option_only` FROM `{grant_account}`@`localhost`;"
            ), grant_account=grant_account);
            for individual in [true, false] {
                execute(&mut client, &revoke)?;
                let revoked = dbms::mysql::import::import(&profile, kind)?;
                if revoked.catalog.object_grants.iter().any(|grant| ["Grant`Routine", "grant_option_only"].contains(&grant.object.as_str()) && grant.grantee == account_display) {
                    return Err("routine fixture grants were not fully revoked".into());
                }
                if individual {
                    for grant in &fixture_grants {
                        let sql = object_script::generate(&routine_schema, system,
                            &ObjectScript::Catalog(CatalogKind::ObjectGrant, Some(grant.display_name())), IdentifierQuoting::WhenNeeded)?;
                        execute(&mut client, &sql)?;
                    }
                } else {
                    execute(&mut client, &folder)?;
                }
                let replayed = dbms::mysql::import::import(&profile, kind)?;
                if replayed.catalog.object_grants != routine_preview.catalog.object_grants {
                    return Err("routine grant replay changed privileges, routine kind or grant options".into());
                }
            }
            execute(&mut client, &format!(concat!(
                "CREATE DEFINER=`{grant_account}`@`localhost` FUNCTION `allowed_routine_wrapper`() RETURNS int READS SQL DATA ",
                "SQL SECURITY DEFINER RETURN `Grant``Routine`(); ",
                "CREATE DEFINER=`{grant_account}`@`localhost` PROCEDURE `allowed_procedure_wrapper`() ",
                "SQL SECURITY DEFINER CALL `Grant``Routine`(); ",
                "CREATE DEFINER=`{grant_account}`@`localhost` FUNCTION `denied_routine_wrapper`() RETURNS int READS SQL DATA ",
                "SQL SECURITY DEFINER RETURN `denied_routine_target`(); ",
                "CREATE DEFINER=`{grant_account}`@`localhost` FUNCTION `grant_only_function_wrapper`() RETURNS int READS SQL DATA ",
                "SQL SECURITY DEFINER RETURN `grant_option_only`(); ",
                "CREATE DEFINER=`{grant_account}`@`localhost` PROCEDURE `grant_only_procedure_wrapper`() ",
                "SQL SECURITY DEFINER CALL `grant_option_only`(); ",
                "GRANT EXECUTE ON FUNCTION `allowed_routine_wrapper` TO `{grant_account}`@`localhost`; ",
                "GRANT EXECUTE ON PROCEDURE `allowed_procedure_wrapper` TO `{grant_account}`@`localhost`; ",
                "GRANT EXECUTE ON FUNCTION `denied_routine_wrapper` TO `{grant_account}`@`localhost`; ",
                "GRANT EXECUTE ON FUNCTION `grant_only_function_wrapper` TO `{grant_account}`@`localhost`; ",
                "GRANT EXECUTE ON PROCEDURE `grant_only_procedure_wrapper` TO `{grant_account}`@`localhost`;"
            ), grant_account=grant_account))?;
            for (sql, expected) in [("SELECT `allowed_routine_wrapper`()", "42"), ("CALL `allowed_procedure_wrapper`()", "43")] {
                let data = execute(&mut client, sql)?;
                if data.sets.first().map(|set| set.rows.as_slice()) != Some(&[vec![expected.into()]][..]) {
                    return Err("recreated routine EXECUTE grant did not permit the selected routine".into());
                }
            }
            let mut denied = dbms::mysql::query::MySqlBackend::new(profile.clone(), kind);
            denied.connect()?;
            let denial = denied.execute("SELECT `denied_routine_wrapper`()");
            denied.close();
            if !denial.failed || !denial.message.to_ascii_lowercase().contains("execute command denied")
                || !denial.message.contains("denied_routine_target") {
                return Err(format!("routine grants did not deny the ungranted target: {}", denial.message));
            }
            for sql in ["SELECT `grant_only_function_wrapper`()", "CALL `grant_only_procedure_wrapper`()"] {
                let mut denied = dbms::mysql::query::MySqlBackend::new(profile.clone(), kind);
                denied.connect()?;
                let denial = denied.execute(sql);
                denied.close();
                if !denial.failed || !denial.message.to_ascii_lowercase().contains("execute command denied")
                    || !denial.message.contains("grant_option_only") {
                    return Err(format!("grant-option-only replay did not deny routine execution: {}", denial.message));
                }
            }
            let random = execute(&mut client, "SELECT HEX(RANDOM_BYTES(32))")?;
            let random = random.sets.first().and_then(|set| set.rows.first()).and_then(|row| row.first())
                .ok_or("server did not generate a temporary account password")?;
            if random.len() != 64 || !random.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err("server returned an invalid temporary account password".into());
            }
            execute(&mut admin, &format!("CREATE USER `{limited_account}`@`%` IDENTIFIED BY 'Er!1{random}'"))?;
            limited_account_created = true;
            execute(&mut client, &format!(concat!(
                "CREATE TABLE `limited_import_table` (`id` int); ",
                "GRANT SELECT ON `limited_import_table` TO `{limited_account}`@`%`;"
            ), limited_account=limited_account))?;
            let mut limited_profile = profile.clone();
            limited_profile.username = limited_account.clone();
            limited_profile.password = format!("Er!1{random}");
            execute(&mut client, &format!(
                "GRANT CREATE, SHOW VIEW ON `{escaped_database}`.* TO `{limited_account}`@`%`"
            ))?;
            let database_scope = dbms::mysql::import::import(&profile, kind)?;
            let expected_database_grants = database_scope.catalog.database_grants.iter()
                .filter(|grant| grant.grantee == format!("'{limited_account}'@'%'"))
                .cloned().collect::<Vec<_>>();
            if expected_database_grants.len() != 2
                || !expected_database_grants.iter().any(|grant| grant.database == database
                    && grant.privilege == "CREATE" && grant.grant_option == Some(0))
                || !expected_database_grants.iter().any(|grant| grant.database == database
                    && grant.privilege == "SHOW VIEW" && grant.grant_option == Some(0)) {
                return Err(format!("database-level privilege metadata was not imported faithfully: {}",
                    serde_json::json!(expected_database_grants)));
            }
            let database_schema = physical_schema(&database_scope)?;
            let mut database_schema: er_diagrams::test_support::diagram::models::Schema =
                serde_json::from_str(&serde_json::to_string(&database_schema).map_err(|error| error.to_string())?)
                    .map_err(|error| error.to_string())?;
            database_schema.catalog.database_grants = expected_database_grants.clone();
            database_schema.refresh_baseline = Some(database_schema.definition_key(true));
            let database_grant_script = object_script::generate(&database_schema, system,
                &ObjectScript::Catalog(CatalogKind::DatabaseGrant, None), IdentifierQuoting::WhenNeeded)?;
            execute(&mut client, &format!(
                "REVOKE CREATE, SHOW VIEW ON `{escaped_database}`.* FROM `{limited_account}`@`%`"
            ))?;
            let mut denied = dbms::mysql::query::MySqlBackend::new(limited_profile.clone(), kind);
            denied.connect()?;
            let denial = denied.execute("CREATE TABLE `database_scope_probe` (`id` int)");
            denied.close();
            if !denial.failed || !denial.message.to_ascii_lowercase().contains("create command denied") {
                return Err(format!("revoked database-level CREATE still permitted table creation: {}", denial.message));
            }
            execute(&mut client, &database_grant_script)?;
            let replayed_database_grants = dbms::mysql::import::import(&profile, kind)?;
            let replayed_database_grants = replayed_database_grants.catalog.database_grants.into_iter()
                .filter(|grant| grant.grantee == format!("'{limited_account}'@'%'")).collect::<Vec<_>>();
            if replayed_database_grants != expected_database_grants {
                let raw = execute(&mut client, &format!(
                    "SELECT TABLE_SCHEMA,PRIVILEGE_TYPE FROM information_schema.SCHEMA_PRIVILEGES \
                     WHERE GRANTEE=CONCAT(CHAR(39),'{limited_account}',CHAR(39),'@',CHAR(39),'%',CHAR(39)) \
                     ORDER BY TABLE_SCHEMA,PRIVILEGE_TYPE"
                ))?;
                return Err(format!("database-level privilege replay changed scope or grant options: before {}, after {}, raw {:?}",
                    serde_json::json!(expected_database_grants), serde_json::json!(replayed_database_grants),
                    raw.sets.first().map(|set| &set.rows)));
            }
            let mut allowed = dbms::mysql::query::MySqlBackend::new(limited_profile.clone(), kind);
            allowed.connect()?;
            let created = allowed.execute("CREATE TABLE `database_scope_probe` (`id` int)");
            allowed.close();
            if created.failed {
                return Err(format!("replayed database-level CREATE did not permit table creation: {}", created.message));
            }
            execute(&mut client, "DROP TABLE `database_scope_probe`")?;
            execute(&mut client, &format!(
                "REVOKE CREATE, SHOW VIEW ON `{escaped_database}`.* FROM `{limited_account}`@`%`"
            ))?;
            let limited = dbms::mysql::import::import(&limited_profile, kind)?;
            if limited.tables.len() != 1 || limited.tables[0].name != "limited_import_table"
                || !limited.catalog.object_grants.is_empty()
                || !limited.warnings.iter().any(|warning| warning.contains("cannot read mysql.procs_priv")) {
                return Err("restricted-login import did not preserve the table and explicitly warn about unavailable routine privileges".into());
            }
            let mut grant_only_schema = routine_schema.clone();
            grant_only_schema.catalog.object_grants.retain(|grant| grant.object == "grant_option_only");
            for grant in &mut grant_only_schema.catalog.object_grants {
                grant.grantee = format!("'{limited_account}'@'%'");
            }
            grant_only_schema.refresh_baseline = Some(grant_only_schema.definition_key(true));
            let script = object_script::generate(&grant_only_schema, system,
                &ObjectScript::Catalog(CatalogKind::ObjectGrant, None), IdentifierQuoting::Always)?;
            execute(&mut client, &script)?;
            for sql in [
                "ALTER FUNCTION `grant_option_only` COMMENT 'must remain denied'",
                "ALTER PROCEDURE `grant_option_only` COMMENT 'must remain denied'",
            ] {
                let mut denied = dbms::mysql::query::MySqlBackend::new(limited_profile.clone(), kind);
                denied.connect()?;
                let denial = denied.execute(sql);
                denied.close();
                if !denial.failed || !denial.message.to_ascii_lowercase().contains("alter routine command denied")
                    || !denial.message.contains("grant_option_only") {
                    return Err(format!("grant-option-only replay did not deny routine alteration: {}", denial.message));
                }
            }
            let selected = ObjectScript::Catalog(CatalogKind::RelationGrant, Some("missing".into()));
            if object_script::generate(&grants_schema, system, &selected, IdentifierQuoting::WhenNeeded).is_ok() {
                return Err("privilege scripting accepted a missing selection".into());
            }
            execute(&mut client, &format!(
                "CREATE TABLE `{dependency_database}`.`parent` (`id` int NOT NULL PRIMARY KEY); \
                 CREATE TABLE `cross_database_child` (`parent_id` int NOT NULL, \
                 CONSTRAINT `cross_database_fk` FOREIGN KEY (`parent_id`) \
                 REFERENCES `{dependency_database}`.`parent` (`id`)) ENGINE=InnoDB"
            ))?;
            let dependency_preview = dbms::mysql::import::import(&profile, kind)?;
            let dependency_schema = physical_schema(&dependency_preview)?;
            let local_parent = dependency_schema.tables.iter()
                .find(|table| table.schema_name.is_none() && table.name == "parent")
                .ok_or("missing selected-database parent table")?;
            let external_parent = dependency_schema.tables.iter()
                .find(|table| table.schema_name.as_deref() == Some(dependency_database.as_str())
                    && table.name == "parent")
                .ok_or("missing cross-database parent dependency")?;
            let cross_child = dependency_schema.tables.iter()
                .find(|table| table.name == "cross_database_child")
                .ok_or("missing cross-database child table")?;
            if local_parent.id == external_parent.id
                || !dependency_schema.relationships.iter().any(|relationship| {
                    relationship.from_table == cross_child.id
                        && relationship.to_table == external_parent.id
                })
                || external_parent.native.as_ref()
                    .and_then(|metadata| metadata.definition.as_ref()).is_some()
            {
                return Err("cross-database dependency identity, relationship or metadata is incorrect".into());
            }
            let dependency_script = dbms::mysql::script::table::generate(
                &dependency_schema, IdentifierQuoting::WhenNeeded, system, None)?;
            if !dependency_script.contains("cross_database_child")
                || dependency_script.contains(&format!("CREATE TABLE `{dependency_database}`.`parent`"))
            {
                return Err("table scripting recreated the external dependency or omitted its child".into());
            }
            if dbms::mysql::script::table::generate(
                &dependency_schema, IdentifierQuoting::WhenNeeded, system, Some(external_parent.id),
            ).is_ok() {
                return Err("table scripting accepted a selected external dependency".into());
            }
            client.close();
            println!("{} round trip preserved tables, dependent views, native DDL, indexes and query results.", kind.label());
            Ok(())
        })();
        let cleanup_limited_account = if limited_account_created {
            execute(&mut admin, &format!("DROP USER `{limited_account}`@`%`")).map(|_| ())
        } else { Ok(()) };
        let cleanup_account = if grant_account_created {
            execute(&mut admin, &format!("DROP USER `{grant_account}`@`localhost`")).map(|_| ())
        } else { Ok(()) };
        execute(&mut admin, &format!("DROP DATABASE `{database}`"))
            .unwrap_or_else(|error| panic!("Could not remove temporary database {database}: {error}"));
        execute(&mut admin, &format!("DROP DATABASE `{dependency_database}`"))
            .unwrap_or_else(|error| panic!("Could not remove temporary database {dependency_database}: {error}"));
        admin.close();
        println!("Dropped temporary {} database {database}.", kind.label());
        cleanup_account.unwrap_or_else(|error| panic!("Could not remove temporary locked account {grant_account}: {error}"));
        cleanup_limited_account.unwrap_or_else(|error| panic!("Could not remove temporary restricted account {limited_account}: {error}"));
        result.unwrap_or_else(|error| panic!("{} live round trip: {error}", kind.label()));
    }
}

#[test]
fn address_cache_uses_last_successful_ip_only_when_resolution_fails() {
    use er_diagrams::test_support::dbms::address_cache;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("addresses.json");
    let host = "missing-host.invalid";
    let missing = address_cache::resolve_for_test(&path, host, 3306).unwrap_err();
    assert!(missing.contains("No previously successful address"));
    let ip = "127.0.0.1".parse().unwrap();
    address_cache::remember_at(&path, host, 3306, ip).unwrap();
    assert_eq!(
        address_cache::get_at(&path, "MISSING-HOST.INVALID", 3306).unwrap(),
        Some(ip)
    );
    assert_eq!(address_cache::get_at(&path, host, 3307).unwrap(), None);
    let (addresses, cached) = address_cache::resolve_for_test(&path, host, 3306).unwrap();
    assert_eq!(addresses, vec![ip]);
    assert!(cached);
    address_cache::remember_at(&path, "localhost", 3306, "192.0.2.1".parse().unwrap()).unwrap();
    let (addresses, cached) = address_cache::resolve_for_test(&path, "localhost", 3306).unwrap();
    assert!(!cached);
    assert!(!addresses.contains(&"192.0.2.1".parse().unwrap()));
    assert!(
        address_cache::failed(host, 3306, true, "connection refused")
            .contains("last successful IP address also failed")
    );
}
#[test]
fn mysql_family_registry_and_source_round_trip() {
    let registry = dbms::Registry::builtin();
    for dbms in [Dbms::MySql, Dbms::MariaDb] {
        let system = registry.get(dbms);
        assert_eq!(system.dbms(), dbms);
        assert_eq!(system.quote_identifier("a`b"), "`a``b`");
        let mut profile = Profile::default();
        profile.dbms = dbms;
        profile.database = "example".into();
        profile.host = "host".into();
        profile.port = "3306".into();
        profile.ssl_mode = PgSslMode::Require;
        let source = DatabaseSource::from_profile(&profile);
        assert_eq!(source.dbms(), dbms);
        let restored = source.connection_profile().unwrap();
        assert_eq!(restored.dbms, dbms);
        assert_eq!(restored.database, "example");
        assert_eq!(restored.ssl_mode, PgSslMode::Require);
    }
}
#[test]
fn mysql_native_types_do_not_accept_clauses() {
    let mut column = er_diagrams::test_support::diagram::Column {
        id: 1,
        name: "value".into(),
        data_type: String::new(),
        length: None,
        primary_key: false,
        nullable: true,
    };
    for name in [
        "int unsigned",
        "varchar(30)",
        "enum('M','F')",
        "decimal(10,2)",
    ] {
        column.data_type = name.into();
        assert!(
            dbms::mysql::MySql.type_declaration(&column).is_ok(),
            "{name}"
        );
    }
    for name in ["int; DROP TABLE t", "int NOT NULL", "int /* comment */"] {
        column.data_type = name.into();
        assert!(
            dbms::mysql::MySql.type_declaration(&column).is_err(),
            "{name}"
        );
    }
}
#[test]
#[ignore = "requires the sample servers and MYSQL_TEST_PASSWORD and MARIADB_TEST_PASSWORD"]
fn live_import_and_query_sample_databases() {
    let host = std::env::var("MYSQL_TEST_HOST").unwrap_or_else(|_| "127.0.0.1".into());
    for (dbms, port_var, default_port, database, password, expected_tables, expected_views) in [
        (
            Dbms::MySql,
            "MYSQL_TEST_PORT",
            "3306",
            "sakila",
            "MYSQL_TEST_PASSWORD",
            16,
            7,
        ),
        (
            Dbms::MariaDb,
            "MARIADB_TEST_PORT",
            "3307",
            "employees",
            "MARIADB_TEST_PASSWORD",
            6,
            2,
        ),
    ] {
        let mut profile = Profile::default();
        profile.dbms = dbms;
        profile.host = host.clone();
        profile.port = std::env::var(port_var).unwrap_or_else(|_| default_port.into());
        profile.database = database.into();
        profile.username = "root".into();
        profile.password = std::env::var(password).expect("missing test password");
        profile.ssl_mode = PgSslMode::Require;
        profile.trust_server_certificate = true;
        let system = dbms::Registry::builtin();
        let mut discovery_profile = profile.clone();
        discovery_profile.database.clear();
        let databases = system
            .get(dbms)
            .list_databases(&discovery_profile)
            .expect("database discovery");
        assert!(databases.iter().any(|name| name == database));
        discovery_profile.database = "nonexistent_discovery_database".into();
        let databases = system
            .get(dbms)
            .list_databases(&discovery_profile)
            .expect("discovery ignores selected database");
        assert!(databases.iter().any(|name| name == database));
        let preview = dbms::mysql::import::import(&profile, dbms).expect("import");
        assert_eq!(preview.tables.len(), expected_tables);
        assert_eq!(preview.views.len(), expected_views);
        assert!(!preview.links.is_empty());
        assert!(
            preview
                .table_definitions
                .iter()
                .all(|d| d.definition.is_some())
        );
        assert!(
            preview
                .table_definitions
                .iter()
                .any(|d| !d.indexes.is_empty())
        );
        assert!(preview.views.iter().all(|view| {
            view.definition
                .as_deref()
                .is_some_and(|sql| sql.contains("VIEW"))
        }));
        preview.plan().expect("import plan");
        let mut schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview)
            .expect("physical schema");
        let invalid = schema
            .tables
            .iter()
            .flat_map(|table| {
                table.columns.iter().filter_map(|column| {
                    system
                        .get(dbms)
                        .type_declaration(column)
                        .err()
                        .map(|error| {
                            format!(
                                "{}.{} {}: {error}",
                                table.name, column.name, column.data_type
                            )
                        })
                })
            })
            .collect::<Vec<_>>();
        assert!(invalid.is_empty(), "Invalid imported types: {invalid:?}");
        let selected = schema.tables[0].id;
        let sql = system
            .get(dbms)
            .script_tables(&schema, Some(selected), IdentifierQuoting::WhenNeeded)
            .expect("script imported table");
        assert_eq!(sql.matches("CREATE TABLE").count(), 1);
        schema.tables[0].columns[0].name.push_str("_changed");
        assert!(
            system
                .get(dbms)
                .script_tables(&schema, Some(selected), IdentifierQuoting::WhenNeeded)
                .is_err()
        );
        let mut backend = dbms::mysql::query::MySqlBackend::new(profile, dbms);
        backend.connect().expect("query connection");
        let result = backend.execute("SELECT 1 AS one; SELECT 2 AS two");
        assert!(!result.failed, "{}", result.message);
        assert_eq!(result.sets.len(), 2);
        assert_eq!(result.sets[0].rows[0][0], "1");
        assert_eq!(result.sets[1].rows[0][0], "2");
        let empty = backend.execute("SELECT 1 AS one WHERE 1=0; SELECT 2 AS two");
        assert!(!empty.failed, "{}", empty.message);
        assert_eq!(empty.sets.len(), 2);
        assert!(empty.sets[0].rows.is_empty());
        assert_eq!(empty.sets[1].rows[0][0], "2");
    }
}
