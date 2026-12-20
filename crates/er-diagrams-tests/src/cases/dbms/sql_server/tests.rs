use super::*;

#[test]
fn catalog_views_preserve_identities_and_script_dependencies_safely() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::{Dbms, Schema},
    };
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.views = vec![
        view_from_catalog("odd.schema", "nested", Some(
            "ALTER VIEW [odd.schema].nested AS SELECT * FROM [odd.schema].item".into()
        )),
        view_from_catalog("odd", "schema.item", Some(
            "CREATE VIEW odd.[schema.item] AS SELECT 2 AS id".into()
        )),
        view_from_catalog("odd.schema", "item", Some(
            "CREATE VIEW [odd.schema].item AS SELECT 1 AS id".into()
        )),
        view_from_catalog("quote]schema", "view]name", Some(
            "CREATE VIEW [quote]]schema].[view]]name] AS SELECT 3 AS id".into()
        )),
    ];
    let saved = serde_json::to_string(&schema).unwrap();
    let restored: Schema = serde_json::from_str(&saved).unwrap();
    assert!(schema == restored);
    let system = crate::system(Dbms::SqlServer);
    for (quoting, first, second, nested, escaped) in [
        (IdentifierQuoting::WhenNeeded, "[odd.schema].item", "odd.[schema.item]", "[odd.schema].nested", "[quote]]schema].[view]]name]"),
        (IdentifierQuoting::Always, "[odd.schema].[item]", "[odd].[schema.item]", "[odd.schema].[nested]", "[quote]]schema].[view]]name]"),
    ] {
        let script = object_script::generate(&schema, system, &ObjectScript::Views, quoting).unwrap();
        let first = format!("CREATE VIEW {first} AS");
        let second = format!("CREATE VIEW {second} AS");
        let nested = format!("CREATE VIEW {nested} AS");
        assert!(script.contains(&second), "{script}");
        assert!(script.contains(&format!("CREATE VIEW {escaped} AS")), "{script}");
        assert!(script.find(&first).unwrap() < script.find(&nested).unwrap(), "{script}");
    }
    let script = er_diagrams::test_support::ddl::script_tables(&schema, system, IdentifierQuoting::WhenNeeded);
    assert!(script.is_ok(), "{:?}", script.err());
    schema.views[0].definition = Some("CREATE VIEW odd.[schema.item] AS SELECT 1 AS id".into());
    assert!(object_script::generate(&schema, system, &ObjectScript::Views, IdentifierQuoting::WhenNeeded)
        .unwrap_err().contains("different view"));
    schema.views[0].definition = Some("CREATE VIEW [odd.schema].nested AS SELECT * FROM [odd.schema].nested".into());
    assert!(object_script::generate(&schema, system, &ObjectScript::Views, IdentifierQuoting::WhenNeeded)
        .unwrap_err().contains("circular"));
    schema.views[0].definition = Some("CREATE VIEW [odd.schema].nested AS SELECT * FROM OtherDb.odd.[schema.item]".into());
    assert!(object_script::generate(&schema, system, &ObjectScript::Views, IdentifierQuoting::WhenNeeded)
        .unwrap_err().contains("another database"));
    schema.views[0].definition = Some(
        "CREATE VIEW [odd.schema].nested AS WITH item AS (SELECT * FROM item) SELECT * FROM item".into(),
    );
    assert!(object_script::generate(&schema, system, &ObjectScript::Views, IdentifierQuoting::WhenNeeded)
        .unwrap_err().contains("shadows a modeled view"));
    schema.views[0].definition = None;
    assert!(object_script::generate(&schema, system, &ObjectScript::Views, IdentifierQuoting::WhenNeeded)
        .unwrap_err().contains("inaccessible"));
}

#[test]
fn sql_server_unqualified_dotted_view_is_not_a_qualified_identity() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::{DatabaseView, Dbms, Schema},
    };
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.views = vec![
        DatabaseView {
            schema_name: None, name: "dbo.item".into(),
            definition: Some("CREATE VIEW [dbo.item] AS SELECT 1 AS id".into()),
            postgres_materialized: None,
            triggers: vec![],
        },
        view_from_catalog("dbo", "item", Some("CREATE VIEW dbo.item AS SELECT 2 AS id".into())),
    ];
    let system = crate::system(Dbms::SqlServer);
    let script = object_script::generate(&schema, system, &ObjectScript::Views, IdentifierQuoting::WhenNeeded).unwrap();
    assert!(script.contains("CREATE VIEW [dbo.item] AS"), "{script}");
    assert!(script.contains("CREATE VIEW dbo.item AS"), "{script}");
    schema.views[0].definition = Some("CREATE VIEW dbo.item AS SELECT 1 AS id".into());
    assert!(object_script::generate(&schema, system, &ObjectScript::Views, IdentifierQuoting::WhenNeeded)
        .unwrap_err().contains("different view"));
}

