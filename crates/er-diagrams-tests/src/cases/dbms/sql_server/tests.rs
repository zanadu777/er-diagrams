use super::*;

#[test]
fn sql_server_view_settings_survive_persistence_and_guard_identity_edits() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::{Dbms, Schema, SqlServerView},
    };
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let mut view = view_from_catalog("a.b", "view]name", Some(
        "CREATE VIEW [a.b].[view]]name] AS SELECT 1 AS id".into()));
    view.sql_server = Some(SqlServerView {
        original_identity: view.identity(), ansi_nulls: false, quoted_identifier: false,
    });
    schema.views.push(view);
    let generate = |schema: &Schema| object_script::generate(schema, crate::system(Dbms::SqlServer),
        &ObjectScript::Views, IdentifierQuoting::WhenNeeded);
    let saved: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    assert!(schema == saved);
    let sql = generate(&saved).unwrap();
    assert!(sql.contains("SET ANSI_NULLS OFF;") && sql.contains("SET QUOTED_IDENTIFIER OFF;"), "{sql}");
    assert!(sql.contains("EXEC(N'SET ANSI_NULLS OFF;") && sql.contains("EXEC(N''CREATE VIEW"), "{sql}");
    let before = schema.definition_key(true);
    schema.views[0].sql_server.as_mut().unwrap().quoted_identifier = true;
    assert_ne!(before, schema.definition_key(true));
    assert!(generate(&schema).unwrap().contains("SET QUOTED_IDENTIFIER ON;"));
    schema.views[0].schema_name = Some("other".into());
    schema.views[0].definition = Some("CREATE VIEW other.[view]]name] AS SELECT 1 AS id".into());
    assert!(generate(&schema).unwrap_err().contains("changed identity"));
}

