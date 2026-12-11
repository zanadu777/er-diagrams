use super::*;

#[test]
fn cycle_groups_separate_linked_cycles_and_exclude_their_dependents() {
    let mut diagram = Diagram::new();
    let ids: Vec<_> = (0..8).map(|_| diagram.add_table()).collect();
    for (index, table) in diagram.tables.iter_mut().enumerate() {
        table.name = format!("Table{index}");
    }
    for (child, parent) in [
        (0, 1),
        (1, 0),
        (2, 1),
        (3, 2),
        (3, 4),
        (4, 3),
        (5, 4),
        (6, 6),
        (6, 5),
    ] {
        diagram.link_tables(ids[child], ids[parent]).unwrap();
    }
    let mut schema = Schema {
        tables: diagram.tables,
        relationships: diagram.relationships,
        procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    };
    let (islands, disconnected) = schema.decomposition();
    assert_eq!(islands.len(), 1);
    assert_eq!(disconnected, vec![ids[7]]);
    assert_eq!(
        schema.cycle_groups(&islands[0]),
        (
            vec![ids[0..2].to_vec(), ids[3..5].to_vec(), vec![ids[6]]],
            vec![ids[2], ids[5]],
        )
    );
    assert_eq!(
        schema.cycle_groups(&ids[..2]),
        (vec![ids[..2].to_vec()], vec![])
    );
    schema.relationships.clear();
    assert_eq!(schema.cycle_groups(&ids), (vec![], ids));
    assert_eq!(schema.cycle_groups(&[]), (vec![], vec![]));
}

#[test]
fn decomposition_uses_whole_schema_and_keeps_model_names_independent() {
    let mut diagram = Diagram::new();
    let ids: Vec<_> = (0..6).map(|_| diagram.add_table()).collect();
    for (index, table) in diagram.tables.iter_mut().enumerate() {
        table.name = format!("Table{index}");
    }
    diagram.link_tables(ids[1], ids[0]).unwrap();
    diagram.link_tables(ids[2], ids[1]).unwrap();
    diagram.link_tables(ids[0], ids[2]).unwrap();
    diagram.link_tables(ids[4], ids[3]).unwrap();
    let mut logical = Schema {
        tables: diagram.tables,
        relationships: diagram.relationships,
        procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    };
    let mut first = ids[..3].to_vec();
    first.sort_unstable();
    let (islands, disconnected) = logical.decomposition();
    assert_eq!(islands, vec![first.clone(), ids[3..5].to_vec()]);
    assert_eq!(disconnected, vec![ids[5]]);
    let mut physical = logical.clone();
    physical.relationships.clear();
    assert_eq!(physical.decomposition(), (vec![], ids.clone()));
    logical.island_names.push(IslandName {
        tables: first.clone(),
        name: "Sales".into(),
    });
    assert_eq!(physical.island_name(&first, 0), "Island 1");
    let restored: Schema = serde_json::from_str(&serde_json::to_string(&logical).unwrap()).unwrap();
    assert_eq!(restored.island_name(&first, 0), "Sales");
    let mut legacy = serde_json::to_value(logical).unwrap();
    legacy.as_object_mut().unwrap().remove("island_names");
    let restored: Schema = serde_json::from_value(legacy).unwrap();
    assert!(restored.island_names.is_empty());
}

#[test]
fn legacy_physical_model_and_source_migrate_without_data_loss() {
    let schema = Schema {
        procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
        tables: vec![],
        relationships: vec![],
    };
    let source = DatabaseSource::Sqlite {
        path: "example.db".into(),
    };
    let legacy = serde_json::json!({
        "name": "Example", "logical": schema, "physical": schema,
        "physical_dbms": "SqlServer", "source": source
    });
    let model: ImportedModels = serde_json::from_value(legacy.clone()).unwrap();
    assert_eq!(model.physical_models[0].dbms, Some(Dbms::SqlServer));
    assert_eq!(model.physical_models[0].actuals[0].source, source);
    let mut legacy_without_dbms = legacy;
    legacy_without_dbms
        .as_object_mut()
        .unwrap()
        .remove("physical_dbms");
    let inferred: ImportedModels = serde_json::from_value(legacy_without_dbms).unwrap();
    assert_eq!(inferred.physical_models[0].dbms, Some(Dbms::Sqlite));
    let restored: ImportedModels =
        serde_json::from_str(&serde_json::to_string(&model).unwrap()).unwrap();
    assert!(restored == model);
}

#[test]
fn multiple_physical_models_and_actuals_round_trip_and_reject_duplicate_dbms() {
    let mut diagram = Diagram::new();
    let parent = diagram.add_table();
    let child = diagram.add_table();
    diagram.link_tables(child, parent).unwrap();
    let logical = Schema {
        tables: diagram.tables.clone(),
        relationships: diagram.relationships.clone(),
        procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    };
    let mut model = ImportedModels {
        name: "Example".into(),
        logical,
        physical_models: vec![],
    };
    model.add_physical(crate::system(Dbms::SqlServer)).unwrap();
    model.add_physical(crate::system(Dbms::Sqlite)).unwrap();
    assert!(model.add_physical(crate::system(Dbms::SqlServer)).is_err());
    for name in ["UAT", "PROD"] {
        let source = DatabaseSource::SqlServer {
            profile_name: name.into(),
            host: format!("{name}.example"),
            port: "1433".into(),
            database: "Example".into(),
            windows_auth: true,
            ca_file: String::new(),
            trust_server_certificate: false,
        };
        model.physical_models[0].actuals.push(ActualDatabase {
            name: name.into(),
            source,
        });
    }
    assert_eq!(model.physical_models[0].schema.relationships.len(), 1);
    assert!(model.has_source(&model.physical_models[0].actuals[1].source));
    diagram.models.push(model);
    diagram.validate().unwrap();
    let loaded: Diagram = serde_json::from_str(&serde_json::to_string(&diagram).unwrap()).unwrap();
    loaded.validate().unwrap();
    assert!(diagram.models == loaded.models);
}

#[test]
fn database_reference_does_not_serialize_credentials() {
    let mut profile = crate::vault::Profile::default();
    profile.name = "saved connection".into();
    profile.host = "db.example.test".into();
    profile.database = "example".into();
    profile.username = "private_username".into();
    profile.password = "private_password".into();
    profile.windows_auth = false;
    let source = DatabaseSource::sql_server(&profile);
    let json = serde_json::to_string(&source).unwrap();
    assert!(!json.contains("private_username"));
    assert!(!json.contains("private_password"));
    assert!(!json.contains("\"password\""));
    assert_eq!(
        serde_json::from_str::<DatabaseSource>(&json).unwrap(),
        source
    );
}

#[test]
fn older_diagrams_open_without_model_snapshots() {
    let mut json = serde_json::to_value(Diagram::new()).unwrap();
    json.as_object_mut().unwrap().remove("models");
    let diagram: Diagram = serde_json::from_value(json).unwrap();
    assert!(diagram.models.is_empty());
    diagram.validate().unwrap();
}