#[test]
fn sql_server_unqualified_views_do_not_assume_dbo_when_ordering() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::{DatabaseView, Dbms, Schema},
    };
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    schema.views = vec![
        view_from_catalog("sales", "dependent", Some("CREATE VIEW sales.dependent AS SELECT * FROM sales.base".into())),
        DatabaseView {
            schema_name: None, name: "base".into(),
            definition: Some("CREATE VIEW base AS SELECT 1 AS id".into()),
            postgres_materialized: None,
            triggers: vec![],
        },
    ];
    let system = crate::system(Dbms::SqlServer);
    let script = object_script::generate(&schema, system, &ObjectScript::Views, IdentifierQuoting::WhenNeeded).unwrap();
    assert!(script.find("CREATE VIEW base").unwrap() < script.find("CREATE VIEW sales.dependent").unwrap(), "{script}");
    schema.views.push(view_from_catalog("sales", "base", Some("CREATE VIEW sales.base AS SELECT 1 AS id".into())));
    assert!(object_script::generate(&schema, system, &ObjectScript::Views, IdentifierQuoting::WhenNeeded)
        .unwrap_err().contains("default schema"));
}

#[test]
fn catalog_table_identity_survives_preview_snapshot_and_scripting() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, metadata::{TableDefinition, TriggerDefinition}, object_script::{self, ObjectScript}},
        diagram::models::Dbms,
        import::{ImportPreview, csv::InferredColumn, json::JsonColumn, layout::Layout, plan::InferredLink},
    };
    let mut tables = vec![
        table_from_catalog("odd.schema".into(), "item".into()),
        table_from_catalog("odd".into(), "schema.item".into()),
    ];
    for table in &mut tables {
        table.columns.push(InferredColumn {
            name: "id".into(),
            data_type: "INTEGER".into(),
            length: None,
            nullable: false,
            primary_key: true,
            json: JsonColumn::default(),
        });
    }
    let native_types = vec![vec!["int".into()], vec!["int".into()]];
    let mut table_definitions = vec![TableDefinition::default(); 2];
    for (index, definition) in table_definitions.iter_mut().enumerate() {
        record_table_snapshot(definition, &tables[index], &native_types[index]).unwrap();
    }
    assert!(record_table_snapshot(&mut TableDefinition::default(), &tables[0], &[]).is_err());
    table_definitions[1].triggers.push(TriggerDefinition {
        schema: "odd".into(),
        name: "trg".into(),
        sql: Some("CREATE TRIGGER odd.trg ON odd.[schema.item] AFTER INSERT AS SELECT 1".into()),
        ..Default::default()
    });
    let preview = ImportPreview {
        case_sensitive_names: false,
        warnings: vec![], views: vec![], sequences: vec![], synonyms: vec![],
        catalog: Default::default(), procedures: vec![], functions: vec![],
        table_definitions, native_types, tables, selected: vec![true, true],
        links: vec![InferredLink {
            child: 1, foreign_key: 0, parent: 0, primary_key: 0,
            foreign_key_group: None,
        }],
        layout: Layout::default(),
    };
    let mut schema = er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    assert_eq!(schema.tables[0].schema_name.as_deref(), Some("odd.schema"));
    assert_eq!(schema.tables[0].name, "item");
    assert_eq!(schema.tables[1].schema_name.as_deref(), Some("odd"));
    assert_eq!(schema.tables[1].name, "schema.item");
    assert_eq!(schema.relationships[0].from_table, schema.tables[1].id);
    assert_eq!(schema.relationships[0].to_table, schema.tables[0].id);
    let saved = serde_json::to_string(&schema).unwrap();
    let restored = serde_json::from_str(&saved).unwrap();
    assert!(schema == restored);
    let system = crate::system(Dbms::SqlServer);
    let script = er_diagrams::test_support::ddl::script_tables(&schema, system, IdentifierQuoting::WhenNeeded).unwrap();
    assert!(script.contains("CREATE TABLE [odd.schema].item"), "{script}");
    assert!(script.contains("CREATE TABLE odd.[schema.item]"), "{script}");
    assert!(script.contains("REFERENCES [odd.schema].item"), "{script}");
    let trigger = ObjectScript::Trigger(schema.tables[1].id, "odd.trg".into());
    object_script::generate(&schema, system, &trigger, IdentifierQuoting::WhenNeeded).unwrap();
    schema.tables[1].schema_name = Some("changed".into());
    let error = object_script::generate(&schema, system, &trigger, IdentifierQuoting::WhenNeeded).unwrap_err();
    assert!(error.contains("renamed table"), "{error}");
}

#[test]
fn cross_database_catalog_names_are_escaped() {
    assert_eq!(database_catalog_prefix("odd]name"), "[odd]]name].");
}

#[test]
fn foreign_key_catalog_ordinals_are_preserved_and_validated() {
    let part = foreign_key_part(42, 2, 3).unwrap();
    assert_eq!(
        (part.group.as_str(), part.ordinal, part.count),
        ("42", 1, 3)
    );
    for (ordinal, count) in [(0, 1), (-1, 1), (2, 1), (1, 0), (i32::MIN, 1)] {
        assert!(foreign_key_part(42, ordinal, count).is_err());
    }
}