#[test]
#[ignore = "creates and drops an isolated database using a saved SQL Server connection"]
fn sql_server_saved_server_view_round_trip() {
    use er_diagrams::test_support::{
        ddl::{identifier_quoting::IdentifierQuoting, object_script::{self, ObjectScript}},
        diagram::models::Dbms,
        editor::explorer::physical_schema,
        vault::Vault,
    };
    let path = std::env::var_os("ER_DIAGRAMS_TEST_VAULT")
        .expect("set ER_DIAGRAMS_TEST_VAULT to the auto-unlock-enabled vault path");
    let vault = Vault::unlock(std::path::Path::new(&path), None).expect("unlock saved connections");
    let name = std::env::var("ER_DIAGRAMS_TEST_SQL_SERVER_PROFILE").ok();
    let profiles: Vec<_> = vault.profiles.iter()
        .filter(|profile| profile.dbms == Dbms::SqlServer)
        .filter(|profile| name.as_ref().is_none_or(|name| profile.name == *name))
        .collect();
    assert_eq!(profiles.len(), 1, "select exactly one saved SQL Server connection using ER_DIAGRAMS_TEST_SQL_SERVER_PROFILE; saved names: {:?}",
        profiles.iter().map(|profile| &profile.name).collect::<Vec<_>>());
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        let mut profile = profiles[0].clone();
        profile.database = "master".into();
        let mut admin = connect(&profile).await.expect("connect to saved SQL Server");
        let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
        let database = format!("er_sql_view_test_{}_{unique}", std::process::id());
        admin.simple_query(format!("CREATE DATABASE [{database}] COLLATE Latin1_General_100_CI_AS")).await
            .expect("create isolated SQL Server test database").into_results().await.unwrap();
        println!("Created temporary SQL Server database {database}.");
        profile.database = database.clone();
        let result: Result<(), String> = async {
            let mut client = connect(&profile).await?;
            for sql in [
                "CREATE SCHEMA [odd.schema]",
                "CREATE SCHEMA [odd]",
                "CREATE SCHEMA [quote]]schema]",
                "CREATE TABLE [odd.schema].[source.table] ([id] int NOT NULL PRIMARY KEY, [text.value] nvarchar(50) NULL, [doubled] AS ([id] * 2) PERSISTED, CONSTRAINT [check.id] CHECK ([id] > 0))",
                "CREATE TABLE [odd].[schema.source.table] ([id] int NOT NULL PRIMARY KEY, [parent.id] int NOT NULL, [status] int NOT NULL CONSTRAINT [default.status] DEFAULT (3), CONSTRAINT [fk.parent] FOREIGN KEY ([parent.id]) REFERENCES [odd.schema].[source.table] ([id]))",
                "CREATE INDEX [index.parent] ON [odd].[schema.source.table] ([parent.id]) INCLUDE ([status])",
                "INSERT INTO [odd.schema].[source.table] ([id], [text.value]) VALUES (7, N'it''s working')",
                "INSERT INTO [odd].[schema.source.table] ([id], [parent.id]) VALUES (1, 7)",
                "CREATE VIEW [odd.schema].[item] AS SELECT id, [text.value] FROM [odd.schema].[source.table]",
                "CREATE VIEW [odd].[schema.item] AS SELECT 9 AS id",
                "CREATE VIEW [odd.schema].[nested] AS SELECT id, [text.value] FROM [odd.schema].[item]",
                "CREATE VIEW [quote]]schema].[view]]name] AS SELECT N'it''s quoted' AS [text.value]",
                "EXEC(N'SET ANSI_NULLS OFF; SET QUOTED_IDENTIFIER OFF; EXEC(N''CREATE VIEW [odd.schema].[legacy.settings] AS SELECT \"double quoted text\" AS [text.value]'');')",
            ] {
                client.simple_query(sql).await.map_err(|error| format!("create SQL Server fixture: {error}"))?
                    .into_results().await.map_err(|error| error.to_string())?;
            }
            let (_, preview) = read_schema(&profile, None).await?;
            if preview.database_properties.as_ref().and_then(|properties| properties.get("collation")).map(String::as_str)
                != Some("Latin1_General_100_CI_AS")
            {
                return Err("SQL Server database collation was not captured".into());
            }
            if preview.tables.len() != 2 || preview.views.len() != 5 || preview.links.len() != 1 {
                return Err("SQL Server fixture import returned incorrect object counts".into());
            }
            let legacy = preview.views.iter().find(|view| view.name == "legacy.settings")
                .and_then(|view| view.sql_server.as_ref()).ok_or("missing SQL Server view settings")?;
            if legacy.quoted_identifier {
                return Err("fixture did not capture QUOTED_IDENTIFIER OFF".into());
            }
            let mut catalog_profile = profile.clone();
            catalog_profile.database = "master".into();
            let (canonical, catalog_preview) = read_schema(&catalog_profile, Some(&database)).await?;
            if canonical != database || catalog_preview.database_properties != preview.database_properties
                || catalog_preview.views.len() != preview.views.len()
                || !preview.views.iter().all(|view| catalog_preview.views.iter()
                    .any(|other| other.identity() == view.identity() && other.sql_server == view.sql_server))
            {
                return Err("cross-database catalog import changed SQL Server view identities".into());
            }
            let schema = physical_schema(&preview)?;
            let saved = serde_json::to_string(&schema).map_err(|error| error.to_string())?;
            let restored = serde_json::from_str(&saved).map_err(|error| error.to_string())?;
            let script = object_script::generate(&restored, crate::system(Dbms::SqlServer), &ObjectScript::Views, IdentifierQuoting::WhenNeeded)?;
            let table_script = er_diagrams::test_support::ddl::script_tables(&restored, crate::system(Dbms::SqlServer), IdentifierQuoting::WhenNeeded)?;
            client.simple_query(
                "DROP VIEW [odd.schema].[nested]; DROP VIEW [odd.schema].[item]; \
                 DROP VIEW [odd].[schema.item]; DROP VIEW [quote]]schema].[view]]name]; \
                 DROP VIEW [odd.schema].[legacy.settings]"
            ).await.map_err(|error| error.to_string())?.into_results().await.map_err(|error| error.to_string())?;
            client.simple_query(
                "DROP TABLE [odd].[schema.source.table]; DROP TABLE [odd.schema].[source.table]"
            ).await.map_err(|error| error.to_string())?.into_results().await.map_err(|error| error.to_string())?;
            client.simple_query(&table_script).await.map_err(|error| format!("execute generated table script: {error}"))?
                .into_results().await.map_err(|error| error.to_string())?;
            client.simple_query(
                "INSERT INTO [odd.schema].[source.table] ([id], [text.value]) VALUES (7, N'it''s working'); \
                 INSERT INTO [odd].[schema.source.table] ([id], [parent.id]) VALUES (1, 7)"
            ).await.map_err(|error| format!("insert into recreated tables: {error}"))?
                .into_results().await.map_err(|error| error.to_string())?;
            client.simple_query("SET ANSI_NULLS ON; SET QUOTED_IDENTIFIER ON").await
                .map_err(|error| error.to_string())?.into_results().await.map_err(|error| error.to_string())?;
            client.simple_query(&script).await.map_err(|error| format!("execute generated view script: {error}"))?
                .into_results().await.map_err(|error| error.to_string())?;
            let options = client.simple_query("SELECT CONVERT(int, SESSIONPROPERTY('ANSI_NULLS')), CONVERT(int, SESSIONPROPERTY('QUOTED_IDENTIFIER'))").await
                .map_err(|error| error.to_string())?.into_row().await.map_err(|error| error.to_string())?.ok_or("missing session settings")?;
            if options.get::<i32, _>(0) != Some(1) || options.get::<i32, _>(1) != Some(1) {
                return Err("view scripting changed the caller's session settings".into());
            }
            let (_, replayed) = read_schema(&profile, None).await?;
            if replayed.views.len() != preview.views.len() {
                return Err("view count changed during SQL Server replay".into());
            }
            if replayed.tables.len() != preview.tables.len() || replayed.links.len() != 1
                || !preview.tables.iter().all(|table| replayed.tables.iter()
                    .any(|other| other.schema_name == table.schema_name && other.name == table.name))
            {
                return Err("table identities or foreign keys changed during SQL Server replay".into());
            }
            for original in &preview.table_definitions {
                let recreated = replayed.table_definitions.iter().find(|table|
                    table.original_schema == original.original_schema && table.original_name == original.original_name)
                    .ok_or("recreated table metadata not found")?;
                if original.columns != recreated.columns || original.checks != recreated.checks
                    || original.foreign_keys.len() != recreated.foreign_keys.len()
                    || !original.foreign_keys.values().all(|key| recreated.foreign_keys.values().any(|other| other == key))
                {
                    return Err(format!("column settings or constraints changed for {}: before {}; after {}",
                        original.original_name,
                        serde_json::json!([original.columns, original.checks, original.foreign_keys]),
                        serde_json::json!([recreated.columns, recreated.checks, recreated.foreign_keys])));
                }
                for index in original.indexes.iter().filter(|index| !index.primary) {
                    if !recreated.indexes.contains(index) {
                        return Err(format!("index settings changed during replay: {}", index.name));
                    }
                }
            }
            let row = client.simple_query(
                "SELECT p.[doubled], c.[status] FROM [odd.schema].[source.table] p \
                 JOIN [odd].[schema.source.table] c ON c.[parent.id] = p.[id]"
            ).await.map_err(|error| error.to_string())?.into_row().await.map_err(|error| error.to_string())?
                .ok_or("recreated table join returned no rows")?;
            if row.get::<i32, _>(0) != Some(14) || row.get::<i32, _>(1) != Some(3) {
                return Err("computed column or default changed during SQL Server replay".into());
            }
            for original in &preview.views {
                if !replayed.views.iter().any(|view| view.identity() == original.identity() && view.sql_server == original.sql_server) {
                    return Err(format!("view identity lost during replay: {}", original.qualified_name()));
                }
            }
            let row = client.simple_query("SELECT id, [text.value] FROM [odd.schema].[nested]").await
                .map_err(|error| error.to_string())?.into_row().await.map_err(|error| error.to_string())?
                .ok_or("replayed nested view returned no rows")?;
            if row.get::<i32, _>(0) != Some(7) || row.get::<&str, _>(1) != Some("it's working") {
                return Err("replayed nested view returned different data".into());
            }
            let legacy_row = client.simple_query("SELECT [text.value] FROM [odd.schema].[legacy.settings]").await
                .map_err(|error| error.to_string())?.into_row().await.map_err(|error| error.to_string())?.ok_or("legacy view returned no rows")?;
            if legacy_row.get::<&str, _>(0) != Some("double quoted text") {
                return Err("QUOTED_IDENTIFIER OFF view changed string semantics".into());
            }
            let mut failing = physical_schema(&preview)?;
            failing.views.retain(|view| view.name == "legacy.settings");
            failing.views[0].definition = Some(
                "CREATE VIEW [odd.schema].[legacy.settings] AS SELECT * FROM [odd.schema].[missing.table]".into());
            let failing_script = object_script::generate(&failing, crate::system(Dbms::SqlServer),
                &ObjectScript::Views, IdentifierQuoting::WhenNeeded)?;
            client.simple_query("DROP VIEW [odd.schema].[legacy.settings]").await
                .map_err(|error| error.to_string())?.into_results().await.map_err(|error| error.to_string())?;
            let failed = match client.simple_query(&failing_script).await {
                Err(_) => true,
                Ok(stream) => stream.into_results().await.is_err(),
            };
            if !failed {
                return Err("view creation unexpectedly accepted a nonexistent source table".into());
            }
            let options = client.simple_query("SELECT CONVERT(int, SESSIONPROPERTY('ANSI_NULLS')), CONVERT(int, SESSIONPROPERTY('QUOTED_IDENTIFIER'))").await
                .map_err(|error| error.to_string())?.into_row().await.map_err(|error| error.to_string())?.ok_or("missing session settings after failure")?;
            if options.get::<i32, _>(0) != Some(1) || options.get::<i32, _>(1) != Some(1) {
                return Err("failed view creation changed the caller's session settings".into());
            }
            println!("SQL Server round trip preserved two tables, five views, module settings, constraints, indexes and query results.");
            drop(client);
            Ok(())
        }.await;
        admin.simple_query(format!("DROP DATABASE [{database}]")).await
            .unwrap_or_else(|error| panic!("Could not remove temporary database {database}: {error}"))
            .into_results().await.expect("finish dropping SQL Server test database");
        println!("Dropped temporary SQL Server database {database}.");
        result.expect("live SQL Server view round trip");
    });
}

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
            postgres_materialized: None, sql_server: None,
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
            postgres_materialized: None, sql_server: None,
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
    let preview = ImportPreview { database_properties: None,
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
        ("rowversion", 8, 0, 0, ("ROWVERSION", None)),
        ("timestamp", 8, 0, 0, ("ROWVERSION", None)),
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