#[test]
fn physical_types_preserve_database_lengths_precision_and_scale() {
    assert_eq!(native_type("nvarchar", 80, 0, 0), "nvarchar(40)");
    assert_eq!(native_type("varchar", -1, 0, 0), "varchar(max)");
    assert_eq!(native_type("varbinary", 64, 0, 0), "varbinary(64)");
    assert_eq!(native_type("decimal", 0, 18, 4), "decimal(18,4)");
    assert_eq!(native_type("datetime2", 0, 0, 7), "datetime2(7)");
    assert_eq!(native_type("int", 4, 10, 0), "int");
}

#[test]
fn tls_validation_is_default_and_bypass_is_explicit() {
    let mut profile = Profile::default();
    let mut config = Config::new();
    configure_tls(&mut config, &profile);
    assert!(format!("{config:?}").contains("trust: Default"));
    assert!(format!("{config:?}").contains("encryption: Required"));

    profile.ca_file = "private-ca.pem".into();
    let mut config = Config::new();
    configure_tls(&mut config, &profile);
    assert!(format!("{config:?}").contains("CaCertificateLocation"));

    profile.trust_server_certificate = true;
    let mut config = Config::new();
    configure_tls(&mut config, &profile);
    assert!(format!("{config:?}").contains("trust: TrustAll"));
    assert!(format!("{config:?}").contains("encryption: Required"));

    profile.trust_server_certificate = false;
    let mut config = Config::new();
    configure_tls(&mut config, &profile);
    assert!(format!("{config:?}").contains("CaCertificateLocation"));
}

#[test]
fn maps_declared_character_and_binary_lengths() {
    assert_eq!(
        logical_type("nvarchar", 100, 0, 0),
        ("TEXT".into(), Some(50))
    );
    assert_eq!(logical_type("varchar", -1, 0, 0), ("TEXT".into(), None));
    assert_eq!(
        logical_type("varbinary", 64, 0, 0),
        ("BINARY".into(), Some(64))
    );
    assert_eq!(
        logical_type("decimal", 9, 18, 2),
        ("DECIMAL(18,2)".into(), None)
    );
    assert_eq!(
        logical_type("custom_type", 20, 0, 0),
        ("custom_type".into(), None)
    );
}

#[test]
fn logical_mapping_uses_database_independent_type_names() {
    for (native, bytes, precision, scale, expected) in [
        ("nvarchar", 100, 0, 0, ("TEXT", Some(50))),
        ("numeric", 9, 18, 2, ("DECIMAL(18,2)", None)),
        ("money", 8, 19, 4, ("DECIMAL(19,4)", None)),
        ("smallmoney", 4, 10, 4, ("DECIMAL(10,4)", None)),
        ("rowversion", 8, 0, 0, ("BINARY", Some(8))),
        ("image", 16, 0, 0, ("BINARY", None)),
    ] {
        let (name, length) = logical_type(native, bytes, precision, scale);
        assert_eq!((name.as_str(), length), expected);
        er_diagrams::test_support::logical_types::validate_definition(&name, length).unwrap();
    }
}

#[test]
fn rejects_incomplete_connection_without_network_access() {
    let mut profile = Profile::default();
    assert!(import(&profile).is_err());
    profile.host = "localhost".into();
    profile.database = "test".into();
    profile.port = "invalid".into();
    assert!(import(&profile).is_err());
    profile.port = "1433".into();
    profile.windows_auth = false;
    assert!(import(&profile).is_err());
}

#[test]
fn connection_errors_identify_the_endpoint_without_credentials() {
    let mut profile = Profile::default();
    profile.host = "Laurelin".into();
    profile.database = "AdventureWorks2025".into();
    profile.username = "private_user".into();
    profile.password = "private_password".into();
    let lookup = connection_error(&profile, &std::io::Error::from_raw_os_error(11001));
    assert!(lookup.contains("Laurelin"));
    assert!(lookup.contains("AdventureWorks2025"));
    assert!(lookup.contains("Changing credentials will not fix"));
    let refused = connection_error(
        &profile,
        &std::io::Error::from(std::io::ErrorKind::ConnectionRefused),
    );
    assert!(refused.contains("Laurelin:1433 / AdventureWorks2025"));
    for error in [lookup, refused] {
        assert!(!error.contains("private_user"));
        assert!(!error.contains("private_password"));
    }
}

#[test]
fn reports_a_connection_that_drops_during_login() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        drop(socket);
    });
    let mut profile = Profile::default();
    profile.host = "127.0.0.1".into();
    profile.port = port.to_string();
    profile.database = "test".into();
    profile.windows_auth = false;
    profile.username = "user".into();
    profile.password = "password".into();
    let error = import(&profile).err().unwrap();
    assert!(error.contains("SQL Server login failed"), "{error}");
    assert!(!error.contains("password"));
    server.join().unwrap();
}
