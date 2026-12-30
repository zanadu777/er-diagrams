use super::*;
use crate::diagram::models::ImportedModels;

#[test]
fn logical_design_context_menu_creates_selected_physical_models() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.add_table();
    editor.diagram.tables[0].name = "Orders".into();
    editor.reset_history();
    let ctx = egui::Context::default();
    ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
    ui_frame(&mut editor, &ctx, vec![]);
    click_label(&mut editor, &ctx, "Logical Model", egui::PointerButton::Secondary);
    click_label(&mut editor, &ctx, "Create physical models...", egui::PointerButton::Primary);
    assert!(editor.explorer.create_physical_models.is_some());
    let _ = ui_frame(&mut editor, &ctx, vec![]);
    let output = ui_frame(&mut editor, &ctx, vec![]);
    for dbms in Dbms::ALL {
        assert!(visible_text(&output, dbms.label()), "{} is not visible", dbms.label());
    }
    click_label(&mut editor, &ctx, "SurrealDB (server)", egui::PointerButton::Primary);
    assert!(editor.explorer.create_physical_models.as_ref().unwrap().databases.contains(&Dbms::SurrealDb));
    click_label(&mut editor, &ctx, "SurrealDB (server)", egui::PointerButton::Primary);
    click_label(&mut editor, &ctx, "Create", egui::PointerButton::Primary);
    assert!(find_text(&ui_frame(&mut editor, &ctx, vec![]), "Select at least one database.").is_some());
    assert!(editor.diagram.models.is_empty());
    click_label(&mut editor, &ctx, "SQL Server", egui::PointerButton::Primary);
    click_label(&mut editor, &ctx, "PostgreSQL", egui::PointerButton::Primary);
    click_label(&mut editor, &ctx, "Create", egui::PointerButton::Primary);
    assert!(editor.explorer.create_physical_models.is_none());
    assert_eq!(editor.diagram.models.len(), 1);
    assert_eq!(editor.diagram.design_model, Some(0));
    let model = &editor.diagram.models[0];
    assert!(model.logical.tables.is_empty());
    assert_eq!(model.physical_models.iter().map(|model| model.dbms).collect::<Vec<_>>(),
        vec![Some(Dbms::SqlServer), Some(Dbms::PostgreSql)]);
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "Logical model").is_none());
    assert!(find_text(&output, "SQL Server physical model").is_some());
    assert!(find_text(&output, "PostgreSQL physical model").is_some());
    editor.diagram.tables[0].name = "Updated orders".into();
    editor.regenerate_physical_model(0, 0).unwrap();
    assert_eq!(editor.diagram.models[0].physical_models[0].schema.tables[0].name, "Updated orders");
    editor.undo();
    assert_eq!(editor.diagram.models[0].physical_models[0].schema.tables[0].name, "Orders");
    editor.undo();
    assert!(editor.diagram.models.is_empty());
    editor.redo();
    assert_eq!(editor.diagram.models[0].physical_models.len(), 2);
    click_label(&mut editor, &ctx, "Logical Model", egui::PointerButton::Secondary);
    click_label(&mut editor, &ctx, "Create physical models...", egui::PointerButton::Primary);
    let _ = ui_frame(&mut editor, &ctx, vec![]);
    let _ = ui_frame(&mut editor, &ctx, vec![]);
    click_label(&mut editor, &ctx, "Cancel", egui::PointerButton::Primary);
    assert!(editor.explorer.create_physical_models.is_none());
    assert_eq!(editor.diagram.models.len(), 1);
    let path = dir.path().join("model.json");
    editor.save_diagram(&path).unwrap();
    let mut restored = Editor::new(Ok(dir.path().join("other-settings.json")));
    restored.load_diagram(&path).unwrap();
    assert_eq!(restored.diagram.models[0].physical_models.len(), 2);
}

#[test]
fn creation_size_choice_marks_only_created_physical_columns() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let mut editor = Editor::new(Ok(settings.clone()));
    editor.diagram.add_table();
    editor.diagram.tables[0].columns[0].data_type = "TEXT".into();
    editor.diagram.tables[0].columns[0].length = None;
    let table_id = editor.diagram.tables[0].id;
    let ctx = egui::Context::default();
    ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
    ui_frame(&mut editor, &ctx, vec![]);
    click_label(&mut editor, &ctx, "Logical Model", egui::PointerButton::Secondary);
    click_label(&mut editor, &ctx, "Create physical models...", egui::PointerButton::Primary);
    ui_frame(&mut editor, &ctx, vec![]);
    ui_frame(&mut editor, &ctx, vec![]);
    assert!(editor.explorer.create_physical_models.as_ref().unwrap().use_size);
    editor.settings_path = Err("settings unavailable".into());
    click_label(&mut editor, &ctx, "Use size", egui::PointerButton::Primary);
    assert!(editor.explorer.create_physical_models.as_ref().unwrap().use_size);
    assert!(find_text(&ui_frame(&mut editor, &ctx, vec![]), "Could not save use size setting: settings unavailable").is_some());
    editor.settings_path = Ok(settings.clone());
    click_label(&mut editor, &ctx, "Use size", egui::PointerButton::Primary);
    assert_eq!(crate::storage::read_settings(&settings).unwrap().physical_model_use_size, Some(false));
    assert!(!Editor::new(Ok(settings)).physical_model_use_size);
    click_label(&mut editor, &ctx, "International", egui::PointerButton::Primary);
    click_label(&mut editor, &ctx, "US", egui::PointerButton::Primary);
    click_label(&mut editor, &ctx, "SQL Server", egui::PointerButton::Primary);
    click_label(&mut editor, &ctx, "PostgreSQL", egui::PointerButton::Primary);
    let canvas = crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0))),
        ..Default::default()
    }, |root| { egui::CentralPanel::default().show(root, |ui| editor.canvas(ui)); });
    assert!(!canvas.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Rect(rect) if rect.fill == egui::Color32::from_rgb(255, 220, 220)
    )));
    click_label(&mut editor, &ctx, "Create", egui::PointerButton::Primary);
    assert!(editor.explorer.create_physical_models.is_none());
    assert_eq!(editor.diagram.models[0].physical_models.len(), 2);
    assert_eq!(editor.diagram.tables[0].columns[0].data_type, "TEXT");
    let physical = &editor.diagram.models[0].physical_models[0];
    assert_eq!(physical.schema.tables[0].columns[0].data_type, "varchar");
    assert!(crate::ddl::column_type_error(&physical.schema.tables[0].columns[0], crate::system(Dbms::SqlServer)).is_some());
    assert!(crate::ddl::script_tables(&physical.schema, crate::system(Dbms::SqlServer), Default::default()).is_err());
    assert!(crate::ddl::column_type_error(
        &editor.diagram.models[0].physical_models[1].schema.tables[0].columns[0],
        crate::system(Dbms::PostgreSql),
    ).is_none());
    let path = dir.path().join("model.json");
    editor.save_diagram(&path).unwrap();
    let restored = crate::storage::load_diagram(&path).unwrap();
    assert_eq!(restored.models[0].physical_models[0].schema.tables[0].columns[0].data_type, "varchar");
    assert!(find_text(&ui_frame(&mut editor, &ctx, vec![]), "SQL Server physical model — 1 invalid tables").is_some());

    editor.open_physical(0, 0);
    let canvas = crate::editor::test_frame(&ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0))),
        ..Default::default()
    }, |root| {
        egui::CentralPanel::default().show(root, |ui| editor.physical_editor_mut(0, 0, false).unwrap().canvas(ui));
    });
    assert!(canvas.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Rect(rect) if rect.fill == egui::Color32::from_rgb(255, 220, 220)
    )));
    let child = editor.physical_editor_mut(0, 0, false).unwrap();
    let mut column = child.diagram.tables[0].columns[0].clone();
    column.data_type = "varchar(20)".into();
    child.apply_table_edits(table_id, vec![crate::editor::table_details::TableEdit::UpdateColumn(column)]);
    editor.sync_physical_editor(0, 0, false);
    let fixed = &editor.diagram.models[0].physical_models[0].schema.tables[0].columns[0];
    assert!(crate::ddl::column_type_error(fixed, crate::system(Dbms::SqlServer)).is_none());
    assert!(crate::ddl::script_tables(&editor.diagram.models[0].physical_models[0].schema,
        crate::system(Dbms::SqlServer), Default::default()).is_ok());
    assert_eq!(editor.diagram.tables[0].columns[0].data_type, "TEXT");
}

#[test]
fn create_physical_models_uses_selected_native_type_mapping() {
    for (choice, expected_text, expected_integer) in [
        ("US", "varchar(max)", "int"),
        ("International", "nvarchar(max)", "int"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.diagram.add_table();
        let mut text_column = editor.diagram.tables[0].columns[0].clone();
        text_column.id = editor.diagram.id();
        text_column.name = "description".into();
        text_column.data_type = "TEXT".into();
        text_column.primary_key = false;
        editor.diagram.tables[0].columns.push(text_column);
        editor.dbms_type_mappings.insert(Dbms::SqlServer, [
            ("TEXT".into(), "nvarchar(50)".into()),
            ("INTEGER".into(), "bigint".into()),
        ].into_iter().collect());
        let ctx = egui::Context::default();
        ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
        ui_frame(&mut editor, &ctx, vec![]);
        click_label(&mut editor, &ctx, "Logical Model", egui::PointerButton::Secondary);
        click_label(&mut editor, &ctx, "Create physical models...", egui::PointerButton::Primary);
        ui_frame(&mut editor, &ctx, vec![]);
        let output = ui_frame(&mut editor, &ctx, vec![]);
        assert!(visible_text(&output, "Native type mapping:"));
        assert!(visible_text(&output, "International"));
        if choice == "US" {
            click_label(&mut editor, &ctx, "International", egui::PointerButton::Primary);
            let output = ui_frame(&mut editor, &ctx, vec![]);
            assert!(find_text(&output, "Saved mappings").is_none());
            click_label(&mut editor, &ctx, choice, egui::PointerButton::Primary);
        }
        click_label(&mut editor, &ctx, "SQL Server", egui::PointerButton::Primary);
        click_label(&mut editor, &ctx, "PostgreSQL", egui::PointerButton::Primary);
        click_label(&mut editor, &ctx, "Create", egui::PointerButton::Primary);
        assert!(editor.explorer.create_physical_models.is_none(), "{choice}");
        let models = &editor.diagram.models[0].physical_models;
        assert_eq!(models.len(), 2);
        let sql_server = models.iter().find(|model| model.dbms == Some(Dbms::SqlServer)).unwrap();
        assert_eq!(sql_server.schema.tables[0].columns[0].data_type, expected_integer, "{choice}");
        assert_eq!(sql_server.schema.tables[0].columns[1].data_type, expected_text, "{choice}");
        assert_eq!(editor.dbms_type_mappings[&Dbms::SqlServer]["TEXT"], "nvarchar(50)");
    }
}

#[test]
fn physical_model_mapping_choice_persists_across_dialogs_and_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let mut editor = Editor::new(Ok(settings.clone()));
    editor.diagram.add_table();
    let ctx = egui::Context::default();
    ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
    ui_frame(&mut editor, &ctx, vec![]);
    click_label(&mut editor, &ctx, "Logical Model", egui::PointerButton::Secondary);
    click_label(&mut editor, &ctx, "Create physical models...", egui::PointerButton::Primary);
    ui_frame(&mut editor, &ctx, vec![]);
    ui_frame(&mut editor, &ctx, vec![]);

    editor.settings_path = Err("settings unavailable".into());
    click_label(&mut editor, &ctx, "International", egui::PointerButton::Primary);
    click_label(&mut editor, &ctx, "US", egui::PointerButton::Primary);
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "Could not save native type mapping: settings unavailable").is_some());
    assert_eq!(editor.explorer.create_physical_models.as_ref().unwrap().mapping_preset, crate::storage::TypeMappingPreset::International);

    editor.settings_path = Ok(settings.clone());
    click_label(&mut editor, &ctx, "International", egui::PointerButton::Primary);
    click_label(&mut editor, &ctx, "US", egui::PointerButton::Primary);
    assert_eq!(crate::storage::read_settings(&settings).unwrap().physical_model_mapping_preset, crate::storage::TypeMappingPreset::Us);
    click_label(&mut editor, &ctx, "Cancel", egui::PointerButton::Primary);
    click_label(&mut editor, &ctx, "Logical Model", egui::PointerButton::Secondary);
    click_label(&mut editor, &ctx, "Create physical models...", egui::PointerButton::Primary);
    ui_frame(&mut editor, &ctx, vec![]);
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(visible_text(&output, "US"));
    click_label(&mut editor, &ctx, "Cancel", egui::PointerButton::Primary);
    editor.save_diagram(&dir.path().join("model.json")).unwrap();

    let mut reopened = Editor::new(Ok(settings.clone()));
    ui_frame(&mut reopened, &ctx, vec![]);
    click_label(&mut reopened, &ctx, "Logical Model", egui::PointerButton::Secondary);
    click_label(&mut reopened, &ctx, "Create physical models...", egui::PointerButton::Primary);
    ui_frame(&mut reopened, &ctx, vec![]);
    let output = ui_frame(&mut reopened, &ctx, vec![]);
    assert!(visible_text(&output, "US"));
    reopened.diagram.tables[0].columns[0].data_type = "TEXT".into();
    reopened.diagram.tables[0].columns[0].length = Some(30);
    click_label(&mut reopened, &ctx, "SQL Server", egui::PointerButton::Primary);
    click_label(&mut reopened, &ctx, "Create", egui::PointerButton::Primary);
    assert_eq!(reopened.diagram.models[0].physical_models[0].schema.tables[0].columns[0].data_type, "varchar(30)");
    click_label(&mut reopened, &ctx, "Logical Model", egui::PointerButton::Secondary);
    click_label(&mut reopened, &ctx, "Create physical models...", egui::PointerButton::Primary);
    ui_frame(&mut reopened, &ctx, vec![]);
    ui_frame(&mut reopened, &ctx, vec![]);
    click_label(&mut reopened, &ctx, "US", egui::PointerButton::Primary);
    click_label(&mut reopened, &ctx, "International", egui::PointerButton::Primary);
    assert_eq!(Editor::new(Ok(settings)).physical_model_mapping_preset, crate::storage::TypeMappingPreset::International);
}

#[test]
fn create_physical_models_uses_persisted_custom_profile_for_multiple_databases() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.json");
    let mappings = [
        (Dbms::SqlServer, [("TEXT".into(), "varchar(120)".into())].into_iter().collect()),
        (Dbms::PostgreSql, [("INTEGER".into(), "bigint".into())].into_iter().collect()),
    ].into_iter().collect();
    crate::storage::save_type_mapping_profiles(&settings, [("My mapping".into(), mappings)].into_iter().collect()).unwrap();
    let mut editor = Editor::new(Ok(settings.clone()));
    editor.diagram.add_table();
    let mut text_column = editor.diagram.tables[0].columns[0].clone();
    text_column.id = editor.diagram.id();
    text_column.name = "description".into();
    text_column.data_type = "TEXT".into();
    text_column.primary_key = false;
    editor.diagram.tables[0].columns.push(text_column);
    let ctx = egui::Context::default();
    ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
    ui_frame(&mut editor, &ctx, vec![]);
    click_label(&mut editor, &ctx, "Logical Model", egui::PointerButton::Secondary);
    click_label(&mut editor, &ctx, "Create physical models...", egui::PointerButton::Primary);
    ui_frame(&mut editor, &ctx, vec![]);
    ui_frame(&mut editor, &ctx, vec![]);
    click_label(&mut editor, &ctx, "International", egui::PointerButton::Primary);
    click_label(&mut editor, &ctx, "My mapping", egui::PointerButton::Primary);
    click_label(&mut editor, &ctx, "SQL Server", egui::PointerButton::Primary);
    click_label(&mut editor, &ctx, "PostgreSQL", egui::PointerButton::Primary);
    click_label(&mut editor, &ctx, "Create", egui::PointerButton::Primary);
    let models = &editor.diagram.models[0].physical_models;
    let sql = models.iter().find(|model| model.dbms == Some(Dbms::SqlServer)).unwrap();
    let postgres = models.iter().find(|model| model.dbms == Some(Dbms::PostgreSql)).unwrap();
    assert_eq!(sql.schema.tables[0].columns[1].data_type, "varchar(120)");
    assert_eq!(postgres.schema.tables[0].columns[0].data_type, "bigint");
    assert_eq!(Editor::new(Ok(settings)).physical_model_mapping_preset, crate::storage::TypeMappingPreset::Custom("My mapping".into()));
}

#[test]
fn new_postgres_model_scripts_separate_database_creation_from_objects() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.json");
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.add_table();
    editor.diagram.tables[0].name = "Orders".into();
    editor.dbms_creation_options.insert(Dbms::PostgreSql, [
        ("encoding".into(), "UTF8".into()),
        ("lc_collate".into(), "C".into()),
        ("lc_ctype".into(), "C".into()),
    ].into_iter().collect());
    editor.create_physical_models_from_design(&[Dbms::PostgreSql]).unwrap();
    editor.diagram.models[0].name = "Example \"DB\"".into();
    editor.save_diagram(&path).unwrap();
    let mut restored = Editor::new(Ok(dir.path().join("other-settings.json")));
    restored.load_diagram(&path).unwrap();
    assert!(restored.diagram.models[0].physical_models[0].database_creation.is_some());
    restored.generate_creation_text(0, 0, &egui::Context::default()).unwrap();
    let DesignTab::Query(id) = restored.active_tab else { panic!("creation query not selected") };
    let text = restored.queries.sql(id);
    assert!(text.contains("CREATE DATABASE \"Example \"\"DB\"\"\" WITH TEMPLATE template0 ENCODING = E'UTF8' LC_COLLATE = E'C' LC_CTYPE = E'C';"), "{text}");
    assert!(text.contains("-- CREATE TABLE"), "{text}");
    assert!(!text.lines().any(|line| line.starts_with("CREATE TABLE")), "{text}");
    assert!(text.contains("connect to the new database"), "{text}");

    let schema = &restored.diagram.models[0].physical_models[0].schema;
    let tables = crate::ddl::script_tables(schema, crate::system(Dbms::PostgreSql), Default::default()).unwrap();
    assert!(tables.contains("CREATE TABLE"));
    assert!(!tables.contains("CREATE DATABASE"));

    restored.diagram.models[0].physical_models[0].database_creation = None;
    restored.generate_creation_text(0, 0, &egui::Context::default()).unwrap();
    let DesignTab::Query(id) = restored.active_tab else { panic!("creation query not selected") };
    let legacy = restored.queries.sql(id);
    assert!(legacy.contains("CREATE TABLE"));
    assert!(!legacy.contains("CREATE DATABASE"));
}

#[test]
fn new_sql_server_model_snapshots_collation_and_separates_creation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.json");
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.add_table();
    editor.dbms_creation_options.insert(Dbms::SqlServer,
        [("collation".into(), "Latin1_General_100_CI_AS_SC_UTF8".into())].into_iter().collect());
    editor.create_physical_models_from_design(&[Dbms::SqlServer]).unwrap();
    editor.diagram.models[0].name = "Sales]Data".into();
    editor.dbms_creation_options.get_mut(&Dbms::SqlServer).unwrap()
        .insert("collation".into(), "SQL_Latin1_General_CP1_CI_AS".into());
    editor.regenerate_physical_model(0, 0).unwrap();
    editor.save_diagram(&path).unwrap();
    let mut restored = Editor::new(Ok(dir.path().join("other-settings.json")));
    restored.load_diagram(&path).unwrap();
    restored.generate_creation_text(0, 0, &egui::Context::default()).unwrap();
    let DesignTab::Query(id) = restored.active_tab else { panic!("creation query not selected") };
    let text = restored.queries.sql(id);
    assert!(text.contains("CREATE DATABASE [Sales]]Data] COLLATE Latin1_General_100_CI_AS_SC_UTF8;"), "{text}");
    assert!(text.contains("-- CREATE TABLE"), "{text}");
    assert!(!text.lines().any(|line| line.starts_with("CREATE TABLE")));
    let schema = &restored.diagram.models[0].physical_models[0].schema;
    let tables = crate::ddl::script_tables(schema, crate::system(Dbms::SqlServer), Default::default()).unwrap();
    assert!(tables.contains("CREATE TABLE"));
    assert!(!tables.contains("CREATE DATABASE"));
    restored.diagram.models[0].physical_models[0].database_creation = None;
    restored.generate_creation_text(0, 0, &egui::Context::default()).unwrap();
    let DesignTab::Query(id) = restored.active_tab else { panic!("creation query not selected") };
    assert!(!restored.queries.sql(id).contains("CREATE DATABASE"));
}

#[test]
fn new_mysql_family_models_snapshot_creation_options_and_script_scopes() {
    for dbms in [Dbms::MySql, Dbms::MariaDb] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("model.json");
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.diagram.add_table();
        editor.dbms_creation_options.insert(dbms, [
            ("character_set".into(), "utf8mb4".into()),
            ("collation".into(), "utf8mb4_bin".into()),
        ].into_iter().collect());
        editor.create_physical_models_from_design(&[dbms]).unwrap();
        editor.diagram.models[0].name = "Sales`Data".into();
        editor.dbms_creation_options.get_mut(&dbms).unwrap().insert("character_set".into(), "latin1".into());
        editor.regenerate_physical_model(0, 0).unwrap();
        editor.save_diagram(&path).unwrap();
        let mut restored = Editor::new(Ok(dir.path().join("other-settings.json")));
        restored.load_diagram(&path).unwrap();
        restored.generate_creation_text(0, 0, &egui::Context::default()).unwrap();
        let DesignTab::Query(id) = restored.active_tab else { panic!("creation query not selected") };
        let text = restored.queries.sql(id);
        assert!(text.contains("CREATE DATABASE `Sales``Data` CHARACTER SET = utf8mb4 COLLATE = utf8mb4_bin;"), "{text}");
        assert!(text.contains("-- CREATE TABLE"), "{text}");
        assert!(!text.lines().any(|line| line.starts_with("CREATE TABLE")));
        let schema = &restored.diagram.models[0].physical_models[0].schema;
        let system = crate::system(dbms);
        let tables = crate::ddl::script_tables(schema, system, Default::default()).unwrap();
        let table = crate::ddl::object_script::generate(
            schema, system, &crate::ddl::object_script::ObjectScript::Table(schema.tables[0].id), Default::default(),
        ).unwrap();
        for sql in [tables, table] {
            assert!(sql.contains("CREATE TABLE"), "{sql}");
            assert!(!sql.contains("CREATE DATABASE"), "{sql}");
        }
        restored.diagram.models[0].physical_models[0].database_creation = None;
        restored.generate_creation_text(0, 0, &egui::Context::default()).unwrap();
        let DesignTab::Query(id) = restored.active_tab else { panic!("creation query not selected") };
        assert!(!restored.queries.sql(id).contains("CREATE DATABASE"));
    }
}

#[test]
fn new_clickhouse_model_scripts_database_separately() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.json");
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.add_table();
    editor.diagram.tables[0].columns[0].primary_key = false;
    editor.create_physical_models_from_design(&[Dbms::ClickHouse]).unwrap();
    editor.diagram.models[0].name = "Analytics DB".into();
    editor.save_diagram(&path).unwrap();
    let mut restored = Editor::new(Ok(dir.path().join("other-settings.json")));
    restored.load_diagram(&path).unwrap();
    restored.generate_creation_text(0, 0, &egui::Context::default()).unwrap();
    let DesignTab::Query(id) = restored.active_tab else { panic!("creation query not selected") };
    let text = restored.queries.sql(id);
    assert!(text.contains("CREATE DATABASE `Analytics DB`;"), "{text}");
    assert!(text.contains("-- CREATE TABLE"), "{text}");
    assert!(text.contains("execute each statement separately"), "{text}");
    let schema = &restored.diagram.models[0].physical_models[0].schema;
    let system = crate::system(Dbms::ClickHouse);
    let tables = crate::ddl::script_tables(schema, system, Default::default()).unwrap();
    let table = crate::ddl::object_script::generate(
        schema, system, &crate::ddl::object_script::ObjectScript::Table(schema.tables[0].id), Default::default(),
    ).unwrap();
    for sql in [tables, table] {
        assert!(sql.contains("CREATE TABLE"), "{sql}");
        assert!(!sql.contains("CREATE DATABASE"), "{sql}");
    }
    restored.diagram.models[0].physical_models[0].database_creation = None;
    restored.generate_creation_text(0, 0, &egui::Context::default()).unwrap();
    let DesignTab::Query(id) = restored.active_tab else { panic!("creation query not selected") };
    assert!(!restored.queries.sql(id).contains("CREATE DATABASE"));
}

#[test]
fn new_remaining_models_separate_creation_from_object_scripts() {
    for (dbms, instruction, object) in [
        (Dbms::DuckDb, "Create a new DuckDB file", "CREATE TABLE"),
        (Dbms::GlueSql, "RedbStorage::new", "CREATE TABLE"),
        (Dbms::Access, "Create a new Access database", "CREATE TABLE"),
        (Dbms::LibSql, "Provision a new libSQL database", "CREATE TABLE"),
        (Dbms::TursoRemote, "Provision a new remote Turso database", "CREATE TABLE"),
        (Dbms::SurrealDb, "DEFINE DATABASE", "DEFINE TABLE"),
    ] {
        let mut editor = Editor::new(Err("no settings".into()));
        editor.diagram.add_table();
        if dbms == Dbms::SurrealDb {
            editor.diagram.tables[0].columns[0].primary_key = false;
        }
        editor.create_physical_models_from_design(&[dbms]).unwrap();
        editor.generate_creation_text(0, 0, &egui::Context::default()).unwrap();
        let DesignTab::Query(id) = editor.active_tab else { panic!("creation query not selected") };
        let text = editor.queries.sql(id);
        assert!(text.contains(instruction), "{dbms:?}: {text}");
        assert!(text.contains(&format!("-- {object}")), "{dbms:?}: {text}");
        let schema = &editor.diagram.models[0].physical_models[0].schema;
        let tables = crate::ddl::script_tables(schema, crate::system(dbms), Default::default()).unwrap();
        let table = crate::ddl::object_script::generate(
            schema, crate::system(dbms), &crate::ddl::object_script::ObjectScript::Table(schema.tables[0].id), Default::default(),
        ).unwrap();
        for script in [tables, table] {
            assert!(script.contains(object), "{dbms:?}: {script}");
            assert!(!script.contains(instruction), "{dbms:?}: {script}");
        }
        editor.diagram.models[0].physical_models[0].database_creation = None;
        editor.generate_creation_text(0, 0, &egui::Context::default()).unwrap();
        let DesignTab::Query(id) = editor.active_tab else { panic!("creation query not selected") };
        assert!(!editor.queries.sql(id).contains(instruction), "{dbms:?}");
    }
}

#[test]
fn new_access_model_snapshots_collation_for_file_creation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.json");
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.add_table();
    editor.dbms_creation_options.insert(Dbms::Access, [("collation".into(), "dbLangGeneral".into())].into_iter().collect());
    editor.create_physical_models_from_design(&[Dbms::Access]).unwrap();
    editor.dbms_creation_options.get_mut(&Dbms::Access).unwrap().insert("collation".into(), "dbLangJapanese".into());
    editor.regenerate_physical_model(0, 0).unwrap();
    editor.save_diagram(&path).unwrap();
    let mut restored = Editor::new(Ok(dir.path().join("other-settings.json")));
    restored.load_diagram(&path).unwrap();
    restored.generate_creation_text(0, 0, &egui::Context::default()).unwrap();
    let DesignTab::Query(id) = restored.active_tab else { panic!("creation query not selected") };
    let text = restored.queries.sql(id);
    assert!(text.contains("dbLangGeneral, dbVersion120"), "{text}");
    assert!(!text.contains("dbLangJapanese"), "{text}");
    assert!(text.contains("-- CREATE TABLE"), "{text}");
}

#[test]
fn new_firebird_model_snapshots_creation_options_and_script_scopes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.json");
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.add_table();
    editor.dbms_creation_options.insert(Dbms::Firebird, [
        ("character_set".into(), "UTF8".into()),
        ("collation".into(), "UNICODE_CI".into()),
    ].into_iter().collect());
    editor.create_physical_models_from_design(&[Dbms::Firebird]).unwrap();
    editor.diagram.models[0].name = "Sales".into();
    editor.dbms_creation_options.get_mut(&Dbms::Firebird).unwrap().insert("character_set".into(), "WIN1252".into());
    editor.regenerate_physical_model(0, 0).unwrap();
    editor.save_diagram(&path).unwrap();
    let mut restored = Editor::new(Ok(dir.path().join("other-settings.json")));
    restored.load_diagram(&path).unwrap();
    restored.generate_creation_text(0, 0, &egui::Context::default()).unwrap();
    let DesignTab::Query(id) = restored.active_tab else { panic!("creation query not selected") };
    let text = restored.queries.sql(id);
    assert!(text.contains("Suggested database name: Sales"), "{text}");
    assert!(text.contains("DEFAULT CHARACTER SET UTF8 COLLATION UNICODE_CI;"), "{text}");
    assert!(text.contains("-- CREATE TABLE"), "{text}");
    let schema = &restored.diagram.models[0].physical_models[0].schema;
    let system = crate::system(Dbms::Firebird);
    let tables = crate::ddl::script_tables(schema, system, Default::default()).unwrap();
    let table = crate::ddl::object_script::generate(
        schema, system, &crate::ddl::object_script::ObjectScript::Table(schema.tables[0].id), Default::default(),
    ).unwrap();
    for sql in [tables, table] {
        assert!(sql.contains("CREATE TABLE"), "{sql}");
        assert!(!sql.contains("CREATE DATABASE"), "{sql}");
    }
    restored.diagram.models[0].physical_models[0].database_creation = None;
    restored.generate_creation_text(0, 0, &egui::Context::default()).unwrap();
    let DesignTab::Query(id) = restored.active_tab else { panic!("creation query not selected") };
    assert!(!restored.queries.sql(id).contains("CREATE DATABASE"));
}

#[test]
fn new_sqlite_model_snapshots_encoding_and_separates_object_scripts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.json");
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.add_table();
    editor.dbms_creation_options.insert(Dbms::Sqlite, [("encoding".into(), "UTF-16le".into())].into_iter().collect());
    editor.create_physical_models_from_design(&[Dbms::Sqlite]).unwrap();
    editor.dbms_creation_options.get_mut(&Dbms::Sqlite).unwrap().insert("encoding".into(), "UTF-8".into());
    editor.regenerate_physical_model(0, 0).unwrap();
    editor.save_diagram(&path).unwrap();
    let mut restored = Editor::new(Ok(dir.path().join("other-settings.json")));
    restored.load_diagram(&path).unwrap();
    restored.generate_creation_text(0, 0, &egui::Context::default()).unwrap();
    let DesignTab::Query(id) = restored.active_tab else { panic!("creation query not selected") };
    let text = restored.queries.sql(id);
    assert!(text.contains("new, uninitialized SQLite database"), "{text}");
    assert!(text.contains("-- PRAGMA encoding = 'UTF-16le';"), "{text}");
    assert!(text.contains("-- CREATE TABLE"), "{text}");
    assert!(!text.lines().any(|line| line.starts_with("PRAGMA") || line.starts_with("CREATE TABLE")));
    let schema = &restored.diagram.models[0].physical_models[0].schema;
    let system = crate::system(Dbms::Sqlite);
    let tables = crate::ddl::script_tables(schema, system, Default::default()).unwrap();
    let table = crate::ddl::object_script::generate(
        schema, system, &crate::ddl::object_script::ObjectScript::Table(schema.tables[0].id), Default::default(),
    ).unwrap();
    for sql in [tables, table] {
        assert!(sql.contains("CREATE TABLE"), "{sql}");
        assert!(!sql.contains("PRAGMA encoding"), "{sql}");
    }
    restored.diagram.models[0].physical_models[0].database_creation = None;
    restored.generate_creation_text(0, 0, &egui::Context::default()).unwrap();
    let DesignTab::Query(id) = restored.active_tab else { panic!("creation query not selected") };
    assert!(!restored.queries.sql(id).contains("PRAGMA encoding"));
}

#[test]
fn new_local_turso_model_scripts_file_creation_separately() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.json");
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.add_table();
    editor.create_physical_models_from_design(&[Dbms::Turso]).unwrap();
    editor.save_diagram(&path).unwrap();
    let mut restored = Editor::new(Ok(dir.path().join("other-settings.json")));
    restored.load_diagram(&path).unwrap();
    restored.generate_creation_text(0, 0, &egui::Context::default()).unwrap();
    let DesignTab::Query(id) = restored.active_tab else { panic!("creation query not selected") };
    let text = restored.queries.sql(id);
    assert!(text.contains("new local Turso database file"), "{text}");
    assert!(text.contains("-- CREATE TABLE"), "{text}");
    assert!(!text.lines().any(|line| line.starts_with("CREATE TABLE")));
    let schema = &restored.diagram.models[0].physical_models[0].schema;
    let system = crate::system(Dbms::Turso);
    let tables = crate::ddl::script_tables(schema, system, Default::default()).unwrap();
    let table = crate::ddl::object_script::generate(
        schema, system, &crate::ddl::object_script::ObjectScript::Table(schema.tables[0].id), Default::default(),
    ).unwrap();
    for sql in [tables, table] {
        assert!(sql.contains("CREATE TABLE"), "{sql}");
        assert!(!sql.contains("new local Turso database file"), "{sql}");
    }
    restored.diagram.models[0].physical_models[0].database_creation = None;
    restored.generate_creation_text(0, 0, &egui::Context::default()).unwrap();
    let DesignTab::Query(id) = restored.active_tab else { panic!("creation query not selected") };
    assert!(!restored.queries.sql(id).contains("new local Turso database file"));
}

#[test]
fn physical_model_can_be_removed_and_undo_restores_its_tab_index() {
    let mut editor = Editor::new(Err("no settings".into()));
    editor.diagram.add_table();
    editor
        .create_physical_models_from_design(&[Dbms::Sqlite, Dbms::PostgreSql])
        .unwrap();
    editor.open_physical(0, 1);
    editor.reset_history();

    let ctx = egui::Context::default();
    ui_frame(&mut editor, &ctx, vec![]);
    click_label(
        &mut editor,
        &ctx,
        "SQLite physical model",
        egui::PointerButton::Secondary,
    );
    click_label(
        &mut editor,
        &ctx,
        "Remove physical model",
        egui::PointerButton::Primary,
    );
    assert_eq!(editor.diagram.models[0].physical_models.len(), 1);
    assert_eq!(editor.diagram.models[0].physical_models[0].dbms, Some(Dbms::PostgreSql));
    assert!(editor.physical_editors.contains_key(&(0, 0)));
    assert_eq!(editor.active_tab, DesignTab::Physical(0, 0));

    editor.undo();
    assert_eq!(editor.diagram.models[0].physical_models.len(), 2);
    assert!(editor.physical_editors.contains_key(&(0, 1)));
    assert_eq!(editor.active_tab, DesignTab::Physical(0, 1));

    editor.redo();
    assert_eq!(editor.diagram.models[0].physical_models.len(), 1);
    assert!(editor.physical_editors.contains_key(&(0, 0)));
    assert_eq!(editor.active_tab, DesignTab::Physical(0, 0));
}

#[test]
fn creating_physical_models_is_atomic_on_generation_failure() {
    let mut editor = Editor::new(Err("no settings".into()));
    editor.diagram.add_table();
    editor.create_physical_models_from_design(&[Dbms::SqlServer]).unwrap();
    editor.diagram.tables[0].columns[0].primary_key = false;
    editor.diagram.tables[0].columns[0].data_type = "ROWVERSION".into();
    let error = editor.create_physical_models_from_design(
        &[Dbms::PostgreSql, Dbms::Sqlite]
    ).unwrap_err();
    assert!(error.contains("SQLite"), "{error}");
    assert_eq!(editor.diagram.models.len(), 1);
    assert_eq!(editor.diagram.design_model, Some(0));
    assert_eq!(editor.diagram.models[0].physical_models.len(), 1);
}

#[test]
fn adding_physical_models_uses_current_design_without_replacing_existing_edits() {
    let mut editor = Editor::new(Err("no settings".into()));
    editor.diagram.add_table();
    editor.create_physical_models_from_design(&[Dbms::SqlServer]).unwrap();
    editor.diagram.models[0].physical_models[0].schema.tables[0].name = "Edited physical".into();
    editor.diagram.tables[0].name = "Current design".into();
    editor.create_physical_models_from_design(&[Dbms::PostgreSql]).unwrap();
    assert_eq!(editor.diagram.models.len(), 1);
    let models = &editor.diagram.models[0].physical_models;
    assert_eq!(models[0].schema.tables[0].name, "Edited physical");
    assert_eq!(models[1].schema.tables[0].name, "Current design");
    assert!(editor.create_physical_models_from_design(&[Dbms::SqlServer]).is_err());
    assert_eq!(editor.diagram.models[0].physical_models.len(), 2);
}

#[test]
fn matching_legacy_generated_model_moves_under_design_on_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("er_diagram.json");
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.add_table();
    editor.create_physical_models_from_design(&[Dbms::SqlServer]).unwrap();
    editor.diagram.design_model = None;
    editor.diagram.models[0].name = "er_diagram".into();
    editor.diagram.models[0].logical.tables = editor.diagram.tables.clone();
    editor.diagram.models[0].logical.relationships = editor.diagram.relationships.clone();
    editor.save_diagram(&path).unwrap();
    let mut restored = Editor::new(Ok(dir.path().join("other-settings.json")));
    restored.load_diagram(&path).unwrap();
    assert_eq!(restored.diagram.design_model, Some(0));
    assert!(restored.diagram.models[0].logical.tables.is_empty());
    assert_eq!(restored.diagram.models[0].physical_models.len(), 1);
    assert!(restored.confirm_unsaved_diagram(
        er_diagrams::test_support::editor::persistence::PendingDiagramAction::Exit
    ));
    restored.pending_diagram_action = None;
    restored.save_diagram(&path).unwrap();
    assert_eq!(crate::storage::load_diagram(&path).unwrap().design_model, Some(0));
}

#[test]
fn logical_design_tables_in_explorer_follow_live_edits_and_reopen_the_canvas() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let ctx = egui::Context::default();
    ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "Untitled diagram").is_some());
    assert!(find_text(&output, "Logical Model").is_some());
    assert!(find_text(&output, "Design tables (0)").is_some());

    let alpha = editor.diagram.add_table();
    let beta = editor.diagram.add_table();
    editor.diagram.tables[0].name = "Alpha".into();
    editor.diagram.tables[1].name = "Beta".into();
    editor.reset_history();
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "Design tables (2)").is_some());
    assert!(find_text(&output, "Alpha").unwrap().y < find_text(&output, "Beta").unwrap().y);
    assert!(find_text(&output, "Import a schema or add a model to create model snapshots.").is_none());

    editor.open_design_tabs[0] = false;
    editor.active_tab = DesignTab::None;
    click_label(&mut editor, &ctx, "Beta", egui::PointerButton::Primary);
    assert_eq!(editor.active_tab, DesignTab::Logical);
    assert!(editor.design_tab_open(DesignTab::Logical));
    assert_eq!(editor.selected, Some(beta));
    assert_eq!(editor.selected_tables, HashSet::from([beta]));
    assert!(editor.explorer.selection.is_none());
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "Column name").is_some());

    editor.apply_table_edits(beta, vec![
        er_diagrams::test_support::editor::table_details::TableEdit::Rename("Renamed".into())
    ]);
    editor.record_history(None);
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "Renamed").is_some());
    assert!(find_text(&output, "Beta").is_none());
    editor.undo();
    assert!(find_text(&ui_frame(&mut editor, &ctx, vec![]), "Beta").is_some());
    editor.redo();
    assert!(find_text(&ui_frame(&mut editor, &ctx, vec![]), "Renamed").is_some());

    editor.diagram.tables.retain(|table| table.id != alpha);
    editor.record_history(None);
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "Alpha").is_none());
    assert!(find_text(&output, "Design tables (1)").is_some());
    editor.undo();
    assert!(find_text(&ui_frame(&mut editor, &ctx, vec![]), "Alpha").is_some());

    let path = dir.path().join("er-diagram.json");
    editor.save_diagram(&path).unwrap();
    assert!(find_text(&ui_frame(&mut editor, &ctx, vec![]), "er-diagram").is_some());
    let renamed_path = dir.path().join("renamed-diagram.json");
    editor.save_diagram(&renamed_path).unwrap();
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "renamed-diagram").is_some());
    assert!(find_text(&output, "er-diagram").is_none());
    let mut restored = Editor::new(Ok(dir.path().join("other-settings.json")));
    restored.load_diagram(&renamed_path).unwrap();
    let output = ui_frame(&mut restored, &egui::Context::default(), vec![]);
    assert!(find_text(&output, "renamed-diagram").is_some());
    assert!(find_text(&output, "Alpha").is_some());
    assert!(find_text(&output, "Renamed").is_some());
}

#[test]
fn logical_design_explorer_is_separate_from_imported_model_snapshots() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.add_table();
    editor.diagram.tables[0].name = "Live design".into();
    let mut snapshot = editor.diagram.tables[0].clone();
    snapshot.name = "Snapshot table".into();
    let physical = Schema {
        tables: vec![snapshot.clone()], relationships: vec![], procedures: vec![], functions: vec![],
        sequences: vec![], synonyms: vec![], catalog: Default::default(), views: vec![],
        refresh_baseline: None, island_names: vec![],
    };
    editor.diagram.models.push(ImportedModels {
        name: "Imported model".into(),
        logical: physical.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            schema: physical, dbms: Some(Dbms::Sqlite), presentation: Default::default(), actuals: vec![],
        }],
    });
    editor.open_physical(0, 0);
    let child = editor.physical_editor_mut(0, 0, false).unwrap();
    child.apply_selection(HashSet::from([snapshot.id]));
    let ctx = egui::Context::default();
    ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
    let output = ui_frame(&mut editor, &ctx, vec![]);
    let arrow = text_left(&output, "Logical Model").unwrap() - egui::vec2(13.0, 0.0);
    pointer_click(&mut editor, &ctx, arrow, egui::PointerButton::Primary);
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "Live design").is_some());
    assert!(find_text(&output, "Snapshot table").is_some());
    assert!(find_text(&output, "Design tables (1)").is_some());
    assert!(find_text(&output, "Tables (1)").is_some());
    click_label(&mut editor, &ctx, "Live design", egui::PointerButton::Primary);
    assert_eq!(editor.active_tab, DesignTab::Logical);
    assert_eq!(editor.selected, Some(snapshot.id));
    assert!(editor.physical_editor_mut(0, 0, false).unwrap().selected.is_none());
    editor.diagram.tables[0].name = "Updated design".into();
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "Updated design").is_some());
    assert!(find_text(&output, "Snapshot table").is_some());
    assert_eq!(editor.diagram.models[0].logical.tables[0].name, "Snapshot table");
}

#[test]
fn folders_recognize_duckdb_and_sqlite_file_signatures() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["sample.DUCKDB", "sample.ddb", "unknown.db"] {
        std::fs::write(dir.path().join(name), []).unwrap();
    }
    let duckdb_path = dir.path().join("duck.DB");
    let connection = duckdb::Connection::open(&duckdb_path).unwrap();
    connection
        .execute_batch("CREATE TABLE example (id INTEGER PRIMARY KEY);")
        .unwrap();
    drop(connection);
    let sqlite_path = dir.path().join("sqlite.db");
    rusqlite::Connection::open(&sqlite_path)
        .unwrap()
        .execute_batch("CREATE TABLE example (id INTEGER);")
        .unwrap();
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let entries =
        er_diagrams::test_support::editor::explorer_folders::read_directory(dir.path(), &registry)
            .unwrap();
    for (name, dbms) in [
        ("sample.DUCKDB", Dbms::DuckDb),
        ("sample.ddb", Dbms::DuckDb),
        ("duck.DB", Dbms::DuckDb),
        ("sqlite.db", Dbms::Sqlite),
        ("unknown.db", Dbms::Sqlite),
    ] {
        assert_eq!(
            entries
                .iter()
                .find(|entry| entry.path.file_name().unwrap() == name)
                .unwrap()
                .dbms,
            Some(dbms)
        );
    }
    let mut editor = Editor::new(Err(String::new()));
    editor
        .preview_database_file(Dbms::DuckDb, &duckdb_path)
        .unwrap();
    assert!(matches!(
        editor.explorer.pending_source,
        Some(DatabaseSource::DuckDb { .. })
    ));
    assert_eq!(editor.database_preview.as_ref().unwrap().tables.len(), 1);
}

#[test]
fn folders_explorer_adds_and_removes_saved_folder_without_deleting_it() {
    use crate::editor::explorer::SidebarTab;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("databases");
    std::fs::create_dir(&root).unwrap();
    let settings = dir.path().join("settings.json");
    let mut editor = Editor::new(Ok(settings.clone()));
    editor.explorer.sidebar_tab = SidebarTab::Folders;
    let ctx = egui::Context::default();
    ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
    let output = ui_frame(&mut editor, &ctx, vec![]);
    let label = find_text(&output, "Local or shared folder path:").unwrap();
    pointer_click(
        &mut editor,
        &ctx,
        egui::pos2(45.0, label.y + 22.0),
        egui::PointerButton::Primary,
    );
    ui_frame(
        &mut editor,
        &ctx,
        vec![egui::Event::Text(root.to_string_lossy().into_owned())],
    );
    click_label(&mut editor, &ctx, "Add", egui::PointerButton::Primary);
    assert_eq!(
        editor.explorer.folders.roots,
        vec![root.clone()],
        "{:?}",
        editor.error
    );
    assert_eq!(
        crate::storage::read_settings(&settings)
            .unwrap()
            .database_folders,
        vec![root.clone()]
    );
    click_label(
        &mut editor,
        &ctx,
        &root.display().to_string(),
        egui::PointerButton::Secondary,
    );
    click_label(
        &mut editor,
        &ctx,
        "Remove folder",
        egui::PointerButton::Primary,
    );
    assert!(editor.explorer.folders.roots.is_empty());
    assert!(
        crate::storage::read_settings(&settings)
            .unwrap()
            .database_folders
            .is_empty()
    );
    assert!(root.is_dir());
}

#[test]
fn folders_explorer_browses_and_imports_nested_database_files() {
    use crate::editor::explorer::SidebarTab;
    use er_diagrams::test_support::editor::explorer_folders::read_directory;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("databases");
    let nested = root.join("nested");
    std::fs::create_dir_all(&nested).unwrap();
    let db = nested.join("example.SQLITE3");
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch("CREATE TABLE example (id INTEGER PRIMARY KEY);")
        .unwrap();
    std::fs::write(root.join("not-a-database.txt"), "ignore").unwrap();
    let settings = dir.path().join("settings.json");
    let mut saved = crate::storage::read_settings(&settings).unwrap();
    saved.database_folders.push(root.clone());
    crate::storage::write_settings(&settings, &saved).unwrap();
    let mut editor = Editor::new(Ok(settings.clone()));
    assert_eq!(editor.explorer.folders.roots, vec![root.clone()]);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let entries = read_directory(&root, &registry).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].path, nested);
    assert_eq!(entries[0].dbms, None);
    let entries = read_directory(&nested, &registry).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].dbms, Some(Dbms::Sqlite));
    assert!(read_directory(&root.join("missing"), &registry).is_err());

    editor.explorer.sidebar_tab = SidebarTab::Folders;
    let ctx = egui::Context::default();
    ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
    let wait_for = |editor: &mut Editor, label: &str| {
        for _ in 0..200 {
            let output = ui_frame(editor, &ctx, vec![]);
            if let Some(pos) = find_text(&output, label) {
                return pos;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("missing folder explorer label: {label}");
    };
    let nested_pos = wait_for(&mut editor, "nested");
    pointer_click(&mut editor, &ctx, nested_pos, egui::PointerButton::Primary);
    let file_pos = wait_for(&mut editor, "example.SQLITE3 (SQLite)");
    pointer_click(&mut editor, &ctx, file_pos, egui::PointerButton::Secondary);
    let create = wait_for(&mut editor, "Create diagram");
    pointer_click(&mut editor, &ctx, create, egui::PointerButton::Primary);
    for _ in 0..200 {
        ui_frame(&mut editor, &ctx, vec![]);
        if editor.database_preview.is_some() || editor.error.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(editor.error.is_none(), "{:?}", editor.error);
    assert!(editor.database_preview.is_some());
    assert!(matches!(
        editor.explorer.pending_source,
        Some(DatabaseSource::Sqlite { .. })
    ));
}

#[test]
fn close_model_context_menu_removes_saved_model_and_reindexes_open_state() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.add_table();
    let schema = Schema {
        tables: editor.diagram.tables.clone(),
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
    for name in ["First model", "Second model"] {
        editor.diagram.models.push(ImportedModels {
            name: name.into(),
            logical: schema.clone(),
            physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
                schema: schema.clone(),
                dbms: Some(Dbms::Sqlite),
                presentation: Default::default(),
                actuals: vec![],
            }],
        });
    }
    editor.open_physical(1, 0);
    editor
        .save_diagram(&dir.path().join("diagram.json"))
        .unwrap();
    editor.reset_history();
    let ctx = egui::Context::default();
    ui_frame(&mut editor, &ctx, vec![]);
    let output = ui_frame(&mut editor, &ctx, vec![]);
    let node = find_text(&output, "First model").unwrap();
    pointer_click(&mut editor, &ctx, node, egui::PointerButton::Secondary);
    let output = ui_frame(&mut editor, &ctx, vec![]);
    pointer_click(
        &mut editor,
        &ctx,
        find_text(&output, "Close").unwrap(),
        egui::PointerButton::Primary,
    );
    assert!(editor.explorer.close_model_confirmation.is_none());
    assert_eq!(editor.diagram.models.len(), 1);
    assert_eq!(editor.diagram.models[0].name, "Second model");
    assert!(editor.physical_editors.contains_key(&(0, 0)));
    assert_eq!(editor.diagram.tables.len(), 1);
    editor.undo();
    assert_eq!(editor.diagram.models.len(), 2);
    assert!(editor.physical_editors.contains_key(&(1, 0)));
    editor.redo();
    assert_eq!(editor.diagram.models.len(), 1);
    assert!(editor.physical_editors.contains_key(&(0, 0)));
    editor.request_close_model(0).unwrap();
    assert_eq!(editor.explorer.close_model_confirmation, Some(0));
    assert_eq!(editor.diagram.models.len(), 1);
    ui_frame(&mut editor, &ctx, vec![]);
    let output = ui_frame(&mut editor, &ctx, vec![]);
    let cancel = find_text(&output, "Cancel").unwrap();
    pointer_click(&mut editor, &ctx, cancel, egui::PointerButton::Primary);
    assert!(editor.explorer.close_model_confirmation.is_none());
    assert_eq!(editor.diagram.models.len(), 1);
    editor.request_close_model(0).unwrap();
    ui_frame(&mut editor, &ctx, vec![]);
    let output = ui_frame(&mut editor, &ctx, vec![]);
    let close = find_text(&output, "Close model").unwrap();
    pointer_click(&mut editor, &ctx, close, egui::PointerButton::Primary);
    assert!(editor.diagram.models.is_empty());
    let path = dir.path().join("diagram.json");
    editor.save_diagram(&path).unwrap();
    editor.open_diagram(&path).unwrap();
    assert!(editor.diagram.models.is_empty());
    assert_eq!(editor.diagram.tables.len(), 1);
}

#[test]
fn index_folders_follow_configuration_and_index_selection_opens_shared_details() {
    use crate::ddl::metadata::{FullTextDefinition, IndexDefinition, TableDefinition};
    use crate::storage::IndexFolderPlacement;
    let mut diagram = Diagram::new();
    let id = diagram.add_table();
    let table = &mut diagram.tables[0];
    table.name = "dbo.Example".into();
    table.columns[0].name = "Id".into();
    table.native = Some(TableDefinition {
        original_columns: table.columns.clone(),
        indexes: vec![IndexDefinition {
            name: "IX_Example".into(),
            kind: "NONCLUSTERED".into(),
            columns: vec![("Id".into(), true)],
            ..Default::default()
        }],
        fulltext: Some(FullTextDefinition::default()),
        ..Default::default()
    });
    let schema = Schema {
        tables: diagram.tables,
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
    for (placement, expected) in [
        (IndexFolderPlacement::Both, 2),
        (IndexFolderPlacement::UnderTables, 1),
        (IndexFolderPlacement::BesideTables, 1),
    ] {
        for kind in [
            ModelKind::Physical(0),
            ModelKind::Actual(DatabaseSource::Sqlite {
                path: "example.db".into(),
            }),
            ModelKind::Logical,
        ] {
            let ctx = egui::Context::default();
            ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
            let selected = None;
            let mut rename = None;
            let mut frame = || {
                crate::editor::test_frame(
                    &ctx,
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1200.0, 900.0),
                        )),
                        ..Default::default()
                    },
                    |root| {
                        egui::CentralPanel::default().show(root, |ui| {
                            // Expand the table and both folder locations without relying on pointer geometry.
                            for part in [
                                SchemaNode::Table(TableLocation::Tables, id),
                                SchemaNode::Indexes(None),
                                SchemaNode::Indexes(Some(id)),
                            ] {
                                egui::collapsing_header::CollapsingState::load_with_default_open(
                                    ui.ctx(),
                                    ui.make_persistent_id(Node::Schema(0, kind.clone(), part)),
                                    true,
                                )
                                .store(ui.ctx());
                            }
                            let mut tree = TreeState {
                                index_folder_placement: placement,
                                selected: &selected,
                                rename: &mut rename,
                                clicked: None,
                                commit: None,
                                script_tables: None,
                                create_duckdb: None,
                                script_object: None,
                                open_view: None,
                                diagram_view: None,
                                registry: crate::registry(),
                            };
                            if kind != ModelKind::Logical && placement.beside_tables() {
                                indexes::folder(ui, &mut tree, 0, &kind, &schema.tables, None);
                            }
                            table_rows(
                                ui,
                                &mut tree,
                                0,
                                &kind,
                                schema.tables.iter().collect(),
                                &[],
                                TableLocation::Tables,
                                None,
                            );
                        });
                    },
                )
            };
            let _ = frame();
            let output = frame();
            fn count_text(shape: &egui::Shape, text: &str) -> usize {
                match shape {
                    egui::Shape::Text(value) => usize::from(value.galley.text().trim() == text),
                    egui::Shape::Vec(values) => {
                        values.iter().map(|shape| count_text(shape, text)).sum()
                    }
                    _ => 0,
                }
            }
            let count = output
                .shapes
                .iter()
                .map(|shape| count_text(&shape.shape, "Indexes (2)"))
                .sum::<usize>();
            assert_eq!(
                count,
                if kind == ModelKind::Logical {
                    0
                } else {
                    expected
                },
                "{placement:?} {kind:?}"
            );
            let ctx = egui::Context::default();
            let mut frame = || {
                crate::editor::test_frame(
                    &ctx,
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1200.0, 900.0),
                        )),
                        ..Default::default()
                    },
                    |root| {
                        egui::CentralPanel::default().show(root, |ui| {
                            let mut tree = TreeState {
                                index_folder_placement: placement,
                                selected: &selected,
                                rename: &mut rename,
                                clicked: None,
                                commit: None,
                                script_tables: None,
                                create_duckdb: None,
                                script_object: None,
                                open_view: None,
                                diagram_view: None,
                                registry: crate::registry(),
                            };
                            schema_tree(ui, &mut tree, 0, kind.clone(), &schema, &[], None);
                        });
                    },
                )
            };
            let _ = frame();
            let output = frame();
            assert_eq!(
                find_text(&output, "Indexes (2)").is_some(),
                kind != ModelKind::Logical && placement.beside_tables(),
                "Schema-level folder: {placement:?} {kind:?}"
            );
        }
    }
    let ctx = egui::Context::default();
    let mut valid = false;
    let output = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
        egui::CentralPanel::default().show(root, |ui| {
            valid = indexes::inspect_index(ui, &schema, id, Some("IX_Example"));
        });
    });
    assert!(valid);
    assert!(find_text(&output, "Columns: Id DESC").is_some());
    crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
        egui::CentralPanel::default().show(root, |ui| {
            assert!(indexes::inspect_index(ui, &schema, id, None));
            assert!(!indexes::inspect_index(ui, &schema, id, Some("Removed")));
        });
    });
}

#[test]
fn physical_table_inspector_uses_native_grid_and_its_own_selection() {
    let mut editor = Editor::new(Err("no settings".into()));
    let id = editor.diagram.add_table();
    let logical_name = editor.diagram.tables[0].name.clone();
    let mut schema = Schema {
        tables: editor.diagram.tables.clone(),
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
    schema.tables[0].name = "physical_only".into();
    schema.tables[0].columns[0].data_type = "int".into();
    editor.diagram.models.push(ImportedModels {
        name: "model".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            schema,
            dbms: Some(Dbms::SqlServer),
            presentation: Default::default(),
            actuals: vec![],
        }],
    });
    editor.open_physical(0, 0);
    editor.explorer.selection = Some(Node::Schema(
        0,
        ModelKind::Physical(0),
        SchemaNode::Table(TableLocation::Tables, id),
    ));
    let ctx = egui::Context::default();
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "Native type").is_some());
    assert!(find_text(&output, "Model: model").is_some());
    assert!(find_text(&output, "Physical design (SQL Server)").is_some());
    assert!(
        find_text(
            &output,
            "Showing the explorer's physical selection, not the logical canvas."
        )
        .is_none()
    );
    assert!(find_text(&output, "Remove").is_none());
    assert_eq!(editor.physical_editors[&(0, 0)].selected, Some(id));
    assert_eq!(editor.diagram.tables[0].name, logical_name);
    editor.active_tab = DesignTab::Logical;
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(
        find_text(
            &output,
            "Showing the explorer's physical selection, not the logical canvas."
        )
        .is_some()
    );
    assert!(find_text(&output, "Physical design (SQL Server)").is_some());
    assert!(find_text(&output, "Native type").is_some());
    editor.active_tab = DesignTab::Physical(0, 0);
    editor.clear_explorer_selection();
    let output = crate::editor::test_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0))),
            ..Default::default()
        },
        |root| editor.show_active_tab(root),
    );
    assert!(find_text(&output, "Native type").is_some());
}

#[test]
fn actual_table_inspector_is_read_only_even_when_logical_table_has_the_same_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Err("no settings".into()));
    let id = editor.diagram.add_table();
    let schema = Schema {
        tables: editor.diagram.tables.clone(),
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
    let source = DatabaseSource::Sqlite {
        path: dir.path().join("actual.db"),
    };
    editor.diagram.models.push(ImportedModels {
        name: "model".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            schema: schema.clone(),
            dbms: Some(Dbms::Sqlite),
            presentation: Default::default(),
            actuals: vec![ActualDatabase {
                name: "actual".into(),
                source: source.clone(),
            }],
        }],
    });
    editor.explorer.live.insert((0, source.clone()), schema);
    editor.selected = Some(id);
    editor.selected_tables.insert(id);
    editor.explorer.selection = Some(Node::Schema(
        0,
        ModelKind::Actual(source),
        SchemaNode::Table(TableLocation::Tables, id),
    ));
    let before = serde_json::to_string(&editor.diagram).unwrap();
    let ctx = egui::Context::default();
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "Read-only database metadata").is_some());
    assert!(find_text(&output, "Allow nulls").is_some());
    for label in [
        "Remove",
        "Delete table",
        "+ Add column",
        "+ Add relationship",
    ] {
        assert!(find_text(&output, label).is_none(), "{label}");
    }
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
}

#[test]
fn actual_table_row_count_is_background_refreshed_and_shown_in_inspector() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("actual.db");
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE example (id INTEGER); INSERT INTO example VALUES (1), (2), (3);",
        )
        .unwrap();
    let mut editor = Editor::new(Err("no settings".into()));
    let id = editor.diagram.add_table();
    editor.diagram.tables[0].name = "example".into();
    let schema = Schema {
        tables: editor.diagram.tables.clone(),
        relationships: vec![],
        procedures: vec![],
        functions: vec![],
        sequences: vec![],
        synonyms: vec![],
        catalog: Default::default(),
        views: vec![],
        refresh_baseline: None,
        island_names: vec![],
    };
    let source = DatabaseSource::Sqlite { path };
    let mut empty = schema.clone();
    empty.tables.clear();
    editor.diagram.models.push(ImportedModels {
        name: "model".into(),
        logical: empty.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            schema: empty,
            dbms: Some(Dbms::Sqlite),
            presentation: Default::default(),
            actuals: vec![ActualDatabase {
                name: "actual".into(),
                source: source.clone(),
            }],
        }],
    });
    editor.explorer.live.insert((0, source.clone()), schema);
    let node = Node::Schema(
        0,
        ModelKind::Actual(source),
        SchemaNode::Table(TableLocation::Tables, id),
    );
    let ctx = egui::Context::default();
    ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
    click_label(&mut editor, &ctx, "example", egui::PointerButton::Primary);
    assert_eq!(editor.explorer.selection.as_ref(), Some(&node));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while editor.explorer.row_count.result.is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
        editor.poll_row_count(&ctx);
    }
    assert_eq!(editor.explorer.row_count.result, Some(Ok(3)));
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "example (3)").is_some());

    connection
        .execute("INSERT INTO example VALUES (4)", [])
        .unwrap();
    editor.select_row_count(&node);
    editor.poll_row_count(&ctx);
    while editor.explorer.row_count.result.is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
        editor.poll_row_count(&ctx);
    }
    assert_eq!(editor.explorer.row_count.result, Some(Ok(4)));

    let mut previous = editor.explorer.row_count.selected.clone().unwrap();
    previous.table = "previous selection".into();
    let (sender, receiver) = std::sync::mpsc::channel();
    sender.send(Ok(999)).unwrap();
    editor.explorer.row_count.worker = Some(crate::editor::explorer::RowCountWorker {
        key: previous,
        receiver,
    });
    editor.select_row_count(&node);
    editor.poll_row_count(&ctx);
    assert_ne!(editor.explorer.row_count.result, Some(Ok(999)));
    while editor.explorer.row_count.result.is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
        editor.poll_row_count(&ctx);
    }
    assert_eq!(editor.explorer.row_count.result, Some(Ok(4)));

    connection.execute("DROP TABLE example", []).unwrap();
    editor.select_row_count(&node);
    editor.poll_row_count(&ctx);
    while editor.explorer.row_count.result.is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
        editor.poll_row_count(&ctx);
    }
    assert!(matches!(editor.explorer.row_count.result, Some(Err(_))));
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "example (count unavailable)").is_some());
    assert!(find_text(&output, "Click the table again to retry.").is_some());
}

#[test]
fn duckdb_row_counts_use_separate_table_identity_in_the_worker() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("counts.duckdb");
    let connection = duckdb::Connection::open(&path).unwrap();
    connection.execute_batch(
        "CREATE SCHEMA \"odd.schema\";
         CREATE SCHEMA odd;
         CREATE SCHEMA \"quote\"\"schema\";
         CREATE TABLE \"odd.schema\".item (id INTEGER);
         CREATE TABLE odd.\"schema.item\" (id INTEGER);
         CREATE TABLE \"quote\"\"schema\".\"a\"\"b\" (id INTEGER);
         CREATE TABLE \"no.schema\" (id INTEGER);
         INSERT INTO \"odd.schema\".item VALUES (1);
         INSERT INTO odd.\"schema.item\" VALUES (1), (2);
         INSERT INTO \"quote\"\"schema\".\"a\"\"b\" VALUES (1), (2), (3);
         INSERT INTO \"no.schema\" VALUES (1), (2), (3), (4);",
    ).unwrap();
    drop(connection);
    let mut editor = Editor::new(Err("no settings".into()));
    let mut tables = Vec::new();
    for (schema, name) in [
        (Some("odd.schema"), "item"),
        (Some("odd"), "schema.item"),
        (Some("quote\"schema"), "a\"b"),
        (None, "no.schema"),
    ] {
        editor.diagram.add_table();
        let table = editor.diagram.tables.last_mut().unwrap();
        table.schema_name = schema.map(str::to_owned);
        table.name = name.into();
        tables.push(table.clone());
    }
    let schema = Schema {
        tables,
        relationships: vec![],
        procedures: vec![],
        functions: vec![],
        sequences: vec![],
        synonyms: vec![],
        catalog: Default::default(),
        views: vec![],
        refresh_baseline: None,
        island_names: vec![],
    };
    let source = DatabaseSource::DuckDb { path };
    let mut empty = schema.clone();
    empty.tables.clear();
    editor.diagram.models.push(ImportedModels {
        name: "model".into(),
        logical: empty.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            schema: empty,
            dbms: Some(Dbms::DuckDb),
            presentation: Default::default(),
            actuals: vec![ActualDatabase {
                name: "actual".into(),
                source: source.clone(),
            }],
        }],
    });
    let ids: Vec<_> = schema.tables.iter().map(|table| table.id).collect();
    editor.explorer.live.insert((0, source.clone()), schema);
    let ctx = egui::Context::default();
    for (id, count) in ids.into_iter().zip(1..=4) {
        let node = Node::Schema(
            0,
            ModelKind::Actual(source.clone()),
            SchemaNode::Table(TableLocation::Tables, id),
        );
        editor.explorer.selection = Some(node.clone());
        editor.select_row_count(&node);
        editor.poll_row_count(&ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while editor.explorer.row_count.result.is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
            editor.poll_row_count(&ctx);
        }
        assert_eq!(editor.explorer.row_count.result, Some(Ok(count)));
    }
}

#[test]
fn restored_refresh_failure_is_nonblocking_and_retains_saved_work() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.add_table();
    let schema = Schema {
        tables: editor.diagram.tables.clone(),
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
    let source = DatabaseSource::Sqlite {
        path: dir.path().join("unavailable.db"),
    };
    editor.diagram.models.push(ImportedModels {
        name: "Saved design".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            schema,
            presentation: Default::default(),
            dbms: Some(Dbms::Sqlite),
            actuals: vec![ActualDatabase {
                name: "Unavailable".into(),
                source: source.clone(),
            }],
        }],
    });
    let before = serde_json::to_string(&editor.diagram).unwrap();
    let key = (0, source);
    let (sender, receiver) = mpsc::channel();
    editor.explorer.worker = Some(receiver);
    editor.explorer.worker_key = Some(key.clone());
    sender
        .send((
            key.clone(),
            Err("No such host is known. (os error 11001)".into()),
        ))
        .unwrap();
    let ctx = egui::Context::default();
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(editor.error.is_none());
    assert!(editor.explorer.refresh_errors[&key].contains("11001"));
    assert!(find_text(&output, "Database refresh failed").is_some());
    assert!(find_text(&output, "Retry refresh").is_some());
    assert_eq!(before, serde_json::to_string(&editor.diagram).unwrap());
    let (sender, receiver) = mpsc::channel();
    editor.explorer.worker = Some(receiver);
    editor.explorer.worker_key = Some(key.clone());
    let schema = editor.diagram.models[0].physical_models[0].schema.clone();
    sender
        .send((key.clone(), Ok((schema.clone(), schema, None))))
        .unwrap();
    ui_frame(&mut editor, &ctx, vec![]);
    assert!(!editor.explorer.refresh_errors.contains_key(&key));
    assert!(editor.error.is_none());
}

#[test]
fn views_import_persist_survive_physical_sync_and_open_offline() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("views.db");
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE items (id INTEGER PRIMARY KEY);
            CREATE VIEW item_view AS SELECT id FROM items;",
        )
        .unwrap();
    let preview = crate::dbms::sqlite::import::infer_file(&path).unwrap();
    let schema = physical_schema(&preview).unwrap();
    assert_eq!(schema.views.len(), 1);
    assert_eq!(schema.views[0].name, "item_view");
    assert_eq!(schema.tables.len(), 1);
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: Schema::from_plan(&preview.plan().unwrap()),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            presentation: Default::default(),
            schema,
            dbms: Some(Dbms::Sqlite),
            actuals: vec![],
        }],
    });
    editor.open_physical(0, 0);
    editor.sync_physical(0, 0, false);
    let saved = dir.path().join("diagram.json");
    crate::storage::save_diagram(&saved, &editor.diagram).unwrap();
    editor.open_diagram(&saved).unwrap();
    assert_eq!(
        editor.diagram.models[0].physical_models[0]
            .schema
            .views
            .len(),
        1
    );
    let ctx = egui::Context::default();
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "Views (1)").is_some());
    let mut arrow = text_left(&output, "Views (1)").unwrap();
    arrow.x -= 13.0;
    pointer_click(&mut editor, &ctx, arrow, egui::PointerButton::Primary);
    for _ in 0..20 {
        ui_frame(&mut editor, &ctx, vec![]);
    }
    click_label(
        &mut editor,
        &ctx,
        "item_view",
        egui::PointerButton::Secondary,
    );
    click_label(
        &mut editor,
        &ctx,
        "Open definition",
        egui::PointerButton::Primary,
    );
    let DesignTab::Query(id) = editor.active_tab else {
        panic!("view definition not selected")
    };
    assert_eq!(
        editor.queries.sql(id),
        "CREATE VIEW item_view AS SELECT id FROM items"
    );
    click_label(
        &mut editor,
        &ctx,
        "item_view",
        egui::PointerButton::Secondary,
    );
    click_label(
        &mut editor,
        &ctx,
        "Open as diagram",
        egui::PointerButton::Primary,
    );
    let DesignTab::ViewDiagram(id) = editor.active_tab else {
        panic!("view diagram not selected")
    };
    assert_eq!(
        editor.view_diagrams[&id].editor.diagram.tables[0].name,
        "items"
    );
    connection
        .execute_batch("DROP VIEW item_view; CREATE VIEW fresh_view AS SELECT id FROM items;")
        .unwrap();
    let actual = physical_schema(&crate::dbms::sqlite::import::infer_file(&path).unwrap()).unwrap();
    assert_eq!(actual.views[0].name, "fresh_view");
    assert_eq!(
        editor.diagram.models[0].physical_models[0].schema.views[0].name,
        "item_view"
    );
}

#[test]
fn structured_views_have_distinct_explorer_nodes_and_open_by_identity() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("views.db");
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection.execute_batch("CREATE TABLE items (id INTEGER PRIMARY KEY);").unwrap();
    let mut schema = physical_schema(&crate::dbms::sqlite::import::infer_file(&path).unwrap()).unwrap();
    for (schema_name, name) in [("odd.schema", "item"), ("odd", "schema.item")] {
        schema.views.push(crate::diagram::models::DatabaseView {
            schema_name: Some(schema_name.into()),
            name: name.into(),
            definition: Some("CREATE VIEW placeholder AS SELECT id FROM items".into()),
            postgres_materialized: None, sql_server: None,
            triggers: Vec::new(),
        });
    }
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            schema,
            dbms: Some(Dbms::Sqlite),
            presentation: Default::default(),
            actuals: Vec::new(),
        }],
    });
    editor.open_physical(0, 0);
    let ctx = egui::Context::default();
    let output = ui_frame(&mut editor, &ctx, vec![]);
    let mut arrow = text_left(&output, "Views (2)").unwrap();
    arrow.x -= 13.0;
    pointer_click(&mut editor, &ctx, arrow, egui::PointerButton::Primary);
    for _ in 0..20 { ui_frame(&mut editor, &ctx, vec![]); }
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "\"odd.schema\".item").is_some());
    assert!(find_text(&output, "odd.\"schema.item\"").is_some());
    click_label(&mut editor, &ctx, "\"odd.schema\".item", egui::PointerButton::Primary);
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "Schema: odd.schema").is_some());
    assert!(find_text(&output, "View name: item").is_some());
    click_label(&mut editor, &ctx, "odd.\"schema.item\"", egui::PointerButton::Primary);
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "Schema: odd").is_some());
    assert!(find_text(&output, "View name: schema.item").is_some());
    assert!(editor.open_view_definition(0, ModelKind::Physical(0), "item")
        .unwrap_err().contains("no longer exists"));
    assert!(editor.open_view_diagram(0, ModelKind::Physical(0), "item")
        .unwrap_err().contains("no longer exists"));
    let first = crate::diagram::models::ViewIdentity { schema_name: Some("odd.schema".into()), name: "item".into() };
    let second = crate::diagram::models::ViewIdentity { schema_name: Some("odd".into()), name: "schema.item".into() };
    editor.open_view_definition_identity(0, ModelKind::Physical(0), &first).unwrap();
    editor.open_view_definition_identity(0, ModelKind::Physical(0), &second).unwrap();
}

#[test]
fn duckdb_dotted_view_designer_selects_and_saves_exact_identity() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dotted.duckdb");
    let connection = duckdb::Connection::open(&path).unwrap();
    connection.execute_batch(
        "CREATE SCHEMA \"odd.schema\";
         CREATE SCHEMA odd;
         CREATE TABLE \"odd.schema\".base (id INTEGER);
         CREATE TABLE odd.\"schema.base\" (id INTEGER);
         CREATE VIEW \"odd.schema\".item AS SELECT id FROM \"odd.schema\".base;
         CREATE VIEW odd.\"schema.item\" AS SELECT id FROM odd.\"schema.base\";
         CREATE VIEW \"odd.schema\".nested AS SELECT id FROM \"odd.schema\".item;"
    ).unwrap();
    drop(connection);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = registry.get(Dbms::DuckDb).file_source(path).unwrap();
    let preview = registry.read_source(&source, None).unwrap();
    let schema = physical_schema(&preview).unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(), logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            schema, dbms: Some(Dbms::DuckDb), presentation: Default::default(), actuals: Vec::new(),
        }],
    });
    let first = crate::diagram::models::ViewIdentity { schema_name: Some("odd.schema".into()), name: "item".into() };
    let second = crate::diagram::models::ViewIdentity { schema_name: Some("odd".into()), name: "schema.item".into() };
    let nested = crate::diagram::models::ViewIdentity { schema_name: Some("odd.schema".into()), name: "nested".into() };
    editor.open_view_diagram_identity(0, ModelKind::Physical(0), &nested).unwrap();
    let DesignTab::ViewDiagram(nested_id) = editor.active_tab else { panic!("no nested designer") };
    assert_eq!(editor.view_diagrams[&nested_id].editor.diagram.tables.len(), 1);
    assert_eq!(editor.view_diagrams[&nested_id].editor.diagram.tables[0].schema_name.as_deref(), Some("odd.schema"));

    editor.open_view_diagram_identity(0, ModelKind::Physical(0), &second).unwrap();
    let DesignTab::ViewDiagram(second_id) = editor.active_tab else { panic!("no designer") };
    assert_eq!(editor.view_diagrams[&second_id].editor.diagram.tables[0].schema_name.as_deref(), Some("odd"));
    let original_first = editor.diagram.models[0].physical_models[0].schema.views.iter()
        .find(|view| view.identity() == first).unwrap().definition.clone();
    let edited = "CREATE VIEW odd.\"schema.item\" AS SELECT id FROM odd.\"schema.base\" WHERE id > 0";
    editor.view_diagrams.get_mut(&second_id).unwrap().sql =
        "CREATE VIEW \"odd.schema\".item AS SELECT id FROM odd.\"schema.base\"".into();
    assert!(editor.save_view_sql(second_id).unwrap_err().contains("not the view"));
    editor.view_diagrams.get_mut(&second_id).unwrap().sql = edited.into();
    editor.apply_view_sql(second_id).unwrap();
    editor.save_view_sql(second_id).unwrap();
    let views = &editor.diagram.models[0].physical_models[0].schema.views;
    assert_eq!(views.iter().find(|view| view.identity() == first).unwrap().definition, original_first);
    assert_eq!(views.iter().find(|view| view.identity() == second).unwrap().definition.as_deref(), Some(edited));
    let file = dir.path().join("diagram.json");
    crate::storage::save_diagram(&file, &editor.diagram).unwrap();
    let restored = crate::storage::load_diagram(&file).unwrap();
    let restored_views = &restored.models[0].physical_models[0].schema.views;
    assert_eq!(restored_views.iter().find(|view| view.identity() == second).unwrap().definition.as_deref(), Some(edited));
}

#[test]
fn sql_server_dotted_views_open_diagram_edit_and_save_by_identity() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = object_scripting_editor();
    let schema = &mut editor.diagram.models[0].physical_models[0].schema;
    schema.tables[0].schema_name = Some("odd.schema".into());
    schema.tables[0].name = "base".into();
    schema.tables[1].schema_name = Some("odd".into());
    schema.tables[1].name = "schema.base".into();
    schema.views = vec![
        crate::dbms::sql_server::import::view_from_catalog(
            "odd.schema", "item",
            Some("CREATE VIEW [odd.schema].item AS SELECT ID FROM [odd.schema].base".into()),
        ),
        crate::dbms::sql_server::import::view_from_catalog(
            "odd", "schema.item",
            Some("CREATE VIEW odd.[schema.item] AS SELECT ID FROM odd.[schema.base]".into()),
        ),
        crate::dbms::sql_server::import::view_from_catalog(
            "odd.schema", "nested",
            Some("CREATE VIEW [odd.schema].nested AS SELECT ID FROM [odd.schema].item".into()),
        ),
    ];
    let identity = |schema: &str, name: &str| crate::diagram::models::ViewIdentity {
        schema_name: Some(schema.into()), name: name.into(),
    };
    let first = identity("odd.schema", "item");
    let second = identity("odd", "schema.item");
    let nested = identity("odd.schema", "nested");
    editor.open_view_diagram_identity(0, ModelKind::Physical(0), &nested).unwrap();
    let DesignTab::ViewDiagram(nested_id) = editor.active_tab else { panic!("no nested designer") };
    assert_eq!(editor.view_diagrams[&nested_id].editor.diagram.tables[0].schema_name.as_deref(), Some("odd.schema"));
    editor.open_view_definition_identity(0, ModelKind::Physical(0), &second).unwrap();
    let DesignTab::Query(query) = editor.active_tab else { panic!("no definition query") };
    assert!(editor.queries.sql(query).contains("odd.[schema.base]"));
    editor.open_view_diagram_identity(0, ModelKind::Physical(0), &second).unwrap();
    let DesignTab::ViewDiagram(id) = editor.active_tab else { panic!("no designer") };
    assert_eq!(editor.view_diagrams[&id].editor.diagram.tables[0].schema_name.as_deref(), Some("odd"));
    let original = editor.diagram.models[0].physical_models[0].schema.views.iter()
        .find(|view| view.identity() == first).unwrap().definition.clone();
    editor.view_diagrams.get_mut(&id).unwrap().sql =
        "CREATE VIEW [odd.schema].item AS SELECT ID FROM odd.[schema.base]".into();
    assert!(editor.save_view_sql(id).unwrap_err().contains("not the view"));
    let edited = "ALTER VIEW odd.[schema.item] AS SELECT ID FROM odd.[schema.base] WHERE ID > 0";
    editor.view_diagrams.get_mut(&id).unwrap().sql = edited.into();
    editor.apply_view_sql(id).unwrap();
    editor.save_view_sql(id).unwrap();
    let views = &editor.diagram.models[0].physical_models[0].schema.views;
    assert_eq!(views.iter().find(|view| view.identity() == first).unwrap().definition, original);
    assert_eq!(views.iter().find(|view| view.identity() == second).unwrap().definition.as_deref(), Some(edited));
    let file = dir.path().join("diagram.json");
    crate::storage::save_diagram(&file, &editor.diagram).unwrap();
    let restored = crate::storage::load_diagram(&file).unwrap();
    assert_eq!(restored.models[0].physical_models[0].schema.views.iter()
        .find(|view| view.identity() == second).unwrap().definition.as_deref(), Some(edited));
}

#[test]
fn postgres_dotted_views_open_edit_save_and_reopen_by_identity() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = object_scripting_editor();
    editor.diagram.models[0].physical_models[0].dbms = Some(Dbms::PostgreSql);
    let schema = &mut editor.diagram.models[0].physical_models[0].schema;
    schema.tables[0].schema_name = Some("odd.schema".into());
    schema.tables[0].name = "base".into();
    schema.tables[1].schema_name = Some("odd".into());
    schema.tables[1].name = "schema.base".into();
    schema.views = vec![
        crate::dbms::postgres::import::view_from_catalog("odd.schema", "item", false, true,
            Some("SELECT * FROM \"odd.schema\".base".into())),
        crate::dbms::postgres::import::view_from_catalog("odd", "schema.item", true, true,
            Some("SELECT * FROM odd.\"schema.base\"".into())),
        crate::dbms::postgres::import::view_from_catalog("odd.schema", "nested", false, true,
            Some("SELECT * FROM \"odd.schema\".item".into())),
    ];
    let identity = |schema: &str, name: &str| crate::diagram::models::ViewIdentity {
        schema_name: Some(schema.into()), name: name.into(),
    };
    let first = identity("odd.schema", "item");
    let second = identity("odd", "schema.item");
    let nested = identity("odd.schema", "nested");
    editor.open_view_diagram_identity(0, ModelKind::Physical(0), &nested).unwrap();
    let DesignTab::ViewDiagram(nested_id) = editor.active_tab else { panic!("no nested designer") };
    assert_eq!(editor.view_diagrams[&nested_id].editor.diagram.tables[0].schema_name.as_deref(), Some("odd.schema"));
    editor.open_view_diagram_identity(0, ModelKind::Physical(0), &second).unwrap();
    let DesignTab::ViewDiagram(id) = editor.active_tab else { panic!("no designer") };
    let original = editor.diagram.models[0].physical_models[0].schema.views.iter()
        .find(|view| view.identity() == first).unwrap().definition.clone();
    editor.view_diagrams.get_mut(&id).unwrap().sql =
        "CREATE MATERIALIZED VIEW \"odd.schema\".item AS SELECT * FROM odd.\"schema.base\"".into();
    assert!(editor.save_view_sql(id).unwrap_err().contains("not the modeled"));
    let edited = "CREATE MATERIALIZED VIEW odd.\"schema.item\" AS SELECT * FROM odd.\"schema.base\" WHERE 1 = 1";
    editor.view_diagrams.get_mut(&id).unwrap().sql = edited.into();
    editor.apply_view_sql(id).unwrap();
    editor.save_view_sql(id).unwrap();
    let views = &editor.diagram.models[0].physical_models[0].schema.views;
    assert_eq!(views.iter().find(|view| view.identity() == first).unwrap().definition, original);
    assert_eq!(views.iter().find(|view| view.identity() == second).unwrap().definition.as_deref(), Some(edited));
    let file = dir.path().join("diagram.json");
    crate::storage::save_diagram(&file, &editor.diagram).unwrap();
    let restored = crate::storage::load_diagram(&file).unwrap();
    assert_eq!(restored.models[0].physical_models[0].schema.views.iter()
        .find(|view| view.identity() == second).unwrap().definition.as_deref(), Some(edited));
    editor.open_view_diagram_identity(0, ModelKind::Physical(0), &second).unwrap();
    let DesignTab::ViewDiagram(reopened) = editor.active_tab else { panic!("no designer") };
    assert_eq!(editor.view_diagrams[&reopened].sql, edited);
}

#[test]
fn postgres_actual_view_designer_preserves_indexes_when_creating_model_view() {
    let mut editor = object_scripting_editor();
    let source = DatabaseSource::PostgreSql {
        profile_name: "test".into(), host: "localhost".into(), port: "5432".into(),
        database: "db".into(), ssl_mode: Default::default(), ca_file: String::new(),
        trust_server_certificate: false,
    };
    let physical = &mut editor.diagram.models[0].physical_models[0];
    physical.dbms = Some(Dbms::PostgreSql);
    physical.schema.views.clear();
    physical.actuals.push(ActualDatabase { name: "test".into(), source: source.clone() });
    let mut actual = physical.schema.clone();
    let mut view = crate::dbms::postgres::import::view_from_catalog(
        "dbo", "v", true, true, Some("SELECT * FROM dbo.\"First\"".into()),
    );
    view.postgres_materialized.as_mut().unwrap().indexes.push(crate::diagram::models::PostgresMaterializedIndex {
        name: "idx".into(), definition: Some("CREATE INDEX idx ON dbo.v USING btree (\"ID\")".into()),
        comment: None,
        tablespace: None, valid: true, ready: true, live: true,
    });
    let identity = view.identity();
    actual.views.push(view.clone());
    editor.explorer.live.insert((0, source.clone()), actual);
    editor.open_view_diagram_identity(0, ModelKind::Actual(source), &identity).unwrap();
    let DesignTab::ViewDiagram(id) = editor.active_tab else { panic!("no designer") };
    editor.save_view_sql(id).unwrap();
    assert!(editor.diagram.models[0].physical_models[0].schema.views[0] == view);
}

#[test]
fn view_diagrams_use_the_selected_model_or_actual_snapshot_without_connecting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("view_sources.db");
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE model_table (id INTEGER PRIMARY KEY);
            CREATE TABLE actual_table (id INTEGER PRIMARY KEY);
            CREATE VIEW example_view AS SELECT id FROM model_table;",
        )
        .unwrap();
    let schema = physical_schema(&crate::dbms::sqlite::import::infer_file(&path).unwrap()).unwrap();
    let source = DatabaseSource::Sqlite {
        path: dir.path().join("not_accessible.db"),
    };
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            schema: schema.clone(),
            dbms: Some(Dbms::Sqlite),
            presentation: Default::default(),
            actuals: vec![ActualDatabase {
                name: "Offline".into(),
                source: source.clone(),
            }],
        }],
    });
    let mut live = schema;
    live.views[0].definition =
        Some("CREATE VIEW example_view AS SELECT id FROM actual_table".into());
    editor.explorer.live.insert((0, source.clone()), live);
    let before = serde_json::to_value(&editor.diagram).unwrap();
    for (kind, expected, native) in [
        (ModelKind::Logical, "model_table", false),
        (ModelKind::Physical(0), "model_table", true),
        (ModelKind::Actual(source), "actual_table", true),
    ] {
        editor.open_view_diagram(0, kind, "example_view").unwrap();
        let DesignTab::ViewDiagram(id) = editor.active_tab else {
            panic!("no view diagram")
        };
        assert_eq!(editor.view_diagrams[&id].title, "Example: example_view");
        let child = &editor.view_diagrams[&id].editor;
        assert_eq!(child.diagram.tables.len(), 1);
        assert_eq!(child.diagram.tables[0].name, expected);
        assert_eq!(child.native_types, native);
    }
    assert_eq!(before, serde_json::to_value(&editor.diagram).unwrap());
    assert!(editor.explorer.worker.is_none());
    assert!(editor.queries.tabs().next().is_none());
    editor.diagram.models[0].physical_models[0].schema.views[0].definition = None;
    let count = editor.view_diagrams.len();
    assert!(
        editor
            .open_view_diagram(0, ModelKind::Physical(0), "example_view")
            .unwrap_err()
            .contains("VIEW DEFINITION")
    );
    assert_eq!(editor.view_diagrams.len(), count);
}

#[test]
fn view_designer_edits_apply_and_save_only_to_the_chosen_model() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("designer.db");
    let connection = rusqlite::Connection::open(&db).unwrap();
    connection.execute_batch("CREATE TABLE a (id INTEGER PRIMARY KEY); CREATE TABLE b (id INTEGER PRIMARY KEY); CREATE VIEW v AS SELECT id FROM a;").unwrap();
    let schema = physical_schema(&crate::dbms::sqlite::import::infer_file(&db).unwrap()).unwrap();
    let source = DatabaseSource::Sqlite { path: db };
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            schema: schema.clone(),
            dbms: Some(Dbms::Sqlite),
            presentation: Default::default(),
            actuals: vec![ActualDatabase {
                name: "Source".into(),
                source: source.clone(),
            }],
        }],
    });
    editor.explorer.live.insert((0, source.clone()), schema);
    editor
        .open_view_diagram(0, ModelKind::Actual(source.clone()), "v")
        .unwrap();
    let DesignTab::ViewDiagram(id) = editor.active_tab else {
        panic!("no designer")
    };
    let original = editor.diagram.models[0].logical.views[0].definition.clone();
    editor.view_diagrams.get_mut(&id).unwrap().sql = "CREATE VIEW v AS SELECT id FROM b".into();
    editor.apply_view_sql(id).unwrap();
    assert_eq!(editor.view_diagrams[&id].editor.diagram.tables[0].name, "b");
    assert_eq!(
        editor.diagram.models[0].physical_models[0].schema.views[0].definition,
        original
    );
    editor.reset_history();
    editor.save_view_sql(id).unwrap();
    assert_eq!(
        editor.diagram.models[0].logical.views[0].definition,
        original
    );
    assert_eq!(
        editor.diagram.models[0].physical_models[0].schema.views[0]
            .definition
            .as_deref(),
        Some("CREATE VIEW v AS SELECT id FROM b")
    );
    assert_eq!(
        editor.explorer.live[&(0, source)].views[0].definition,
        original
    );
    let sql: String = connection
        .query_row("SELECT sql FROM sqlite_schema WHERE name='v'", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert!(sql.contains("FROM a"));
    editor.undo();
    assert_eq!(
        editor.diagram.models[0].physical_models[0].schema.views[0].definition,
        original
    );
    editor.redo();
    let saved = dir.path().join("diagram.json");
    editor.save_diagram(&saved).unwrap();
    editor.open_diagram(&saved).unwrap();
    assert_eq!(
        editor.diagram.models[0].physical_models[0].schema.views[0]
            .definition
            .as_deref(),
        Some("CREATE VIEW v AS SELECT id FROM b")
    );
}

#[test]
fn view_designer_rejects_bad_sql_and_concurrent_changes_without_losing_edits() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("designer.db");
    let connection = rusqlite::Connection::open(&db).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE a (id INTEGER PRIMARY KEY); CREATE VIEW v AS SELECT id FROM a;",
        )
        .unwrap();
    let schema = physical_schema(&crate::dbms::sqlite::import::infer_file(&db).unwrap()).unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            schema,
            dbms: Some(Dbms::Sqlite),
            presentation: Default::default(),
            actuals: vec![],
        }],
    });
    editor
        .open_view_diagram(0, ModelKind::Physical(0), "v")
        .unwrap();
    let DesignTab::ViewDiagram(id) = editor.active_tab else {
        panic!("no designer")
    };
    editor.view_diagrams.get_mut(&id).unwrap().sql = "CREATE VIEW wrong AS SELECT id FROM a".into();
    assert!(
        editor
            .save_view_sql(id)
            .unwrap_err()
            .contains("not the view")
    );
    editor.view_diagrams.get_mut(&id).unwrap().sql =
        "CREATE VIEW v AS SELECT id FROM missing".into();
    assert!(editor.apply_view_sql(id).is_err());
    assert!(editor.save_view_sql(id).is_err());
    assert_eq!(editor.view_diagrams[&id].editor.diagram.tables[0].name, "a");
    assert!(
        editor
            .replacement_warnings()
            .iter()
            .any(|warning| warning.contains("view designer"))
    );
    editor.close_view_designer_with_confirmation(id, || false);
    assert!(editor.view_diagrams.contains_key(&id));
    editor.view_diagrams.get_mut(&id).unwrap().sql =
        "CREATE VIEW v AS SELECT id FROM a WHERE id > 0".into();
    editor.diagram.models[0].physical_models[0].schema.views[0].definition =
        Some("CREATE VIEW v AS SELECT 1".into());
    assert!(editor.save_view_sql(id).unwrap_err().contains("changed"));
    editor.close_view_designer_with_confirmation(id, || true);
    assert!(!editor.view_diagrams.contains_key(&id));
}

#[test]
fn view_designer_buttons_apply_and_save_the_edited_sql() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("designer.db");
    let connection = rusqlite::Connection::open(&db).unwrap();
    connection.execute_batch("CREATE TABLE a (id INTEGER PRIMARY KEY); CREATE TABLE b (id INTEGER PRIMARY KEY); CREATE VIEW v AS SELECT id FROM a;").unwrap();
    let schema = physical_schema(&crate::dbms::sqlite::import::infer_file(&db).unwrap()).unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            schema,
            dbms: Some(Dbms::Sqlite),
            presentation: Default::default(),
            actuals: vec![],
        }],
    });
    editor
        .open_view_diagram(0, ModelKind::Physical(0), "v")
        .unwrap();
    let DesignTab::ViewDiagram(id) = editor.active_tab else {
        panic!("no designer")
    };
    editor.view_diagrams.get_mut(&id).unwrap().sql = "CREATE VIEW v AS SELECT id FROM b".into();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0))),
                events,
                ..Default::default()
            },
            |root| editor.show_active_tab(root),
        )
    };
    for label in ["Update diagram", "Save to model"] {
        let output = frame(&mut editor, vec![]);
        let pos = find_text(&output, label).unwrap_or_else(|| panic!("missing {label}"));
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &mut editor,
            vec![egui::Event::PointerMoved(pos), button(true)],
        );
        frame(&mut editor, vec![button(false)]);
        assert!(editor.error.is_none());
    }
    assert_eq!(editor.view_diagrams[&id].editor.diagram.tables[0].name, "b");
    assert_eq!(
        editor.diagram.models[0].physical_models[0].schema.views[0]
            .definition
            .as_deref(),
        Some("CREATE VIEW v AS SELECT id FROM b")
    );
    assert_eq!(
        editor.view_diagrams[&id].sql,
        editor.view_diagrams[&id].saved_sql
    );
}

#[test]
fn actual_views_use_the_matching_source_and_missing_definitions_report_errors() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let source = DatabaseSource::SqlServer {
        profile_name: "saved".into(),
        host: "unreachable.invalid".into(),
        port: "1433".into(),
        database: "example".into(),
        windows_auth: false,
        ca_file: String::new(),
        trust_server_certificate: false,
    };
    let schema = Schema {
        tables: vec![],
        relationships: vec![],
        refresh_baseline: None,
        island_names: vec![],
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        views: vec![crate::diagram::models::DatabaseView {
            name: "dbo.MyView".into(),
            schema_name: None,
            definition: Some("CREATE VIEW dbo.MyView AS SELECT 1 AS ID;".into()),
            postgres_materialized: None, sql_server: None,
            triggers: Vec::new(),
        }],
    };
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: Schema {
            tables: vec![],
            relationships: vec![],
            procedures: Vec::new(),
            functions: Vec::new(),
            sequences: Vec::new(),
            synonyms: Vec::new(),
            catalog: Default::default(),
            views: vec![],
            refresh_baseline: None,
            island_names: vec![],
        },
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            presentation: Default::default(),
            schema: schema.clone(),
            dbms: Some(Dbms::SqlServer),
            actuals: vec![ActualDatabase {
                name: "example".into(),
                source: source.clone(),
            }],
        }],
    });
    editor.explorer.live.insert((0, source.clone()), schema);
    editor
        .open_view_definition(0, ModelKind::Actual(source.clone()), "dbo.MyView")
        .unwrap();
    assert_eq!(
        editor
            .queries
            .snapshot(dir.path().join("diagram.json"), editor.active_tab)
            .tabs[0]
            .source,
        Some(source.clone())
    );
    editor
        .explorer
        .live
        .get_mut(&(0, source.clone()))
        .unwrap()
        .views[0]
        .definition = None;
    let count = editor.queries.tabs().count();
    assert!(
        editor
            .open_view_definition(0, ModelKind::Actual(source), "dbo.MyView")
            .unwrap_err()
            .contains("VIEW DEFINITION")
    );
    assert_eq!(editor.queries.tabs().count(), count);
}

#[test]
fn actual_sql_server_labels_include_endpoint_and_preserve_display_name() {
    let mut actual = ActualDatabase {
        name: "AdventureWorks2025".into(),
        source: DatabaseSource::SqlServer {
            profile_name: "saved".into(),
            host: "Laurelin".into(),
            port: "1433".into(),
            database: "AdventureWorks2025".into(),
            windows_auth: false,
            ca_file: String::new(),
            trust_server_certificate: false,
        },
    };
    assert_eq!(
        actual_database_label(&actual),
        "Laurelin / AdventureWorks2025"
    );
    actual.name = "Production".into();
    assert_eq!(
        actual_database_label(&actual),
        "Production — Laurelin / AdventureWorks2025"
    );
    if let DatabaseSource::SqlServer { port, .. } = &mut actual.source {
        *port = "1444".into();
    }
    assert_eq!(
        actual_database_label(&actual),
        "Production — Laurelin:1444 / AdventureWorks2025"
    );
    assert_eq!(actual.name, "Production");
    actual.source = DatabaseSource::Sqlite {
        path: "example.db".into(),
    };
    assert_eq!(actual_database_label(&actual), "Production");
}

fn legacy_composite_fixture() -> (tempfile::TempDir, Schema, DatabaseSource) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.db");
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection.execute_batch(
            "CREATE TABLE parent (a INTEGER NOT NULL, b INTEGER NOT NULL, PRIMARY KEY (a, b));
             CREATE TABLE child (a INTEGER, b INTEGER, FOREIGN KEY (a, b) REFERENCES parent(a, b));"
        ).unwrap();
    drop(connection);
    let mut schema =
        physical_schema(&crate::dbms::sqlite::import::infer_file(&path).unwrap()).unwrap();
    for link in &mut schema.relationships {
        link.foreign_key = None;
    }
    (dir, schema, DatabaseSource::Sqlite { path })
}

#[test]
fn creation_text_recovers_legacy_composite_keys_without_changing_model() {
    let (dir, schema, source) = legacy_composite_fixture();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.models.push(ImportedModels {
        name: "source".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            dbms: Some(Dbms::Sqlite),
            schema: schema.clone(),
            presentation: Default::default(),
            actuals: vec![ActualDatabase {
                name: "source".into(),
                source,
            }],
        }],
    });
    editor.open_physical(0, 0);
    let before = editor.diagram.models[0].physical_models[0].schema.clone();
    let ctx = egui::Context::default();
    editor.generate_creation_text(0, 0, &ctx).unwrap();
    for _ in 0..400 {
        crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
            editor.show_creation_text(root.ctx())
        });
        if editor.explorer.creation_recovery.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        editor.explorer.creation_recovery.is_none(),
        "recovery did not finish"
    );
    assert!(editor.error.is_none(), "{:?}", editor.error);
    let DesignTab::Query(id) = editor.active_tab else {
        panic!("creation query not selected")
    };
    let text = editor.queries.sql(id);
    assert!(
        text.contains("FOREIGN KEY (a, b) REFERENCES parent (a, b)"),
        "{text}"
    );
    assert!(editor.diagram.models[0].physical_models[0].schema == before);
}

#[test]
fn legacy_recovery_rejects_partial_and_ambiguous_matches() {
    let (_dir, schema, source) = legacy_composite_fixture();
    let DatabaseSource::Sqlite { path } = source else {
        unreachable!()
    };
    let database =
        physical_schema(&crate::dbms::sqlite::import::infer_file(&path).unwrap()).unwrap();
    let mut partial = schema.clone();
    partial.relationships.pop();
    assert!(
        recover_foreign_keys(&partial, &database)
            .err()
            .unwrap()
            .contains("partially")
    );
    let mut ambiguous = schema;
    let mut duplicate = ambiguous.relationships[0].clone();
    duplicate.id += 1000;
    ambiguous.relationships.push(duplicate);
    assert!(
        recover_foreign_keys(&ambiguous, &database)
            .err()
            .unwrap()
            .contains("ambiguous")
    );
}

#[test]
fn foreign_key_recovery_distinguishes_structured_table_schemas() {
    let (_dir, mut model, source) = legacy_composite_fixture();
    let DatabaseSource::Sqlite { path } = source else { unreachable!() };
    let mut database =
        physical_schema(&crate::dbms::sqlite::import::infer_file(&path).unwrap()).unwrap();
    for (model_table, source_table) in model.tables.iter_mut().zip(&mut database.tables) {
        model_table.schema_name = Some("odd.schema".into());
        source_table.schema_name = Some("odd.schema".into());
    }
    let recovered = recover_foreign_keys(&model, &database).unwrap();
    assert!(recovered.relationships.iter().all(|link| link.foreign_key.is_some()));
    let child_id = model.relationships[0].from_table;
    model.tables.iter_mut().find(|table| table.id == child_id).unwrap().schema_name = Some("other".into());
    assert!(recover_foreign_keys(&model, &database)
        .err().unwrap().contains("does not contain matching foreign-key metadata"));
}

#[test]
fn recovery_discards_results_when_physical_model_changes() {
    let (dir, schema, source) = legacy_composite_fixture();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.models.push(ImportedModels {
        name: "source".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            dbms: Some(Dbms::Sqlite),
            schema: schema.clone(),
            presentation: Default::default(),
            actuals: vec![ActualDatabase {
                name: "source".into(),
                source,
            }],
        }],
    });
    let (sender, receiver) = mpsc::channel();
    editor.explorer.creation_recovery = Some(CreationRecovery {
        model: 0,
        physical: 0,
        schema,
        receiver,
    });
    editor.diagram.models[0].physical_models[0].schema.tables[0].name = "changed".into();
    sender.send(Ok("stale SQL".into())).unwrap();
    let ctx = egui::Context::default();
    crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
        editor.show_creation_text(root.ctx())
    });
    assert_eq!(editor.queries.tabs().count(), 0);
    assert!(editor.error.as_ref().unwrap().contains("changed"));
}

fn ui_frame(
    editor: &mut Editor,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    crate::editor::test_frame(
        ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0))),
            events,
            ..Default::default()
        },
        |root| {
            editor.show_explorer(root);
            egui::CentralPanel::default().show(root, |ui| editor.inspector(ui));
            editor.capture_history(ctx);
        },
    )
}

fn find_text(output: &egui::FullOutput, text: &str) -> Option<Pos2> {
    fn find(shape: &egui::Shape, text: &str) -> Option<Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text().trim() == text => {
                Some(t.pos + t.galley.size() / 2.0)
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, text)),
            _ => None,
        }
    }
    output.shapes.iter().find_map(|s| find(&s.shape, text))
}

fn visible_text(output: &egui::FullOutput, text: &str) -> bool {
    fn find(shape: &egui::Shape, clip: Rect, text: &str) -> bool {
        match shape {
            egui::Shape::Text(t) if t.galley.text().trim() == text =>
                clip.contains(t.pos) && clip.contains(t.pos + t.galley.size()),
            egui::Shape::Vec(shapes) => shapes.iter().any(|shape| find(shape, clip, text)),
            _ => false,
        }
    }
    output.shapes.iter().any(|shape| find(&shape.shape, shape.clip_rect, text))
}

fn text_left(output: &egui::FullOutput, text: &str) -> Option<Pos2> {
    fn find(shape: &egui::Shape, text: &str) -> Option<Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text().trim() == text => {
                Some(egui::pos2(t.pos.x, t.pos.y + t.galley.size().y / 2.0))
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, text)),
            _ => None,
        }
    }
    output.shapes.iter().find_map(|s| find(&s.shape, text))
}

fn pointer_click(editor: &mut Editor, ctx: &egui::Context, pos: Pos2, button: egui::PointerButton) {
    let event = |pressed| egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    ui_frame(
        editor,
        ctx,
        vec![egui::Event::PointerMoved(pos), event(true)],
    );
    ui_frame(editor, ctx, vec![event(false)]);
}

fn click_label(editor: &mut Editor, ctx: &egui::Context, text: &str, button: egui::PointerButton) {
    let output = ui_frame(editor, ctx, vec![]);
    let pos = find_text(&output, text).unwrap_or_else(|| panic!("missing label: {text}"));
    pointer_click(editor, ctx, pos, button);
}

fn key_event(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn physical_show_full_opens_only_its_own_tab_and_reopens_after_close() {
    let mut editor = Editor::new(Err("no settings".into()));
    editor.diagram.add_table();
    let schema = Schema {
        tables: editor.diagram.tables.clone(),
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
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            presentation: Default::default(),
            schema,
            dbms: Some(Dbms::Sqlite),
            actuals: vec![],
        }],
    });
    let logical = editor.diagram.tables.clone();
    let ctx = egui::Context::default();
    click_label(
        &mut editor,
        &ctx,
        "SQLite physical model",
        egui::PointerButton::Secondary,
    );
    click_label(&mut editor, &ctx, "Show full", egui::PointerButton::Primary);
    assert_eq!(editor.active_tab, DesignTab::Physical(0, 0));
    assert!(editor.diagram.tables == logical);
    editor.active_tab = DesignTab::Logical;
    click_label(
        &mut editor,
        &ctx,
        "SQLite physical model",
        egui::PointerButton::Secondary,
    );
    click_label(&mut editor, &ctx, "Show full", egui::PointerButton::Primary);
    assert_eq!(editor.active_tab, DesignTab::Logical);
    editor.close_design_tab(DesignTab::Physical(0, 0));
    click_label(
        &mut editor,
        &ctx,
        "SQLite physical model",
        egui::PointerButton::Secondary,
    );
    click_label(&mut editor, &ctx, "Show full", egui::PointerButton::Primary);
    assert_eq!(editor.active_tab, DesignTab::Physical(0, 0));
    assert!(editor.diagram.tables == logical);
}

#[test]
fn physical_context_menu_generates_text_from_its_edited_schema() {
    let mut editor = Editor::new(Err("no settings".into()));
    editor.diagram.add_table();
    let schema = Schema {
        tables: editor.diagram.tables.clone(),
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
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            presentation: Default::default(),
            schema,
            dbms: Some(Dbms::Sqlite),
            actuals: vec![],
        }],
    });
    editor.open_physical(0, 0);
    editor
        .physical_editors
        .get_mut(&(0, 0))
        .unwrap()
        .diagram
        .tables[0]
        .name = "Edited physical".into();
    editor.sync_physical(0, 0, false);
    let ctx = egui::Context::default();
    click_label(
        &mut editor,
        &ctx,
        "SQLite physical model",
        egui::PointerButton::Secondary,
    );
    click_label(
        &mut editor,
        &ctx,
        "Generate creation text",
        egui::PointerButton::Primary,
    );
    let DesignTab::Query(id) = editor.active_tab else {
        panic!("creation query not selected")
    };
    assert!(editor.queries.sql(id).contains("\"Edited physical\""));
    assert_eq!(editor.diagram.models[0].logical.tables[0].name, "table_1");
}

#[test]
fn object_table_context_menus_script_only_the_selected_physical_table_in_both_layouts() {
    for placement in [
        crate::storage::IndexFolderPlacement::Both,
        crate::storage::IndexFolderPlacement::BesideTables,
    ] {
        let mut editor = object_scripting_editor();
        editor.index_folder_placement = placement;
        editor.open_physical(0, 0);
        editor
            .physical_editors
            .get_mut(&(0, 0))
            .unwrap()
            .diagram
            .tables[0]
            .name = "Edited".into();
        editor.sync_physical(0, 0, false);
        let ctx = egui::Context::default();
        click_label(
            &mut editor,
            &ctx,
            "dbo.Edited",
            egui::PointerButton::Secondary,
        );
        click_label(
            &mut editor,
            &ctx,
            "Script table",
            egui::PointerButton::Primary,
        );
        let DesignTab::Query(id) = editor.active_tab else {
            panic!("table script not opened")
        };
        let sql = editor.queries.sql(id);
        assert!(sql.contains("CREATE TABLE dbo.Edited"));
        assert_eq!(sql.matches("CREATE TABLE").count(), 1);
        assert!(!sql.contains("dbo.Second"));
        assert_eq!(
            editor.diagram.models[0].logical.tables[0].name,
            "logical_only"
        );
        assert!(editor.queries.tabs.last().unwrap().source.is_none());
        assert!(!editor.queries.is_running());
    }
}

#[test]
fn table_trigger_context_menus_script_physical_leaves_and_folders() {
    use crate::ddl::metadata::TriggerDefinition;
    for under_table in [false, true] {
        for folder in [false, true] {
            let mut editor = object_scripting_editor();
            for (table, suffix) in editor.diagram.models[0].physical_models[0]
                .schema
                .tables
                .iter_mut()
                .zip(["First", "Second"])
            {
                table.native.as_mut().unwrap().triggers.push(TriggerDefinition {
                    schema: "dbo".into(), name: format!("tr_{suffix}"),
                    sql: Some(format!("CREATE TRIGGER dbo.tr_{suffix} ON dbo.{suffix} AFTER INSERT AS BEGIN SET NOCOUNT ON; END")),
                    ansi: true, quoted: true, disabled: true, ..Default::default()
                });
            }
            let ctx = egui::Context::default();
            ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
            if under_table {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, "dbo.First").unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
            }
            let label = if under_table {
                "Triggers (1)"
            } else {
                "Triggers (2)"
            };
            if folder {
                click_label(&mut editor, &ctx, label, egui::PointerButton::Secondary);
                click_label(
                    &mut editor,
                    &ctx,
                    "Script triggers",
                    egui::PointerButton::Primary,
                );
            } else {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, label).unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
                let label = if under_table {
                    "dbo.tr_First"
                } else {
                    "dbo.tr_First (dbo.First)"
                };
                click_label(&mut editor, &ctx, label, egui::PointerButton::Primary);
                assert!(editor.explorer.selection.is_some());
                click_label(&mut editor, &ctx, label, egui::PointerButton::Secondary);
                click_label(
                    &mut editor,
                    &ctx,
                    "Script trigger",
                    egui::PointerButton::Primary,
                );
            }
            let DesignTab::Query(id) = editor.active_tab else {
                panic!("trigger script not opened: {:?}", editor.error)
            };
            let sql = editor.queries.sql(id);
            assert!(sql.contains("CREATE TRIGGER dbo.tr_First"));
            assert_eq!(
                sql.contains("CREATE TRIGGER dbo.tr_Second"),
                folder && !under_table
            );
            assert!(sql.contains("DISABLE TRIGGER dbo.tr_First ON dbo.First;"));
            assert!(crate::dbms::sql_server::syntax::check_all(sql).is_empty());
            assert!(editor.explorer.key_script.is_none());
            assert!(!editor.queries.is_running());
        }
    }
}

#[test]
fn mysql_family_trigger_menus_work_without_full_catalog_metadata() {
    use crate::ddl::metadata::{MySqlTrigger, TableDefinition, TriggerDefinition};
    for dbms in [Dbms::MySql, Dbms::MariaDb] {
        for (under_table, folder) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut editor = object_scripting_editor();
            let physical = &mut editor.diagram.models[0].physical_models[0];
            physical.dbms = Some(dbms);
            physical.schema.views.clear();
            for table in &mut physical.schema.tables {
                table.schema_name = None;
                table.native = Some(TableDefinition {
                    dialect: "mysql".into(),
                    triggers: vec![TriggerDefinition {
                        name: format!("tr_{}", table.name),
                        sql: Some(format!("CREATE DEFINER=`user`@`host` TRIGGER `tr_{}` BEFORE INSERT ON `{}` FOR EACH ROW SET NEW.ID=1",
                            table.name, table.name)),
                        mysql: Some(MySqlTrigger {
                            timing: "BEFORE".into(), event: "INSERT".into(), action_order: 1,
                            statement: "SET NEW.ID=1".into(), sql_mode: String::new(),
                            character_set_client: "utf8mb4".into(), collation_connection: "utf8mb4_general_ci".into(),
                            database_collation: "utf8mb4_general_ci".into(),
                        }),
                        ..Default::default()
                    }],
                    ..Default::default()
                });
            }
            physical.schema.refresh_baseline = Some(physical.schema.definition_key(true));
            let ctx = egui::Context::default();
            ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
            if under_table {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, "First").unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
            }
            let label = if under_table { "Triggers (1)" } else { "Triggers (2)" };
            if folder {
                click_label(&mut editor, &ctx, label, egui::PointerButton::Secondary);
                click_label(&mut editor, &ctx, "Script triggers", egui::PointerButton::Primary);
            } else {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, label).unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
                let label = if under_table { "tr_First" } else { "tr_First (First)" };
                click_label(&mut editor, &ctx, label, egui::PointerButton::Secondary);
                click_label(&mut editor, &ctx, "Script trigger", egui::PointerButton::Primary);
            }
            let DesignTab::Query(id) = editor.active_tab else {
                panic!("MySQL-family trigger script not opened: {:?}", editor.error)
            };
            let sql = editor.queries.sql(id);
            assert!(sql.contains("TRIGGER `tr_First`"), "{sql}");
            assert_eq!(sql.contains("TRIGGER `tr_Second`"), folder && !under_table);
            assert!(editor.explorer.key_script.is_none());
            assert!(!editor.queries.is_running());
        }
    }
}

#[test]
fn mysql_family_routine_menus_work_without_full_catalog_metadata() {
    use crate::ddl::metadata::{MySqlRoutine, ProcedureDefinition, UserFunction};
    for dbms in [Dbms::MySql, Dbms::MariaDb] {
        for (procedure, folder) in [(true, true), (true, false), (false, true), (false, false)] {
            let mut editor = object_scripting_editor();
            let physical = &mut editor.diagram.models[0].physical_models[0];
            physical.dbms = Some(dbms);
            physical.schema.views.clear();
            for table in &mut physical.schema.tables {
                table.schema_name = None;
                table.native = None;
            }
            let context = MySqlRoutine {
                sql_mode: String::new(), character_set_client: "utf8mb4".into(),
                collation_connection: "utf8mb4_general_ci".into(), database_collation: "utf8mb4_general_ci".into(),
            };
            physical.schema.procedures.push(ProcedureDefinition {
                schema: String::new(), name: "Report".into(),
                sql: Some("CREATE DEFINER=`user`@`host` PROCEDURE `Report`() SELECT 1".into()),
                ansi: false, quoted: false, startup: false, unsupported: Vec::new(), mysql: Some(context.clone()),
            });
            physical.schema.functions.push(UserFunction {
                schema: String::new(), name: "Total".into(), kind: "MYSQL_FUNCTION".into(),
                sql: Some("CREATE DEFINER=`user`@`host` FUNCTION `Total`() RETURNS int DETERMINISTIC NO SQL RETURN 1".into()),
                ansi: false, quoted: false, unsupported: Vec::new(), mysql: Some(context),
            });
            physical.schema.refresh_baseline = Some(physical.schema.definition_key(true));
            let ctx = egui::Context::default();
            ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
            let label = if procedure { "Stored procedures (1)" } else { "Functions (1)" };
            if folder {
                click_label(&mut editor, &ctx, label, egui::PointerButton::Secondary);
            } else {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, label).unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
                click_label(&mut editor, &ctx, if procedure { "Report" } else { "Total" }, egui::PointerButton::Secondary);
            }
            let command = match (procedure, folder) {
                (true, true) => "Script stored procedures",
                (true, false) => "Script stored procedure",
                (false, true) => "Script functions",
                (false, false) => "Script function",
            };
            click_label(&mut editor, &ctx, command, egui::PointerButton::Primary);
            let DesignTab::Query(id) = editor.active_tab else {
                panic!("MySQL-family routine script not opened: {:?}", editor.error)
            };
            let sql = editor.queries.sql(id);
            assert!(sql.contains(if procedure { "PROCEDURE `Report`" } else { "FUNCTION `Total`" }), "{sql}");
            assert!(editor.explorer.key_script.is_none());
            assert!(!editor.queries.is_running());
        }
    }
}

#[test]
fn mysql_family_default_menus_work_without_full_catalog_metadata() {
    use crate::ddl::metadata::{ColumnDefinition, MySqlRoutine, TableDefinition};
    for dbms in [Dbms::MySql, Dbms::MariaDb] {
        for (under_table, folder) in [(false, true), (false, false), (true, true), (true, false)] {
            let mut editor = object_scripting_editor();
            let physical = &mut editor.diagram.models[0].physical_models[0];
            physical.dbms = Some(dbms);
            physical.schema.views.clear();
            for table in &mut physical.schema.tables {
                table.schema_name = None;
                table.native = Some(TableDefinition {
                    dialect: "mysql".into(),
                    definition: Some(format!("CREATE TABLE `{}` (`ID` int DEFAULT 7)", table.name)),
                    columns: [("ID".into(), ColumnDefinition {
                        default: Some(("ID".into(), "7".into())), ..Default::default()
                    })].into(),
                    mysql_default_context: Some(MySqlRoutine {
                        sql_mode: String::new(), character_set_client: "utf8mb4".into(),
                        collation_connection: "utf8mb4_general_ci".into(), database_collation: "utf8mb4_general_ci".into(),
                    }),
                    ..Default::default()
                });
            }
            physical.schema.refresh_baseline = Some(physical.schema.definition_key(true));
            let ctx = egui::Context::default();
            ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
            if under_table {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, "First").unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
            }
            let label = if under_table { "Default constraints (1)" } else { "Default constraints (2)" };
            if folder {
                click_label(&mut editor, &ctx, label, egui::PointerButton::Secondary);
            } else {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, label).unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
                click_label(&mut editor, &ctx, if under_table { "ID" } else { "ID (First)" }, egui::PointerButton::Secondary);
            }
            click_label(&mut editor, &ctx, if folder { "Script default constraints" } else { "Script default constraint" }, egui::PointerButton::Primary);
            let DesignTab::Query(id) = editor.active_tab else {
                panic!("MySQL-family default script not opened: {:?}", editor.error)
            };
            let sql = editor.queries.sql(id);
            assert!(sql.contains("ALTER TABLE First ALTER COLUMN ID SET DEFAULT 7"), "{sql}");
            assert_eq!(sql.contains("ALTER TABLE Second"), folder && !under_table);
            assert!(!editor.queries.is_running());
        }
    }
}

#[test]
fn mysql_family_mariadb_sequence_menus_script_leaves_and_folders() {
    for folder in [false, true] {
        let mut editor = object_scripting_editor();
        let physical = &mut editor.diagram.models[0].physical_models[0];
        physical.dbms = Some(Dbms::MariaDb);
        physical.schema.tables.clear();
        physical.schema.views.clear();
        physical.schema.sequences.push(er_diagrams::test_support::dbms::mysql::import::sequences::parse(
            "CREATE SEQUENCE `order``sequence` start with 10 minvalue 1 maxvalue 100 increment by 2 cache 20 nocycle ENGINE=InnoDB"
        ).unwrap());
        physical.schema.refresh_baseline = Some(physical.schema.definition_key(true));
        let ctx = egui::Context::default();
        ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
        if folder {
            click_label(&mut editor, &ctx, "Sequences (1)", egui::PointerButton::Secondary);
        } else {
            let output = ui_frame(&mut editor, &ctx, vec![]);
            let pos = text_left(&output, "Sequences (1)").unwrap() - egui::vec2(12.0, 0.0);
            pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
            ui_frame(&mut editor, &ctx, vec![]);
            click_label(&mut editor, &ctx, "order`sequence", egui::PointerButton::Secondary);
        }
        click_label(&mut editor, &ctx, if folder { "Script sequences" } else { "Script sequence" }, egui::PointerButton::Primary);
        let DesignTab::Query(id) = editor.active_tab else {
            panic!("MariaDB sequence script not opened: {:?}", editor.error)
        };
        let sql = editor.queries.sql(id);
        assert!(sql.contains("CREATE SEQUENCE `order``sequence`"), "{sql}");
        assert!(sql.contains("not live counters"));
        assert!(!editor.queries.is_running());
    }
}

#[test]
fn mysql_family_constraint_menus_script_leaves_and_folders() {
    use crate::ddl::metadata::{CheckDefinition, ForeignKeyDefinition, TableDefinition};
    use crate::ddl::object_script::ObjectScript;
    for dbms in [Dbms::MySql, Dbms::MariaDb] {
        for check in [true, false] {
            for (under_table, folder) in [(false, true), (false, false), (true, true), (true, false)] {
                let mut editor = object_scripting_editor();
                let physical = &mut editor.diagram.models[0].physical_models[0];
                physical.dbms = Some(dbms);
                physical.schema.views.clear();
                for table in &mut physical.schema.tables {
                    table.schema_name = None;
                    let check_name = format!("ck_{}", table.name);
                    let foreign_name = format!("fk_{}", table.name);
                    table.native = Some(TableDefinition {
                        dialect: "mysql".into(),
                        definition: Some(format!("CREATE TABLE `{}` (`ID` int, CONSTRAINT `{check_name}` CHECK (`ID` > 0), \
                            CONSTRAINT `{foreign_name}` FOREIGN KEY (`ID`) REFERENCES `target` (`ID`) ON DELETE CASCADE)", table.name)),
                        checks: vec![CheckDefinition {
                            name: check_name, expression: "`ID` > 0".into(), ..Default::default()
                        }],
                        foreign_keys: [(foreign_name.clone(), ForeignKeyDefinition {
                            name: foreign_name, delete_action: "CASCADE".into(), update_action: "RESTRICT".into(), ..Default::default()
                        })].into(),
                        ..Default::default()
                    });
                }
                physical.schema.refresh_baseline = Some(physical.schema.definition_key(true));
                let ctx = egui::Context::default();
                ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
                if under_table {
                    let output = ui_frame(&mut editor, &ctx, vec![]);
                    let pos = text_left(&output, "First").unwrap() - egui::vec2(12.0, 0.0);
                    pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                    ui_frame(&mut editor, &ctx, vec![]);
                }
                let label = match (check, under_table) {
                    (true, true) => "Check constraints (1)",
                    (true, false) => "Check constraints (2)",
                    (false, true) => "Foreign keys (1)",
                    (false, false) => "Foreign keys (2)",
                };
                if folder {
                    click_label(&mut editor, &ctx, label, egui::PointerButton::Secondary);
                } else {
                    let output = ui_frame(&mut editor, &ctx, vec![]);
                    let pos = text_left(&output, label).unwrap() - egui::vec2(12.0, 0.0);
                    pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                    ui_frame(&mut editor, &ctx, vec![]);
                    let label = match (check, under_table) {
                        (true, true) => "ck_First",
                        (true, false) => "ck_First (First)",
                        (false, true) => "fk_First",
                        (false, false) => "fk_First (First)",
                    };
                    click_label(&mut editor, &ctx, label, egui::PointerButton::Secondary);
                }
                let command = match (check, folder) {
                    (true, true) => "Script check constraints",
                    (true, false) => "Script check constraint",
                    (false, true) => "Script foreign keys",
                    (false, false) => "Script foreign key",
                };
                click_label(&mut editor, &ctx, command, egui::PointerButton::Primary);
                let DesignTab::Query(id) = editor.active_tab else {
                    panic!("MySQL-family constraint script not opened: {:?}", editor.error)
                };
                let sql = editor.queries.sql(id);
                assert!(sql.contains(if check { "CONSTRAINT `ck_First` CHECK" } else { "CONSTRAINT `fk_First` FOREIGN KEY" }), "{sql}");
                assert_eq!(sql.contains("ALTER TABLE Second"), folder && !under_table);
                assert!(!editor.queries.is_running());
                let mut profile = er_diagrams::test_support::vault::Profile::default();
                profile.dbms = dbms;
                profile.name = "unsaved snapshot profile".into();
                profile.host = "does-not-exist.invalid".into();
                profile.database = "snapshot".into();
                let source = DatabaseSource::from_profile(&profile);
                let physical = &mut editor.diagram.models[0].physical_models[0];
                let snapshot = physical.schema.clone();
                let table_id = snapshot.tables[0].id;
                physical.actuals.push(ActualDatabase { name: "Snapshot".into(), source: source.clone() });
                editor.explorer.live.insert((0, source.clone()), snapshot);
                let before = serde_json::to_string(&editor.diagram).unwrap();
                let selection = match (check, folder, under_table) {
                    (true, false, _) => ObjectScript::Check(table_id, "ck_First".into()),
                    (true, true, true) => ObjectScript::Checks(Some(table_id)),
                    (true, true, false) => ObjectScript::Checks(None),
                    (false, false, _) => ObjectScript::ForeignKey(table_id, "fk_First".into()),
                    (false, true, true) => ObjectScript::ForeignKeys(Some(table_id)),
                    (false, true, false) => ObjectScript::ForeignKeys(None),
                };
                editor.script_object(0, ModelKind::Actual(source), selection).unwrap();
                let tab = editor.queries.tabs.last().unwrap();
                assert!(tab.sql.contains("Last-refreshed actual database snapshot"));
                assert!(tab.sql.contains(if check { "CONSTRAINT `ck_First` CHECK" } else { "CONSTRAINT `fk_First` FOREIGN KEY" }));
                assert_eq!(tab.sql.contains("ALTER TABLE Second"), folder && !under_table);
                assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
                assert!(editor.explorer.key_script.is_none());
                assert!(!editor.queries.is_running());
            }
        }
    }
}

#[test]
fn mysql_family_key_menus_script_leaves_and_folders() {
    use crate::ddl::metadata::{IndexDefinition, TableDefinition};
    for dbms in [Dbms::MySql, Dbms::MariaDb] {
        for (under_table, folder) in [(false, true), (false, false), (true, true), (true, false)] {
            let mut editor = object_scripting_editor();
            let physical = &mut editor.diagram.models[0].physical_models[0];
            physical.dbms = Some(dbms);
            physical.schema.views.clear();
            for table in &mut physical.schema.tables {
                table.schema_name = None;
                table.native = Some(TableDefinition {
                    dialect: "mysql".into(),
                    definition: Some(format!("CREATE TABLE `{}` (`ID` int NOT NULL, PRIMARY KEY (`ID`))", table.name)),
                    indexes: vec![IndexDefinition {
                        name: "PRIMARY".into(), primary: true, unique: true, constraint: true,
                        definition: Some("PRIMARY KEY (`ID`)".into()), ..Default::default()
                    }],
                    ..Default::default()
                });
            }
            physical.schema.refresh_baseline = Some(physical.schema.definition_key(true));
            let ctx = egui::Context::default();
            ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
            if under_table {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, "First").unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
            }
            let label = if under_table { "Key constraints (1)" } else { "Key constraints (2)" };
            if folder {
                click_label(&mut editor, &ctx, label, egui::PointerButton::Secondary);
            } else {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, label).unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
                click_label(&mut editor, &ctx, if under_table { "PRIMARY" } else { "PRIMARY (First)" }, egui::PointerButton::Secondary);
            }
            click_label(&mut editor, &ctx, if folder { "Script key constraints" } else { "Script key constraint" }, egui::PointerButton::Primary);
            let DesignTab::Query(id) = editor.active_tab else {
                panic!("MySQL-family key script not opened: {:?}", editor.error)
            };
            let sql = editor.queries.sql(id);
            assert!(sql.contains("ALTER TABLE First ADD PRIMARY KEY"), "{sql}");
            assert_eq!(sql.contains("ALTER TABLE Second"), folder && !under_table);
            assert!(!editor.queries.is_running());
        }
    }
}

#[test]
fn mysql_family_privilege_menus_script_visible_grants_and_require_actual_connections() {
    use crate::ddl::{metadata::{CatalogKind, RelationGrantDefinition}, object_script::ObjectScript};
    for dbms in [Dbms::MySql, Dbms::MariaDb] {
        for folder in [true, false] {
            let mut editor = object_scripting_editor();
            let physical = &mut editor.diagram.models[0].physical_models[0];
            physical.dbms = Some(dbms);
            physical.schema.views.clear();
            for table in &mut physical.schema.tables {
                table.schema_name = None;
                table.native = None;
            }
            let relation = if dbms == Dbms::MariaDb {
                physical.schema.sequences.push(crate::ddl::metadata::SequenceDefinition {
                    name: "grant_sequence".into(), ..Default::default()
                });
                "grant_sequence"
            } else { "First" };
            let grant = RelationGrantDefinition {
                relation: relation.into(), field: None, grantee: "'r'@'%'".into(), grantor: String::new(),
                privilege: "SELECT".into(), grantee_type: None, grant_option: Some(0),
            };
            let name = grant.display_name();
            physical.schema.catalog.relation_grants.push(grant);
            physical.schema.refresh_baseline = Some(physical.schema.definition_key(true));
            let ctx = egui::Context::default();
            ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
            let label = if dbms == Dbms::MariaDb { "Table, view and sequence privileges (1)" }
                else { "Table and view privileges (1)" };
            if folder {
                click_label(&mut editor, &ctx, label, egui::PointerButton::Secondary);
            } else {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, label).unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
                click_label(&mut editor, &ctx, &name, egui::PointerButton::Secondary);
            }
            let action = match (dbms, folder) {
                (Dbms::MariaDb, true) => "Script table, view and sequence privileges",
                (Dbms::MariaDb, false) => "Script table, view or sequence privilege",
                (_, true) => "Script table and view privileges",
                (_, false) => "Script table or view privilege",
            };
            click_label(&mut editor, &ctx, action, egui::PointerButton::Primary);
            let DesignTab::Query(id) = editor.active_tab else {
                panic!("MySQL-family privilege script not opened: {:?}", editor.error)
            };
            assert!(editor.queries.sql(id).contains(&format!("GRANT SELECT ON {relation} TO `r`@`%`;")));
            assert!(!editor.queries.is_running());
            let mut profile = er_diagrams::test_support::vault::Profile::default();
            profile.dbms = dbms;
            profile.name = "missing privilege profile".into();
            profile.host = "does-not-exist.invalid".into();
            profile.database = "snapshot".into();
            let source = DatabaseSource::from_profile(&profile);
            let physical = &mut editor.diagram.models[0].physical_models[0];
            physical.actuals.push(ActualDatabase { name: "Snapshot".into(), source: source.clone() });
            editor.explorer.live.insert((0, source.clone()), physical.schema.clone());
            let error = editor.script_object(0, ModelKind::Actual(source),
                ObjectScript::Catalog(CatalogKind::RelationGrant, if folder { None } else { Some(name) })).unwrap_err();
            assert!(!error.contains("This object type cannot be scripted"), "{error}");
            assert_eq!(editor.queries.tabs.len(), 1, "Failed actual reload must not produce a cached grant script");
        }
    }
}

#[test]
fn mysql_family_database_privilege_menus_require_actual_connections() {
    use crate::ddl::{metadata::{CatalogKind, DatabaseGrantDefinition}, object_script::ObjectScript};
    for dbms in [Dbms::MySql, Dbms::MariaDb] {
        for folder in [true, false] {
            let mut editor = object_scripting_editor();
            let physical = &mut editor.diagram.models[0].physical_models[0];
            physical.dbms = Some(dbms);
            let grant = DatabaseGrantDefinition {
                database: "target`database".into(), grantee: "'reader'@'localhost'".into(),
                privilege: "CREATE".into(), grant_option: Some(0),
            };
            let name = grant.display_name();
            physical.schema.catalog.database_grants = vec![grant];
            physical.schema.refresh_baseline = Some(physical.schema.definition_key(true));
            let ctx = egui::Context::default();
            ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
            let label = "Database privileges (1)";
            if folder {
                click_label(&mut editor, &ctx, label, egui::PointerButton::Secondary);
            } else {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, label).unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
                click_label(&mut editor, &ctx, &name, egui::PointerButton::Secondary);
            }
            click_label(&mut editor, &ctx, if folder {
                "Script database privileges"
            } else { "Script database privilege" }, egui::PointerButton::Primary);
            let DesignTab::Query(id) = editor.active_tab else {
                panic!("Database privilege script not opened: {:?}", editor.error)
            };
            assert!(editor.queries.sql(id).contains(
                "GRANT CREATE ON `target``database`.* TO `reader`@`localhost`;"));
            let mut profile = er_diagrams::test_support::vault::Profile::default();
            profile.dbms = dbms;
            profile.name = "missing database privilege profile".into();
            profile.host = "does-not-exist.invalid".into();
            profile.database = "snapshot".into();
            let source = DatabaseSource::from_profile(&profile);
            let physical = &mut editor.diagram.models[0].physical_models[0];
            physical.actuals.push(ActualDatabase { name: "Snapshot".into(), source: source.clone() });
            editor.explorer.live.insert((0, source.clone()), physical.schema.clone());
            let error = editor.script_object(0, ModelKind::Actual(source),
                ObjectScript::Catalog(CatalogKind::DatabaseGrant, if folder { None } else { Some(name) })).unwrap_err();
            assert!(!error.contains("This object type cannot be scripted"), "{error}");
            assert_eq!(editor.queries.tabs.len(), 1);
        }
    }
}

#[test]
fn mysql_family_routine_privilege_menus_require_actual_connections() {
    use crate::ddl::{metadata::{CatalogKind, ObjectGrantDefinition, ProcedureDefinition}, object_script::ObjectScript};
    for dbms in [Dbms::MySql, Dbms::MariaDb] {
        for folder in [true, false] {
            let mut editor = object_scripting_editor();
            let physical = &mut editor.diagram.models[0].physical_models[0];
            physical.dbms = Some(dbms);
            physical.schema.procedures = vec![ProcedureDefinition {
                schema: String::new(), name: "grant_routine".into(), sql: None,
                ansi: false, quoted: false, startup: false, unsupported: Vec::new(), mysql: None,
            }];
            let grant = ObjectGrantDefinition {
                object: "grant_routine".into(), object_type: 5,
                grantee: "'reader'@'localhost'".into(), grantor: String::new(),
                privilege: if folder { "GRANT OPTION" } else { "EXECUTE" }.into(),
                field: None, grantee_type: None, grant_option: Some(1),
            };
            let name = grant.display_name();
            physical.schema.catalog.object_grants = vec![grant];
            physical.schema.refresh_baseline = Some(physical.schema.definition_key(true));
            let ctx = egui::Context::default();
            ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
            let label = "Routine and object privileges (1)";
            if folder {
                click_label(&mut editor, &ctx, label, egui::PointerButton::Secondary);
            } else {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, label).unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
                click_label(&mut editor, &ctx, &name, egui::PointerButton::Secondary);
            }
            click_label(&mut editor, &ctx, if folder {
                "Script routine and object privileges"
            } else { "Script routine or object privilege" }, egui::PointerButton::Primary);
            let DesignTab::Query(id) = editor.active_tab else {
                panic!("Routine privilege script not opened: {:?}", editor.error)
            };
            let privilege = if folder { "USAGE" } else { "EXECUTE" };
            assert!(editor.queries.sql(id).contains(&format!(
                "GRANT {privilege} ON PROCEDURE grant_routine TO `reader`@`localhost` WITH GRANT OPTION;")));
            assert!(!editor.queries.is_running());
            let mut profile = er_diagrams::test_support::vault::Profile::default();
            profile.dbms = dbms;
            profile.name = "missing routine privilege profile".into();
            profile.host = "does-not-exist.invalid".into();
            profile.database = "snapshot".into();
            let source = DatabaseSource::from_profile(&profile);
            let physical = &mut editor.diagram.models[0].physical_models[0];
            physical.actuals.push(ActualDatabase { name: "Snapshot".into(), source: source.clone() });
            editor.explorer.live.insert((0, source.clone()), physical.schema.clone());
            let error = editor.script_object(0, ModelKind::Actual(source),
                ObjectScript::Catalog(CatalogKind::ObjectGrant, if folder { None } else { Some(name) })).unwrap_err();
            assert!(!error.contains("This object type cannot be scripted"), "{error}");
            assert_eq!(editor.queries.tabs.len(), 1);
        }
    }
}

#[test]
fn actual_trigger_selection_uses_fresh_ids_and_requires_its_specific_connection() {
    use crate::ddl::object_script::ObjectScript;
    use er_diagrams::test_support::editor::explorer::triggers;
    let mut editor = object_scripting_editor();
    let mut fresh = editor.diagram.models[0].physical_models[0].schema.clone();
    fresh.tables[0].id = 888;
    assert!(matches!(
        triggers::actual_object(&fresh, Some(&fresh.tables[0].identity()), Some("dbo.tr_First")).unwrap(),
        ObjectScript::Trigger(888, _)
    ));
    let mut missing = fresh.tables[0].identity();
    missing.name = "Deleted".into();
    assert!(triggers::actual_object(&fresh, Some(&missing), Some("dbo.tr_First")).is_err());
    let source = DatabaseSource::SqlServer {
        profile_name: "missing profile".into(),
        host: "does-not-exist.invalid".into(),
        port: "1433".into(),
        database: "SpecificDatabase".into(),
        windows_auth: false,
        ca_file: String::new(),
        trust_server_certificate: false,
    };
    editor.diagram.models[0].physical_models[0]
        .actuals
        .push(ActualDatabase {
            name: "Specific".into(),
            source: source.clone(),
        });
    editor.explorer.live.insert((0, source.clone()), fresh);
    assert!(
        editor
            .script_object(0, ModelKind::Actual(source), ObjectScript::Triggers(None))
            .is_err()
    );
    assert!(editor.queries.tabs.is_empty());
}

#[test]
fn actual_key_and_trigger_reloads_resolve_separate_table_components() {
    use crate::ddl::object_script::ObjectScript;
    use er_diagrams::test_support::editor::explorer::{keys, triggers};
    let editor = object_scripting_editor();
    let mut schema = editor.diagram.models[0].physical_models[0].schema.clone();
    schema.tables[0].schema_name = Some("odd.schema".into());
    schema.tables[0].name = "item".into();
    schema.tables[0].id = 111;
    schema.tables[1].schema_name = Some("odd".into());
    schema.tables[1].name = "schema.item".into();
    schema.tables[1].id = 222;
    for (table, expected) in schema.tables.iter().zip([111, 222]) {
        assert!(matches!(
            keys::actual_object(&schema, Some(&table.identity()), Some("key")).unwrap(),
            ObjectScript::Key(id, _) if id == expected
        ));
        assert!(matches!(
            triggers::actual_object(&schema, Some(&table.identity()), Some("trigger")).unwrap(),
            ObjectScript::Trigger(id, _) if id == expected
        ));
    }
    let duplicate = schema.tables[0].clone();
    schema.tables.push(duplicate.clone());
    assert!(keys::actual_object(&schema, Some(&duplicate.identity()), Some("key")).is_err());
    assert!(triggers::actual_object(&schema, Some(&duplicate.identity()), Some("trigger")).is_err());
}

#[test]
fn key_constraint_context_menus_use_physical_data_and_pass_syntax_checks() {
    for under_table in [false, true] {
        for folder in [false, true] {
            let mut editor = object_scripting_editor();
            for table in &mut editor.diagram.models[0].physical_models[0].schema.tables {
                table.native.as_mut().unwrap().indexes[0].constraint = true;
                table.native.as_mut().unwrap().indexes[0].unique = true;
            }
            let ctx = egui::Context::default();
            ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
            if under_table {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, "dbo.First").unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
            }
            let label = if under_table {
                "Key constraints (1)"
            } else {
                "Key constraints (2)"
            };
            if folder {
                click_label(&mut editor, &ctx, label, egui::PointerButton::Secondary);
                click_label(
                    &mut editor,
                    &ctx,
                    "Script key constraints",
                    egui::PointerButton::Primary,
                );
            } else {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, label).unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
                click_label(
                    &mut editor,
                    &ctx,
                    if under_table {
                        "IX_First"
                    } else {
                        "IX_First (dbo.First)"
                    },
                    egui::PointerButton::Secondary,
                );
                click_label(
                    &mut editor,
                    &ctx,
                    "Script key constraint",
                    egui::PointerButton::Primary,
                );
            }
            let DesignTab::Query(id) = editor.active_tab else {
                panic!("key script not opened: {:?}", editor.error)
            };
            let sql = editor.queries.sql(id);
            assert!(sql.contains("ADD CONSTRAINT IX_First UNIQUE NONCLUSTERED"));
            assert_eq!(
                sql.contains("ADD CONSTRAINT IX_Second"),
                folder && !under_table
            );
            assert!(crate::dbms::sql_server::syntax::check_all(sql).is_empty());
            assert!(editor.explorer.key_script.is_none());
            assert!(!editor.queries.is_running());
        }
    }
}

#[test]
fn procedure_context_menus_use_physical_data_and_actual_actions_require_connections() {
    use crate::ddl::{metadata::ProcedureDefinition, object_script::ObjectScript};
    for folder in [false, true] {
        let mut editor = object_scripting_editor();
        editor.diagram.models[0].physical_models[0]
            .schema
            .procedures
            .push(ProcedureDefinition {
                schema: "dbo".into(),
                name: "Report".into(),
                mysql: None,
                sql: Some("CREATE PROCEDURE dbo.Report AS SELECT 1;".into()),
                ansi: true,
                quoted: true,
                startup: false,
                unsupported: vec![],
            });
        let ctx = egui::Context::default();
        ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
        if folder {
            click_label(
                &mut editor,
                &ctx,
                "Stored procedures (1)",
                egui::PointerButton::Secondary,
            );
            click_label(
                &mut editor,
                &ctx,
                "Script stored procedures",
                egui::PointerButton::Primary,
            );
        } else {
            let output = ui_frame(&mut editor, &ctx, vec![]);
            let pos = text_left(&output, "Stored procedures (1)").unwrap() - egui::vec2(12.0, 0.0);
            pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
            ui_frame(&mut editor, &ctx, vec![]);
            click_label(
                &mut editor,
                &ctx,
                "dbo.Report",
                egui::PointerButton::Primary,
            );
            assert!(editor.explorer.selection.is_some());
            click_label(
                &mut editor,
                &ctx,
                "dbo.Report",
                egui::PointerButton::Secondary,
            );
            click_label(
                &mut editor,
                &ctx,
                "Script stored procedure",
                egui::PointerButton::Primary,
            );
        }
        let DesignTab::Query(id) = editor.active_tab else {
            panic!("procedure script not opened: {:?}", editor.error)
        };
        let sql = editor.queries.sql(id);
        assert!(sql.contains("CREATE PROCEDURE dbo.Report"), "{sql}");
        assert!(crate::dbms::sql_server::syntax::check_all(sql).is_empty());
        assert!(editor.explorer.key_script.is_none());
        assert!(!editor.queries.is_running());
        let source = DatabaseSource::SqlServer {
            profile_name: "missing profile".into(),
            host: "does-not-exist.invalid".into(),
            port: "1433".into(),
            database: "SpecificDatabase".into(),
            windows_auth: false,
            ca_file: String::new(),
            trust_server_certificate: false,
        };
        editor.diagram.models[0].physical_models[0]
            .actuals
            .push(ActualDatabase {
                name: "Specific".into(),
                source: source.clone(),
            });
        editor.explorer.live.insert(
            (0, source.clone()),
            editor.diagram.models[0].physical_models[0].schema.clone(),
        );
        assert!(
            editor
                .script_object(0, ModelKind::Actual(source), ObjectScript::Procedures)
                .is_err()
        );
        assert_eq!(
            editor.queries.tabs.len(),
            1,
            "Connection failures must not produce cached scripts"
        );
    }
}

#[test]
fn actual_procedure_worker_opens_fresh_definition_without_mutating_model_or_executing_it() {
    use crate::ddl::metadata::ProcedureDefinition;
    use er_diagrams::test_support::editor::explorer::keys::ScriptWorker;
    let mut editor = object_scripting_editor();
    let source = DatabaseSource::SqlServer {
        profile_name: String::new(),
        host: "selected-host".into(),
        port: "1433".into(),
        database: "SelectedDatabase".into(),
        windows_auth: true,
        ca_file: String::new(),
        trust_server_certificate: false,
    };
    editor.diagram.models[0].physical_models[0]
        .actuals
        .push(ActualDatabase {
            name: "Selected".into(),
            source: source.clone(),
        });
    let before = serde_json::to_string(&editor.diagram).unwrap();
    let mut fresh = editor.diagram.models[0].physical_models[0].schema.clone();
    fresh.procedures.push(ProcedureDefinition {
        schema: "dbo".into(),
        name: "FreshReport".into(),
        mysql: None,
        sql: Some("CREATE PROC dbo.FreshReport AS SELECT 123;".into()),
        ansi: true,
        quoted: true,
        startup: false,
        unsupported: vec![],
    });
    let sql =
        crate::dbms::sql_server::script::procedure::generate(&fresh, None, Default::default())
            .unwrap();
    let (sender, receiver) = std::sync::mpsc::channel();
    sender.send(Ok((fresh, sql))).unwrap();
    editor.explorer.key_script = Some(ScriptWorker {
        model: 0,
        source: source.clone(),
        title: "Stored procedures".into(),
        receiver,
    });
    let ctx = egui::Context::default();
    crate::editor::test_frame(&ctx, egui::RawInput::default(), |_root| {
        editor.show_creation_text(&ctx)
    });
    let tab = editor.queries.tabs.last().unwrap();
    assert_eq!(tab.source.as_ref(), Some(&source));
    assert!(
        tab.sql
            .contains("Read directly from the selected actual database")
    );
    assert!(tab.sql.contains("dbo.FreshReport AS SELECT 123;"));
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    assert!(!editor.queries.is_running());
    let (sender, receiver) = std::sync::mpsc::channel();
    sender
        .send(Err(
            "Could not query stored procedures: access denied".into()
        ))
        .unwrap();
    editor.explorer.key_script = Some(ScriptWorker {
        model: 0,
        source,
        title: "Stored procedures".into(),
        receiver,
    });
    crate::editor::test_frame(&ctx, egui::RawInput::default(), |_root| {
        editor.show_creation_text(&ctx)
    });
    assert_eq!(editor.queries.tabs.len(), 1);
    assert!(editor.error.as_ref().unwrap().contains("access denied"));
}

#[test]
fn sequence_context_menus_use_physical_data_and_actual_actions_require_connections() {
    use crate::ddl::{metadata::SequenceDefinition, object_script::ObjectScript};
    for folder in [false, true] {
        let mut editor = object_scripting_editor();
        editor.diagram.models[0].physical_models[0]
            .schema
            .sequences
            .push(SequenceDefinition {
                mariadb_definition: None,
                schema: "dbo".into(),
                name: "Ticket".into(),
                data_type: "bigint".into(),
                start: "1".into(),
                increment: "1".into(),
                current_value: None,
                minimum: "1".into(),
                maximum: "1000".into(),
                cycle: false,
                cache: None,
                unsupported: Vec::new(),
                owned_by: None,
            });
        let ctx = egui::Context::default();
        ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
        if folder {
            click_label(
                &mut editor,
                &ctx,
                "Sequences (1)",
                egui::PointerButton::Secondary,
            );
            click_label(
                &mut editor,
                &ctx,
                "Script sequences",
                egui::PointerButton::Primary,
            );
        } else {
            let output = ui_frame(&mut editor, &ctx, vec![]);
            let pos = text_left(&output, "Sequences (1)").unwrap() - egui::vec2(12.0, 0.0);
            pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
            ui_frame(&mut editor, &ctx, vec![]);
            click_label(
                &mut editor,
                &ctx,
                "dbo.Ticket",
                egui::PointerButton::Secondary,
            );
            click_label(
                &mut editor,
                &ctx,
                "Script sequence",
                egui::PointerButton::Primary,
            );
        }
        let DesignTab::Query(id) = editor.active_tab else {
            panic!("sequence script not opened: {:?}", editor.error)
        };
        let sql = editor.queries.sql(id);
        assert!(sql.contains("CREATE SEQUENCE dbo.Ticket"), "{sql}");
        assert!(crate::dbms::sql_server::syntax::check_all(sql).is_empty());
        assert!(editor.explorer.key_script.is_none());
        assert!(!editor.queries.is_running());
        let source = DatabaseSource::SqlServer {
            profile_name: "missing profile".into(),
            host: "does-not-exist.invalid".into(),
            port: "1433".into(),
            database: "SpecificDatabase".into(),
            windows_auth: false,
            ca_file: String::new(),
            trust_server_certificate: false,
        };
        editor.diagram.models[0].physical_models[0]
            .actuals
            .push(ActualDatabase {
                name: "Specific".into(),
                source: source.clone(),
            });
        editor.explorer.live.insert(
            (0, source.clone()),
            editor.diagram.models[0].physical_models[0].schema.clone(),
        );
        assert!(
            editor
                .script_object(0, ModelKind::Actual(source), ObjectScript::Sequences)
                .is_err()
        );
        assert_eq!(
            editor.queries.tabs.len(),
            1,
            "Connection failures must not produce cached scripts"
        );
    }
}

#[test]
fn catalog_context_menus_use_physical_data_and_actual_actions_require_connections() {
    use crate::ddl::{
        metadata::{CatalogKind, PartitionScheme},
        object_script::ObjectScript,
    };
    for folder in [false, true] {
        let mut editor = object_scripting_editor();
        editor.diagram.models[0].physical_models[0]
            .schema
            .catalog
            .partition_schemes
            .push(PartitionScheme {
                name: "psYears".into(),
                function: "pfYears".into(),
                filegroups: vec!["PRIMARY".into()],
            });
        let ctx = egui::Context::default();
        ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
        if folder {
            click_label(
                &mut editor,
                &ctx,
                "Partition schemes (1)",
                egui::PointerButton::Secondary,
            );
            click_label(
                &mut editor,
                &ctx,
                "Script partition schemes",
                egui::PointerButton::Primary,
            );
        } else {
            let output = ui_frame(&mut editor, &ctx, vec![]);
            let pos = text_left(&output, "Partition schemes (1)").unwrap() - egui::vec2(12.0, 0.0);
            pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
            ui_frame(&mut editor, &ctx, vec![]);
            click_label(&mut editor, &ctx, "psYears", egui::PointerButton::Secondary);
            click_label(
                &mut editor,
                &ctx,
                "Script partition scheme",
                egui::PointerButton::Primary,
            );
        }
        let DesignTab::Query(id) = editor.active_tab else {
            panic!("catalog script not opened: {:?}", editor.error)
        };
        let sql = editor.queries.sql(id);
        assert!(
            sql.contains("CREATE PARTITION SCHEME psYears AS PARTITION pfYears TO ([PRIMARY]);"),
            "{sql}"
        );
        assert!(crate::dbms::sql_server::syntax::check_all(sql).is_empty());
        assert!(editor.explorer.key_script.is_none());
        let source = DatabaseSource::SqlServer {
            profile_name: "missing profile".into(),
            host: "does-not-exist.invalid".into(),
            port: "1433".into(),
            database: "SpecificDatabase".into(),
            windows_auth: false,
            ca_file: String::new(),
            trust_server_certificate: false,
        };
        editor.diagram.models[0].physical_models[0]
            .actuals
            .push(ActualDatabase {
                name: "Specific".into(),
                source: source.clone(),
            });
        editor.explorer.live.insert(
            (0, source.clone()),
            editor.diagram.models[0].physical_models[0].schema.clone(),
        );
        assert!(
            editor
                .script_object(
                    0,
                    ModelKind::Actual(source),
                    ObjectScript::Catalog(CatalogKind::PartitionScheme, None)
                )
                .is_err()
        );
        assert_eq!(
            editor.queries.tabs.len(),
            1,
            "Connection failures must not produce cached scripts"
        );
    }
}

#[test]
fn synonym_context_menus_use_physical_data_and_actual_actions_require_connections() {
    use crate::ddl::{metadata::SynonymDefinition, object_script::ObjectScript};
    for folder in [false, true] {
        let mut editor = object_scripting_editor();
        editor.diagram.models[0].physical_models[0]
            .schema
            .synonyms
            .push(SynonymDefinition {
                schema: "dbo".into(),
                name: "Clients".into(),
                base_object_name: "[Sales]..[Customer]".into(),
                server: None,
                database: Some("Sales".into()),
                base_schema: None,
                object: Some("Customer".into()),
            });
        let ctx = egui::Context::default();
        ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
        if folder {
            click_label(
                &mut editor,
                &ctx,
                "Synonyms (1)",
                egui::PointerButton::Secondary,
            );
            click_label(
                &mut editor,
                &ctx,
                "Script synonyms",
                egui::PointerButton::Primary,
            );
        } else {
            let output = ui_frame(&mut editor, &ctx, vec![]);
            let pos = text_left(&output, "Synonyms (1)").unwrap() - egui::vec2(12.0, 0.0);
            pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
            ui_frame(&mut editor, &ctx, vec![]);
            click_label(
                &mut editor,
                &ctx,
                "dbo.Clients",
                egui::PointerButton::Secondary,
            );
            click_label(
                &mut editor,
                &ctx,
                "Script synonym",
                egui::PointerButton::Primary,
            );
        }
        let DesignTab::Query(id) = editor.active_tab else {
            panic!("synonym script not opened: {:?}", editor.error)
        };
        let sql = editor.queries.sql(id);
        assert!(
            sql.contains("CREATE SYNONYM dbo.Clients FOR Sales..Customer;"),
            "{sql}"
        );
        assert!(crate::dbms::sql_server::syntax::check_all(sql).is_empty());
        assert!(editor.explorer.key_script.is_none());
        assert!(!editor.queries.is_running());
        let source = DatabaseSource::SqlServer {
            profile_name: "missing profile".into(),
            host: "does-not-exist.invalid".into(),
            port: "1433".into(),
            database: "SpecificDatabase".into(),
            windows_auth: false,
            ca_file: String::new(),
            trust_server_certificate: false,
        };
        editor.diagram.models[0].physical_models[0]
            .actuals
            .push(ActualDatabase {
                name: "Specific".into(),
                source: source.clone(),
            });
        editor.explorer.live.insert(
            (0, source.clone()),
            editor.diagram.models[0].physical_models[0].schema.clone(),
        );
        assert!(
            editor
                .script_object(0, ModelKind::Actual(source), ObjectScript::Synonyms)
                .is_err()
        );
        assert_eq!(
            editor.queries.tabs.len(),
            1,
            "Connection failures must not produce cached scripts"
        );
    }
}

#[test]
fn actual_key_worker_opens_fresh_sql_without_mutating_physical_data() {
    use er_diagrams::test_support::editor::explorer::keys::ScriptWorker;
    let mut editor = object_scripting_editor();
    let source = DatabaseSource::SqlServer {
        profile_name: String::new(),
        host: "selected-host".into(),
        port: "1433".into(),
        database: "SelectedDatabase".into(),
        windows_auth: true,
        ca_file: String::new(),
        trust_server_certificate: false,
    };
    editor.diagram.models[0].physical_models[0]
        .actuals
        .push(ActualDatabase {
            name: "Selected".into(),
            source: source.clone(),
        });
    let before = serde_json::to_string(&editor.diagram).unwrap();
    let mut fresh = editor.diagram.models[0].physical_models[0].schema.clone();
    fresh.tables[0].name = "dbo.FromActualDatabase".into();
    let (sender, receiver) = std::sync::mpsc::channel();
    sender
        .send(Ok((
            fresh.clone(),
            "ALTER TABLE dbo.FromActualDatabase ADD CONSTRAINT PK_Actual PRIMARY KEY (ID);".into(),
        )))
        .unwrap();
    editor.explorer.key_script = Some(ScriptWorker {
        model: 0,
        source: source.clone(),
        title: "PK_Actual".into(),
        receiver,
    });
    let ctx = egui::Context::default();
    crate::editor::test_frame(&ctx, egui::RawInput::default(), |_root| {
        editor.show_creation_text(&ctx)
    });
    let tab = editor.queries.tabs.last().unwrap();
    assert_eq!(tab.source.as_ref(), Some(&source));
    assert!(
        tab.sql
            .contains("Read directly from the selected actual database")
    );
    assert!(tab.sql.contains("dbo.FromActualDatabase"));
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    assert!(!editor.queries.is_running());
    editor.diagram.models[0].physical_models[0].actuals.clear();
    let (sender, receiver) = std::sync::mpsc::channel();
    sender.send(Ok((fresh, "SELECT 1".into()))).unwrap();
    editor.explorer.key_script = Some(ScriptWorker {
        model: 0,
        source,
        title: "PK_Actual".into(),
        receiver,
    });
    crate::editor::test_frame(&ctx, egui::RawInput::default(), |_root| {
        editor.show_creation_text(&ctx)
    });
    assert_eq!(editor.queries.tabs.len(), 1);
    assert!(
        editor
            .error
            .as_ref()
            .unwrap()
            .contains("no longer attached")
    );
}

#[test]
fn actual_key_selection_resolves_fresh_ids_and_never_falls_back_to_cached_sql() {
    use crate::ddl::object_script::ObjectScript;
    use er_diagrams::test_support::editor::explorer::keys as key_objects;
    let mut editor = object_scripting_editor();
    let mut fresh = editor.diagram.models[0].physical_models[0].schema.clone();
    fresh.tables[0].id = 888;
    assert!(matches!(
        key_objects::actual_object(&fresh, Some(&fresh.tables[0].identity()), Some("PK_First")).unwrap(),
        ObjectScript::Key(888, _)
    ));
    let mut missing = fresh.tables[0].identity();
    missing.name = "Deleted".into();
    assert!(key_objects::actual_object(&fresh, Some(&missing), Some("PK_First")).is_err());
    let source = DatabaseSource::SqlServer {
        profile_name: "missing profile".into(),
        host: "does-not-exist.invalid".into(),
        port: "1433".into(),
        database: "SpecificDatabase".into(),
        windows_auth: false,
        ca_file: String::new(),
        trust_server_certificate: false,
    };
    editor.diagram.models[0].physical_models[0]
        .actuals
        .push(ActualDatabase {
            name: "Specific".into(),
            source: source.clone(),
        });
    editor.explorer.live.insert((0, source.clone()), fresh);
    assert!(
        editor
            .script_object(0, ModelKind::Actual(source), ObjectScript::Keys(None))
            .is_err(),
        "An actual database action must require its connection rather than generate from cached data"
    );
    assert!(editor.queries.tabs.is_empty());
}

#[test]
fn object_foreign_key_context_menus_script_leaf_and_folders_without_syntax_issues() {
    use crate::{
        ddl::metadata::ForeignKeyDefinition,
        diagram::{ForeignKeyPart, Relationship},
    };
    for under_table in [false, true] {
        for folder in [false, true] {
            let mut editor = object_scripting_editor();
            let schema = &mut editor.diagram.models[0].physical_models[0].schema;
            let from_table = schema.tables[0].id;
            let from_column = schema.tables[0].columns[0].id;
            let to_table = schema.tables[1].id;
            let to_column = schema.tables[1].columns[0].id;
            schema.tables[0]
                .native
                .as_mut()
                .unwrap()
                .foreign_keys
                .insert(
                    "fk".into(),
                    ForeignKeyDefinition {
                        name: "FK_First_Second".into(),
                        delete_action: "CASCADE".into(),
                        update_action: "NO_ACTION".into(),
                        not_for_replication: true,
                        ..Default::default()
                    },
                );
            schema.relationships.push(Relationship {
                id: 999,
                from_table,
                from_column,
                to_table,
                to_column,
                foreign_key: Some(ForeignKeyPart {
                    group: "fk".into(),
                    ordinal: 0,
                    count: 1,
                    from_table,
                    from_column,
                    to_table,
                    to_column,
                    show_multiple_connectors: false,
                }),
            });
            let ctx = egui::Context::default();
            ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
            if under_table {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, "dbo.First").unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
            }
            if folder {
                click_label(
                    &mut editor,
                    &ctx,
                    "Foreign keys (1)",
                    egui::PointerButton::Secondary,
                );
                click_label(
                    &mut editor,
                    &ctx,
                    "Script foreign keys",
                    egui::PointerButton::Primary,
                );
            } else {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, "Foreign keys (1)").unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
                let label = if under_table {
                    "FK_First_Second"
                } else {
                    "FK_First_Second (dbo.First)"
                };
                click_label(&mut editor, &ctx, label, egui::PointerButton::Primary);
                assert!(editor.explorer.selection.is_some());
                click_label(&mut editor, &ctx, label, egui::PointerButton::Secondary);
                click_label(
                    &mut editor,
                    &ctx,
                    "Script foreign key",
                    egui::PointerButton::Primary,
                );
            }
            let DesignTab::Query(id) = editor.active_tab else {
                panic!("foreign key script not opened: {:?}", editor.error)
            };
            let sql = editor.queries.sql(id);
            assert!(sql.contains("ADD CONSTRAINT FK_First_Second FOREIGN KEY (ID) REFERENCES dbo.Second (ID) ON DELETE CASCADE NOT FOR REPLICATION;"), "{sql}");
            assert!(crate::dbms::sql_server::syntax::check_all(sql).is_empty());
            assert!(!sql.contains("CREATE TABLE"));
            assert!(!editor.queries.is_running());
        }
    }
}

#[test]
fn object_default_context_menus_script_leaf_and_folders_without_syntax_issues() {
    use crate::ddl::metadata::ColumnDefinition;
    for under_table in [false, true] {
        for folder in [false, true] {
            let mut editor = object_scripting_editor();
            for (table, suffix) in editor.diagram.models[0].physical_models[0]
                .schema
                .tables
                .iter_mut()
                .zip(["First", "Second"])
            {
                table.native.as_mut().unwrap().columns.insert(
                    "ID".into(),
                    ColumnDefinition {
                        default: Some((format!("DF_{suffix}"), "((0))".into())),
                        ..Default::default()
                    },
                );
            }
            let ctx = egui::Context::default();
            ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
            if under_table {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, "dbo.First").unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
            }
            let label = if under_table {
                "Default constraints (1)"
            } else {
                "Default constraints (2)"
            };
            if folder {
                click_label(&mut editor, &ctx, label, egui::PointerButton::Secondary);
                click_label(
                    &mut editor,
                    &ctx,
                    "Script default constraints",
                    egui::PointerButton::Primary,
                );
            } else {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, label).unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
                let label = if under_table {
                    "DF_First"
                } else {
                    "DF_First (dbo.First)"
                };
                click_label(&mut editor, &ctx, label, egui::PointerButton::Primary);
                assert!(editor.explorer.selection.is_some());
                click_label(&mut editor, &ctx, label, egui::PointerButton::Secondary);
                click_label(
                    &mut editor,
                    &ctx,
                    "Script default constraint",
                    egui::PointerButton::Primary,
                );
            }
            let DesignTab::Query(id) = editor.active_tab else {
                panic!("default script not opened: {:?}", editor.error)
            };
            let sql = editor.queries.sql(id);
            assert!(
                sql.contains("ADD CONSTRAINT DF_First DEFAULT ((0)) FOR ID;"),
                "{sql}"
            );
            assert_eq!(
                sql.contains("ADD CONSTRAINT DF_Second"),
                folder && !under_table
            );
            assert!(crate::dbms::sql_server::syntax::check_all(sql).is_empty());
            assert!(!sql.contains("CREATE TABLE"));
            assert!(!editor.queries.is_running());
        }
    }
}

#[test]
fn object_check_context_menus_script_leaf_and_folders_offline() {
    use crate::ddl::metadata::CheckDefinition;
    for under_table in [false, true] {
        for folder in [false, true] {
            let mut editor = object_scripting_editor();
            for (table, suffix) in editor.diagram.models[0].physical_models[0]
                .schema
                .tables
                .iter_mut()
                .zip(["First", "Second"])
            {
                table.native.as_mut().unwrap().checks.push(CheckDefinition {
                    name: format!("CK_{suffix}"),
                    expression: "[ID] > 0".into(),
                    ..Default::default()
                });
            }
            let ctx = egui::Context::default();
            ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
            if under_table {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, "dbo.First").unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
            }
            let label = if under_table {
                "Check constraints (1)"
            } else {
                "Check constraints (2)"
            };
            if folder {
                click_label(&mut editor, &ctx, label, egui::PointerButton::Secondary);
                click_label(
                    &mut editor,
                    &ctx,
                    "Script check constraints",
                    egui::PointerButton::Primary,
                );
            } else {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, label).unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
                click_label(
                    &mut editor,
                    &ctx,
                    if under_table {
                        "CK_First"
                    } else {
                        "CK_First (dbo.First)"
                    },
                    egui::PointerButton::Primary,
                );
                assert!(editor.explorer.selection.is_some());
                click_label(
                    &mut editor,
                    &ctx,
                    if under_table {
                        "CK_First"
                    } else {
                        "CK_First (dbo.First)"
                    },
                    egui::PointerButton::Secondary,
                );
                click_label(
                    &mut editor,
                    &ctx,
                    "Script check constraint",
                    egui::PointerButton::Primary,
                );
            }
            let DesignTab::Query(id) = editor.active_tab else {
                panic!("check script not opened: {:?}", editor.error)
            };
            let sql = editor.queries.sql(id);
            assert!(
                sql.contains("ADD CONSTRAINT CK_First CHECK ([ID] > 0)"),
                "{sql}"
            );
            assert_eq!(
                sql.contains("ADD CONSTRAINT CK_Second"),
                folder && !under_table
            );
            assert!(!sql.contains("CREATE TABLE"));
            assert!(!editor.queries.is_running());
        }
    }
}

#[test]
fn object_index_context_menus_script_leaf_and_folder_in_both_locations() {
    for under_table in [false, true] {
        for folder in [false, true] {
            let mut editor = object_scripting_editor();
            editor.index_folder_placement = if under_table {
                crate::storage::IndexFolderPlacement::UnderTables
            } else {
                crate::storage::IndexFolderPlacement::BesideTables
            };
            let ctx = egui::Context::default();
            ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
            if under_table {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let pos = text_left(&output, "dbo.First").unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
            }
            if folder {
                click_label(
                    &mut editor,
                    &ctx,
                    if under_table {
                        "Indexes (1)"
                    } else {
                        "Indexes (2)"
                    },
                    egui::PointerButton::Secondary,
                );
                click_label(
                    &mut editor,
                    &ctx,
                    "Script indexes",
                    egui::PointerButton::Primary,
                );
            } else {
                let output = ui_frame(&mut editor, &ctx, vec![]);
                let label = if under_table {
                    "Indexes (1)"
                } else {
                    "Indexes (2)"
                };
                let pos = text_left(&output, label).unwrap() - egui::vec2(12.0, 0.0);
                pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
                ui_frame(&mut editor, &ctx, vec![]);
                click_label(
                    &mut editor,
                    &ctx,
                    if under_table {
                        "IX_First"
                    } else {
                        "IX_First (dbo.First)"
                    },
                    egui::PointerButton::Secondary,
                );
                click_label(
                    &mut editor,
                    &ctx,
                    "Script index",
                    egui::PointerButton::Primary,
                );
            }
            let DesignTab::Query(id) = editor.active_tab else {
                panic!("index script not opened")
            };
            let sql = editor.queries.sql(id);
            assert!(sql.contains("CREATE NONCLUSTERED INDEX IX_First ON dbo.First"));
            assert_eq!(
                sql.contains("CREATE NONCLUSTERED INDEX IX_Second"),
                folder && !under_table
            );
            assert!(!sql.contains("CREATE TABLE"));
            assert!(!editor.queries.is_running());
        }
    }
}

#[test]
fn object_view_and_views_folder_context_menus_open_stored_definitions() {
    for folder in [false, true] {
        let mut editor = object_scripting_editor();
        let ctx = egui::Context::default();
        ctx.style_mut_of(ctx.theme(), |style| style.animation_time = 0.0);
        if folder {
            click_label(
                &mut editor,
                &ctx,
                "Views (1)",
                egui::PointerButton::Secondary,
            );
            click_label(
                &mut editor,
                &ctx,
                "Script views",
                egui::PointerButton::Primary,
            );
        } else {
            let output = ui_frame(&mut editor, &ctx, vec![]);
            let pos = text_left(&output, "Views (1)").unwrap() - egui::vec2(12.0, 0.0);
            pointer_click(&mut editor, &ctx, pos, egui::PointerButton::Primary);
            ui_frame(&mut editor, &ctx, vec![]);
            click_label(
                &mut editor,
                &ctx,
                "dbo.MyView",
                egui::PointerButton::Secondary,
            );
            click_label(
                &mut editor,
                &ctx,
                "Script view",
                egui::PointerButton::Primary,
            );
        }
        let DesignTab::Query(id) = editor.active_tab else {
            panic!(
                "view script not opened (folder={folder}), error={:?}, tabs={}",
                editor.error,
                editor.queries.tabs.len()
            )
        };
        assert!(
            editor
                .queries
                .sql(id)
                .contains("CREATE VIEW dbo.MyView AS SELECT 1 AS ID")
        );
        assert!(!editor.queries.is_running());
    }
}

#[test]
fn object_actual_scripts_use_the_selected_snapshot_offline_without_mutating_the_model() {
    use crate::ddl::object_script::ObjectScript;
    let mut editor = object_scripting_editor();
    let source = DatabaseSource::SqlServer {
        profile_name: "not saved".into(),
        host: "does-not-exist.invalid".into(),
        port: "1433".into(),
        database: "snapshot".into(),
        windows_auth: false,
        ca_file: String::new(),
        trust_server_certificate: false,
    };
    editor.diagram.models[0].physical_models[0]
        .actuals
        .push(ActualDatabase {
            name: "Snapshot".into(),
            source: source.clone(),
        });
    let mut snapshot = editor.diagram.models[0].physical_models[0].schema.clone();
    let table_id = snapshot.tables[0].id;
    snapshot.tables[0].name = "ActualOnly".into();
    snapshot.tables[0].native.as_mut().unwrap().checks.push(
        crate::ddl::metadata::CheckDefinition {
            name: "CK_Actual".into(),
            expression: "[ID] > 0".into(),
            disabled: true,
            untrusted: true,
            not_for_replication: true,
            no_inherit: false,
            unnamed: false,
        },
    );
    snapshot.tables[0].native.as_mut().unwrap().columns.insert(
        "ID".into(),
        crate::ddl::metadata::ColumnDefinition {
            default: Some(("DF_Actual".into(), "(getdate())".into())),
            ..Default::default()
        },
    );
    let from_column = snapshot.tables[0].columns[0].id;
    let to_table = snapshot.tables[1].id;
    let to_column = snapshot.tables[1].columns[0].id;
    snapshot.tables[0]
        .native
        .as_mut()
        .unwrap()
        .foreign_keys
        .insert(
            "actual_fk".into(),
            crate::ddl::metadata::ForeignKeyDefinition {
                name: "FK_Actual".into(),
                delete_action: "CASCADE".into(),
                disabled: true,
                untrusted: true,
                ..Default::default()
            },
        );
    snapshot.relationships.push(crate::diagram::Relationship {
        id: 999,
        from_table: table_id,
        from_column,
        to_table,
        to_column,
        foreign_key: Some(crate::diagram::ForeignKeyPart {
            group: "actual_fk".into(),
            ordinal: 0,
            count: 1,
            from_table: table_id,
            from_column,
            to_table,
            to_column,
            show_multiple_connectors: false,
        }),
    });
    editor.explorer.live.insert((0, source.clone()), snapshot);
    let before = serde_json::to_string(&editor.diagram).unwrap();
    editor
        .script_object(
            0,
            ModelKind::Actual(source.clone()),
            ObjectScript::Index(table_id, Some("IX_First".into())),
        )
        .unwrap();
    let tab = editor.queries.tabs.last().unwrap();
    assert!(tab.sql.contains("ON dbo.ActualOnly"));
    assert!(tab.sql.contains("Last-refreshed actual database snapshot"));
    assert_eq!(tab.source, Some(source));
    assert!(matches!(
        tab.session.connection_state(),
        crate::editor::query_session::ConnectionState::Disconnected
    ));
    assert!(editor.explorer.table_script.is_none());
    assert!(editor.explorer.worker.is_none());
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    editor
        .script_object(
            0,
            ModelKind::Actual(editor.queries.tabs.last().unwrap().source.clone().unwrap()),
            ObjectScript::Check(table_id, "CK_Actual".into()),
        )
        .unwrap();
    let tab = editor.queries.tabs.last().unwrap();
    assert!(tab.sql.contains("ALTER TABLE dbo.ActualOnly WITH NOCHECK ADD CONSTRAINT CK_Actual CHECK NOT FOR REPLICATION ([ID] > 0)"));
    assert!(
        tab.sql
            .contains("ALTER TABLE dbo.ActualOnly NOCHECK CONSTRAINT CK_Actual;")
    );
    assert!(tab.sql.contains("Last-refreshed actual database snapshot"));
    assert!(!editor.queries.is_running());
    assert!(editor.explorer.worker.is_none());
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    editor
        .script_object(
            0,
            ModelKind::Actual(editor.queries.tabs.last().unwrap().source.clone().unwrap()),
            ObjectScript::Default(table_id, "DF_Actual".into()),
        )
        .unwrap();
    let tab = editor.queries.tabs.last().unwrap();
    assert!(tab.sql.contains(
        "ALTER TABLE dbo.ActualOnly ADD CONSTRAINT DF_Actual DEFAULT (getdate()) FOR ID;"
    ));
    assert!(tab.sql.contains("Last-refreshed actual database snapshot"));
    assert!(crate::dbms::sql_server::syntax::check_all(&tab.sql).is_empty());
    assert!(!editor.queries.is_running());
    assert!(editor.explorer.worker.is_none());
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    editor
        .script_object(
            0,
            ModelKind::Actual(editor.queries.tabs.last().unwrap().source.clone().unwrap()),
            ObjectScript::ForeignKey(table_id, "FK_Actual".into()),
        )
        .unwrap();
    let tab = editor.queries.tabs.last().unwrap();
    assert!(tab.sql.contains("ALTER TABLE dbo.ActualOnly WITH NOCHECK ADD CONSTRAINT FK_Actual FOREIGN KEY (ID) REFERENCES dbo.Second (ID) ON DELETE CASCADE;"));
    assert!(
        tab.sql
            .contains("ALTER TABLE dbo.ActualOnly NOCHECK CONSTRAINT FK_Actual;")
    );
    assert!(tab.sql.contains("Last-refreshed actual database snapshot"));
    assert!(crate::dbms::sql_server::syntax::check_all(&tab.sql).is_empty());
    assert!(!editor.queries.is_running());
    assert!(editor.explorer.worker.is_none());
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
}

fn object_scripting_editor() -> Editor {
    use crate::ddl::metadata::{IndexDefinition, TableDefinition};
    let mut editor = Editor::new(Err("no settings".into()));
    editor.diagram.add_table();
    editor.diagram.add_table();
    for (table, suffix) in editor.diagram.tables.iter_mut().zip(["First", "Second"]) {
        table.schema_name = Some("dbo".into());
        table.name = suffix.into();
        table.columns[0].name = "ID".into();
        table.columns[0].data_type = "int".into();
        table.native = Some(TableDefinition {
            original_name: table.name.clone(),
            original_schema: table.schema_name.clone(),
            original_columns: table.columns.clone(),
            indexes: vec![IndexDefinition {
                name: format!("IX_{suffix}"),
                kind: "NONCLUSTERED".into(),
                columns: vec![("ID".into(), false)],
                ..Default::default()
            }],
            ..Default::default()
        });
    }
    let schema = Schema {
        tables: editor.diagram.tables.clone(),
        relationships: vec![],
        refresh_baseline: None,
        island_names: vec![],
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        views: vec![crate::diagram::models::DatabaseView {
            name: "MyView".into(),
            schema_name: Some("dbo".into()),
            definition: Some("CREATE VIEW dbo.MyView AS SELECT 1 AS ID;".into()),
            postgres_materialized: None, sql_server: None,
            triggers: Vec::new(),
        }],
    };
    let mut logical = schema.clone();
    logical.tables[0].name = "logical_only".into();
    logical.tables.truncate(1);
    logical.views.clear();
    editor.diagram.models.push(ImportedModels {
        name: "Script objects".into(),
        logical,
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            schema,
            dbms: Some(Dbms::SqlServer),
            presentation: Default::default(),
            actuals: vec![],
        }],
    });
    editor
}

#[test]
fn physical_tables_collection_has_a_separate_script_command_using_edits() {
    let mut editor = Editor::new(Err("no settings".into()));
    editor.diagram.add_table();
    let schema = Schema {
        tables: editor.diagram.tables.clone(),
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
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: Schema {
            tables: vec![],
            relationships: vec![],
            procedures: Vec::new(),
            functions: Vec::new(),
            sequences: Vec::new(),
            synonyms: Vec::new(),
            catalog: Default::default(),
            views: Vec::new(),
            refresh_baseline: None,
            island_names: vec![],
        },
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            presentation: Default::default(),
            schema,
            dbms: Some(Dbms::Sqlite),
            actuals: vec![],
        }],
    });
    editor.open_physical(0, 0);
    editor
        .physical_editors
        .get_mut(&(0, 0))
        .unwrap()
        .diagram
        .tables[0]
        .name = "Edited physical".into();
    let ctx = egui::Context::default();
    editor.sync_physical(0, 0, false);
    click_label(
        &mut editor,
        &ctx,
        "Tables (1)",
        egui::PointerButton::Secondary,
    );
    click_label(
        &mut editor,
        &ctx,
        "Script tables",
        egui::PointerButton::Primary,
    );
    let DesignTab::Query(id) = editor.active_tab else {
        panic!("table script not selected")
    };
    assert!(editor.queries.sql(id).contains("\"Edited physical\""));
    assert!(editor.diagram.models[0].logical.tables.is_empty());
}

#[test]
fn logical_generated_physical_tables_script_offline_with_an_unreachable_actual() {
    let mut editor = Editor::new(Err("no settings".into()));
    editor.diagram.add_table();
    let logical = Schema {
        tables: editor.diagram.tables.clone(),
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
    let schema =
        crate::physical_generation::generate(&logical, crate::system(Dbms::SqlServer)).unwrap();
    editor.diagram.models.push(ImportedModels {
        name: "Offline design".into(),
        logical,
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            presentation: Default::default(),
            schema,
            dbms: Some(Dbms::SqlServer),
            actuals: vec![ActualDatabase {
                name: "Unreachable".into(),
                source: DatabaseSource::SqlServer {
                    profile_name: "not saved".into(),
                    host: "does-not-exist.invalid".into(),
                    port: "1433".into(),
                    database: "example".into(),
                    windows_auth: false,
                    ca_file: String::new(),
                    trust_server_certificate: false,
                },
            }],
        }],
    });
    let ctx = egui::Context::default();
    editor
        .script_tables(0, ModelKind::Physical(0), &ctx)
        .unwrap();
    assert!(editor.explorer.table_script.is_none());
    let DesignTab::Query(id) = editor.active_tab else {
        panic!("offline script not selected")
    };
    assert!(editor.queries.sql(id).contains("CREATE TABLE table_1"));
    assert!(editor.queries.sql(id).contains("int NOT NULL"));
}

#[test]
fn actual_table_scripting_reads_fresh_database_without_replacing_physical_model() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("actual.db");
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute_batch("CREATE TABLE original (id INTEGER PRIMARY KEY);")
        .unwrap();
    let preview = crate::dbms::sqlite::import::infer_file(&path).unwrap();
    let schema = physical_schema(&preview).unwrap();
    let source = DatabaseSource::Sqlite { path };
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            presentation: Default::default(),
            schema: schema.clone(),
            dbms: Some(Dbms::Sqlite),
            actuals: vec![ActualDatabase {
                name: "actual".into(),
                source: source.clone(),
            }],
        }],
    });
    editor
        .explorer
        .live
        .insert((0, source.clone()), schema.clone());
    connection
        .execute_batch("ALTER TABLE original RENAME TO fresh;")
        .unwrap();
    let ctx = egui::Context::default();
    editor
        .script_tables(0, ModelKind::Actual(source), &ctx)
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while editor.explorer.table_script.is_some() && std::time::Instant::now() < deadline {
        crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
            editor.show_creation_text(root.ctx())
        });
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(editor.explorer.table_script.is_none());
    assert!(editor.error.is_none(), "{:?}", editor.error);
    let DesignTab::Query(id) = editor.active_tab else {
        panic!("actual script not selected")
    };
    assert!(editor.queries.sql(id).contains("CREATE TABLE fresh"));
    assert!(editor.diagram.models[0].physical_models[0].schema == schema);
}

#[test]
fn imported_definitions_bind_to_snapshot_ids_and_preserve_column_edits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.db");
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("CREATE TABLE items (id INTEGER PRIMARY KEY);")
        .unwrap();
    let mut preview = crate::dbms::sqlite::import::infer_file(&path).unwrap();
    preview.native_types[0][0] = "int".into();
    preview.table_definitions = vec![crate::ddl::metadata::TableDefinition {
        original_name: "items".into(),
        columns: [(
            "id".into(),
            crate::ddl::metadata::ColumnDefinition {
                identity: Some("IDENTITY(1,1)".into()),
                ..Default::default()
            },
        )]
        .into(),
        ..Default::default()
    }];
    let source = physical_schema(&preview).unwrap();
    preview.table_definitions[0].original_columns = source.tables[0].columns.clone();
    preview.tables[0].columns[0].name = "Renamed".into();
    let renamed = physical_schema(&preview).unwrap();
    assert!(
        crate::ddl::script_tables(&renamed, crate::system(Dbms::SqlServer), Default::default())
            .unwrap()
            .contains("Renamed int IDENTITY(1,1)")
    );
}

#[test]
fn refreshing_alias_type_metadata_preserves_sql_and_displays_inherited_length() {
    use crate::ddl::metadata::{ColumnDefinition, TableDefinition, alias_column_metadata};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("alias.db");
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("CREATE TABLE AddressType (Name TEXT NOT NULL);")
        .unwrap();
    let mut preview = crate::dbms::sqlite::import::infer_file(&path).unwrap();
    preview.native_types[0][0] = "[dbo].[Name]".into();
    preview.tables[0].columns[0].data_type = "TEXT".into();
    preview.tables[0].columns[0].length = Some(50);
    preview.table_definitions = vec![TableDefinition {
        original_name: "AddressType".into(),
        columns: [(
            "Name".into(),
            ColumnDefinition {
                alias_base_type: Some("nvarchar(50)".into()),
                alias_length: Some(50),
                ..Default::default()
            },
        )]
        .into(),
        ..Default::default()
    }];
    let physical = physical_schema(&preview).unwrap();
    let logical = Schema::from_plan(&preview.plan().unwrap());
    let mut old = physical.clone();
    old.tables[0].native = None;
    let source = DatabaseSource::SqlServer {
        profile_name: "offline".into(),
        host: "localhost".into(),
        port: "1433".into(),
        database: "AdventureWorks".into(),
        windows_auth: true,
        ca_file: String::new(),
        trust_server_certificate: false,
    };
    let mut editor = Editor::new(Err("no settings".into()));
    editor.diagram.models.push(ImportedModels {
        name: "model".into(),
        logical: logical.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            schema: old,
            dbms: Some(Dbms::SqlServer),
            presentation: Default::default(),
            actuals: vec![ActualDatabase {
                name: "actual".into(),
                source: source.clone(),
            }],
        }],
    });
    editor.open_physical(0, 0);
    editor
        .apply_model_refresh((0, source), logical, physical)
        .unwrap();
    let schema = &editor.diagram.models[0].physical_models[0].schema;
    let table = &schema.tables[0];
    let column = &table.columns[0];
    assert_eq!(column.data_type, "[dbo].[Name]");
    assert_eq!(column.length, None);
    assert_eq!(
        alias_column_metadata(table, column).unwrap().alias_length,
        Some(50)
    );
    let sql = crate::ddl::script_tables(schema, crate::system(Dbms::SqlServer), Default::default())
        .unwrap();
    assert!(sql.contains("Name dbo.Name NOT NULL"), "{sql}");
    assert!(!sql.contains("[dbo].[Name](50)"));
    let roundtrip: Schema = serde_json::from_str(&serde_json::to_string(schema).unwrap()).unwrap();
    assert!(roundtrip == *schema);
    let child = editor.physical_editors.get_mut(&(0, 0)).unwrap();
    child.click_table(child.diagram.tables[0].id);
    let ctx = egui::Context::default();
    let output = crate::editor::test_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
            ..Default::default()
        },
        |root| {
            egui::CentralPanel::default().show(root, |ui| child.inspector(ui));
        },
    );
    assert!(find_text(&output, "50").is_some());
    let table = &mut child.diagram.tables[0];
    table.columns[0].data_type = "int".into();
    assert!(alias_column_metadata(table, &table.columns[0]).is_none());
}

#[test]
fn explorer_marks_all_physical_tables_with_invalid_types() {
    let mut editor = Editor::new(Err("no settings".into()));
    for _ in 0..3 {
        editor.diagram.add_table();
    }
    let logical = Schema {
        tables: editor.diagram.tables.clone(),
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
    let mut physical = logical.clone();
    for (index, table) in physical.tables[..2].iter_mut().enumerate() {
        table.columns[0].primary_key = false;
        if index == 0 {
            table.columns[0].data_type = "nvarchar".into();
            table.columns[0].length = None;
        } else {
            table.columns[0].data_type = "TEXT".into();
            table.columns[0].length = Some(25);
        }
    }
    physical.tables[2].columns[0].data_type = "int".into();
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical,
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            presentation: Default::default(),
            schema: physical,
            dbms: Some(Dbms::SqlServer),
            actuals: vec![],
        }],
    });
    let ctx = egui::Context::default();
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "SQL Server physical model — 2 invalid tables").is_some());
    assert!(find_text(&output, "table_1 (invalid type)").is_some());
    assert!(find_text(&output, "table_2 (invalid type)").is_some());
    assert!(find_text(&output, "table_3 (invalid type)").is_none());
    let error_color = ctx.style_of(ctx.theme()).visuals.error_fg_color;
    assert!(output.shapes.iter().any(|shape| matches!(
        &shape.shape,
        egui::Shape::Text(text)
            if text.galley.job.text.contains("SQL Server physical model")
                && text.galley.job.sections.iter().any(|section| section.format.color == error_color)
    )));
}

#[test]
fn logical_show_full_from_any_model_reopens_only_existing_canvas() {
    let mut editor = Editor::new(Err("no settings".into()));
    let id = editor.diagram.add_table();
    editor.click_table(id);
    for name in ["First model", "Second model"] {
        editor.diagram.models.push(ImportedModels {
            name: name.into(),
            logical: Schema {
                tables: vec![],
                relationships: vec![],
                procedures: Vec::new(),
                functions: Vec::new(),
                sequences: Vec::new(),
                synonyms: Vec::new(),
                catalog: Default::default(),
                views: Vec::new(),
                refresh_baseline: None,
                island_names: vec![],
            },
            physical_models: vec![],
        });
    }

    let diagram = serde_json::to_value(&editor.diagram).unwrap();
    let ctx = egui::Context::default();
    for index in 0..2 {
        editor.active_tab = DesignTab::Grid;
        let output = ui_frame(&mut editor, &ctx, vec![]);
        let positions: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().trim() == "Logical model" => {
                    Some(t.pos + t.galley.size() / 2.0)
                }
                _ => None,
            })
            .collect();
        pointer_click(
            &mut editor,
            &ctx,
            positions[index],
            egui::PointerButton::Secondary,
        );
        click_label(&mut editor, &ctx, "Show full", egui::PointerButton::Primary);
        assert!(
            editor.design_tab_open(DesignTab::Logical),
            "open tab disables Show full"
        );
        assert_eq!(
            editor.active_tab,
            DesignTab::Grid,
            "disabled action cannot select an already open tab"
        );
        let escape = key_event(egui::Key::Escape, egui::Modifiers::NONE);
        ui_frame(&mut editor, &ctx, vec![escape]);
        editor.close_design_tab(DesignTab::Logical);
        let output = ui_frame(&mut editor, &ctx, vec![]);
        let positions: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().trim() == "Logical model" => {
                    Some(t.pos + t.galley.size() / 2.0)
                }
                _ => None,
            })
            .collect();
        pointer_click(
            &mut editor,
            &ctx,
            positions[index],
            egui::PointerButton::Secondary,
        );
        click_label(&mut editor, &ctx, "Show full", egui::PointerButton::Primary);
        assert_eq!(editor.active_tab, DesignTab::Logical);
        assert!(editor.design_tab_open(DesignTab::Logical));
        assert_eq!(serde_json::to_value(&editor.diagram).unwrap(), diagram);
    }
}

#[test]
fn root_context_rename_cancel_save_and_undo() {
    let mut editor = Editor::new(Err("no settings".into()));
    editor.diagram.models.push(ImportedModels {
        name: "Original database".into(),
        logical: Schema {
            tables: vec![],
            relationships: vec![],
            procedures: Vec::new(),
            functions: Vec::new(),
            sequences: Vec::new(),
            synonyms: Vec::new(),
            catalog: Default::default(),
            views: Vec::new(),
            refresh_baseline: None,
            island_names: vec![],
        },
        physical_models: vec![],
    });
    editor.reset_history();
    let ctx = egui::Context::default();
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "Rename").is_none());
    assert!(find_text(&output, "Update logical from design...").is_none());
    click_label(
        &mut editor,
        &ctx,
        "Original database",
        egui::PointerButton::Secondary,
    );
    click_label(&mut editor, &ctx, "Rename", egui::PointerButton::Primary);
    ui_frame(&mut editor, &ctx, vec![]);
    ui_frame(
        &mut editor,
        &ctx,
        vec![
            key_event(egui::Key::A, egui::Modifiers::COMMAND),
            egui::Event::Text("Cancelled".into()),
        ],
    );
    ui_frame(
        &mut editor,
        &ctx,
        vec![key_event(egui::Key::Escape, egui::Modifiers::NONE)],
    );
    assert_eq!(editor.diagram.models[0].name, "Original database");
    click_label(
        &mut editor,
        &ctx,
        "Original database",
        egui::PointerButton::Secondary,
    );
    click_label(&mut editor, &ctx, "Rename", egui::PointerButton::Primary);
    ui_frame(&mut editor, &ctx, vec![]);
    ui_frame(
        &mut editor,
        &ctx,
        vec![
            key_event(egui::Key::A, egui::Modifiers::COMMAND),
            egui::Event::Text("Renamed database".into()),
        ],
    );
    ui_frame(
        &mut editor,
        &ctx,
        vec![key_event(egui::Key::Enter, egui::Modifiers::NONE)],
    );
    assert_eq!(editor.diagram.models[0].name, "Renamed database");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("diagram.json");
    editor.save_diagram(&path).unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("Renamed database"));
    editor.error = None;
    let history_frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 200.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| editor.history_buttons(ui));
            },
        )
    };
    let output = history_frame(&mut editor, vec![]);
    let pos = find_text(&output, "Undo").unwrap();
    let pointer = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    history_frame(
        &mut editor,
        vec![egui::Event::PointerMoved(pos), pointer(true)],
    );
    history_frame(&mut editor, vec![pointer(false)]);
    assert_eq!(editor.diagram.models[0].name, "Original database");
    let output = history_frame(&mut editor, vec![]);
    let pos = find_text(&output, "Redo").unwrap();
    let pointer = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    history_frame(
        &mut editor,
        vec![egui::Event::PointerMoved(pos), pointer(true)],
    );
    history_frame(&mut editor, vec![pointer(false)]);
    assert_eq!(editor.diagram.models[0].name, "Renamed database");
}

#[test]
fn unmatched_table_selection_is_independent_and_has_details() {
    let mut editor = Editor::new(Err("no settings".into()));
    let id = editor.diagram.add_table();
    editor.diagram.tables[0].name = "Canvas".into();
    let mut unmatched = editor.diagram.tables[0].clone();
    unmatched.id += 100;
    unmatched.name = "Snapshot only".into();
    unmatched.columns[0].name = "Snapshot column".into();
    let schema = Schema {
        tables: vec![unmatched.clone()],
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
    editor.diagram.models.push(ImportedModels {
        name: "Snapshot".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            presentation: Default::default(),
            dbms: Some(Dbms::Sqlite),
            schema,
            actuals: vec![],
        }],
    });
    editor.click_table(id);
    let ctx = egui::Context::default();
    let output = ui_frame(&mut editor, &ctx, vec![]);
    let mut icon = text_left(&output, "Snapshot only").unwrap();
    icon.x += 6.0;
    pointer_click(&mut editor, &ctx, icon, egui::PointerButton::Primary);
    assert_eq!(
        editor.explorer.selection,
        Some(Node::Schema(
            0,
            ModelKind::Logical,
            SchemaNode::Table(TableLocation::Tables, unmatched.id)
        ))
    );
    assert_eq!(editor.selected, None);
    assert!(editor.selected_tables.is_empty());
    let output = ui_frame(&mut editor, &ctx, vec![]);
    let highlight = ctx.style_of(ctx.theme()).visuals.selection.bg_fill;
    assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(rect) if rect.fill == highlight && rect.rect.contains(icon))));
    let color = egui::Color32::from_rgb(
        unmatched.header_color[0],
        unmatched.header_color[1],
        unmatched.header_color[2],
    );
    assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(rect) if rect.fill == color && rect.rect.contains(icon))));
    assert!(find_text(&output, "Model table").is_some());
    assert!(output.shapes.iter().any(|s| match &s.shape {
        egui::Shape::Text(t) => t.galley.text().contains("Snapshot column"),
        _ => false,
    }));
    click_label(
        &mut editor,
        &ctx,
        "SQLite physical model",
        egui::PointerButton::Primary,
    );
    assert_eq!(editor.explorer.selection, Some(Node::Physical(0, 0)));
    assert!(find_text(&ui_frame(&mut editor, &ctx, vec![]), "Physical model").is_some());
    editor.click_table(id);
    assert!(editor.explorer.selection.is_none());
}

#[test]
fn same_named_snapshot_does_not_target_the_independent_canvas_editor() {
    let mut editor = Editor::new(Err("no settings".into()));
    editor.diagram.add_table();
    editor.diagram.tables[0].name = "Canvas table".into();
    let schema = Schema {
        tables: editor.diagram.tables.clone(),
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
    editor.diagram.models.push(ImportedModels {
        name: "Model".into(),
        logical: schema,
        physical_models: vec![],
    });
    let ctx = egui::Context::default();
    click_label(
        &mut editor,
        &ctx,
        "Canvas table",
        egui::PointerButton::Primary,
    );
    assert_eq!(editor.selected, None);
    assert!(find_text(&ui_frame(&mut editor, &ctx, vec![]), "+ Add column").is_some());
    assert!(find_text(&ui_frame(&mut editor, &ctx, vec![]), "Model table").is_some());
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "Logical model (database-independent)").is_some());
    assert!(find_text(&output, "Logical type").is_some());
    assert!(find_text(&output, "Native type").is_none());
    click_label(
        &mut editor,
        &ctx,
        "Logical model",
        egui::PointerButton::Primary,
    );
    assert!(editor.selected.is_none());
    assert!(editor.selected_tables.is_empty());
    assert!(find_text(&ui_frame(&mut editor, &ctx, vec![]), "Delete table").is_none());
}

#[test]
fn logical_explorer_edits_its_model_with_undo_and_save_without_changing_other_schemas() {
    use er_diagrams::test_support::editor::table_details::TableEdit;
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Err("no settings".into()));
    let id = editor.diagram.add_table();
    let schema = Schema {
        tables: editor.diagram.tables.clone(),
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
    editor.diagram.models.push(ImportedModels {
        name: "Editable logical".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            schema: schema.clone(),
            dbms: Some(Dbms::Sqlite),
            presentation: Default::default(),
            actuals: vec![],
        }],
    });
    editor.diagram.models.push(editor.diagram.models[0].clone());
    editor.reset_history();
    editor.explorer.selection = Some(Node::Schema(
        0,
        ModelKind::Logical,
        SchemaNode::Table(TableLocation::Tables, id),
    ));
    let original_canvas = editor.diagram.tables.clone();
    let ctx = egui::Context::default();
    let output = ui_frame(&mut editor, &ctx, vec![]);
    for label in ["Logical type", "+ Add column", "+ Add relationship"] {
        assert!(find_text(&output, label).is_some(), "{label}");
    }
    click_label(
        &mut editor,
        &ctx,
        "+ Add column",
        egui::PointerButton::Primary,
    );
    assert_eq!(editor.diagram.models[0].logical.tables[0].columns.len(), 2);
    assert!(editor.diagram.tables == original_canvas);
    editor.undo();
    assert_eq!(editor.diagram.models[0].logical.tables[0].columns.len(), 1);
    editor.redo();
    assert_eq!(editor.diagram.models[0].logical.tables[0].columns.len(), 2);
    let mut column = editor.diagram.models[0].logical.tables[0].columns[1].clone();
    column.name = "Description".into();
    column.data_type = "TEXT".into();
    column.length = Some(50);
    editor.apply_logical_table_edits(
        0,
        id,
        vec![
            TableEdit::Rename("RenamedLogical".into()),
            TableEdit::UpdateColumn(column),
            TableEdit::SetLookup(true),
        ],
    );
    editor.capture_toolbar_edit();
    assert!(editor.diagram.tables == original_canvas);
    assert!(editor.diagram.models[0].physical_models[0].schema == schema);
    assert!(editor.diagram.models[1].logical == schema);
    let path = dir.path().join("logical.json");
    crate::storage::save_diagram(&path, &editor.diagram).unwrap();
    let saved = crate::storage::load_diagram(&path).unwrap();
    assert_eq!(saved.models[0].logical.tables[0].name, "RenamedLogical");
    assert!(saved.models[0].logical.tables[0].is_lookup);
    assert_eq!(
        saved.models[0].logical.tables[0].columns[1].length,
        Some(50)
    );
    editor.apply_logical_table_edits(0, id, vec![TableEdit::DeleteTable]);
    assert_eq!(editor.pending_delete_logical_model, Some(0));
    assert_eq!(editor.diagram.models[0].logical.tables.len(), 1);
    editor.confirm_delete();
    editor.capture_toolbar_edit();
    assert!(editor.diagram.models[0].logical.tables.is_empty());
    assert!(editor.diagram.tables == original_canvas);
    editor.undo();
    assert_eq!(editor.diagram.models[0].logical.tables.len(), 1);
    assert_eq!(
        editor.diagram.models[0].logical.tables[0].name,
        "RenamedLogical"
    );
}

#[test]
fn node_context_actions_and_actual_rename_are_scoped() {
    let mut editor = Editor::new(Err("no settings".into()));
    editor.error = None;
    let schema = Schema {
        tables: vec![],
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
    let source = DatabaseSource::Sqlite {
        path: "example.db".into(),
    };
    editor.diagram.models.push(ImportedModels {
        name: "Database".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            presentation: Default::default(),
            schema,
            dbms: Some(Dbms::Sqlite),
            actuals: vec![ActualDatabase {
                name: "Production".into(),
                source: source.clone(),
            }],
        }],
    });
    editor.reset_history();
    let ctx = egui::Context::default();
    let output = ui_frame(&mut editor, &ctx, vec![]);
    for label in [
        "Rename",
        "Update logical from design...",
        "Update from logical model",
        "Add actual database...",
        "Generate physical model",
    ] {
        assert!(find_text(&output, label).is_none());
    }
    click_label(
        &mut editor,
        &ctx,
        "Logical model",
        egui::PointerButton::Secondary,
    );
    assert!(
        find_text(
            &ui_frame(&mut editor, &ctx, vec![]),
            "Update logical from design..."
        )
        .is_some()
    );
    click_label(
        &mut editor,
        &ctx,
        "Update logical from design...",
        egui::PointerButton::Primary,
    );
    assert_eq!(editor.explorer.logical_update_confirmation, Some(0));
    editor.explorer.logical_update_confirmation = None;
    click_label(
        &mut editor,
        &ctx,
        "Physical models",
        egui::PointerButton::Secondary,
    );
    assert!(
        find_text(
            &ui_frame(&mut editor, &ctx, vec![]),
            "Generate physical model"
        )
        .is_some()
    );
    assert!(find_text(&ui_frame(&mut editor, &ctx, vec![]), "Update logical from physical model").is_none());
    ui_frame(
        &mut editor,
        &ctx,
        vec![key_event(egui::Key::Escape, egui::Modifiers::NONE)],
    );
    click_label(
        &mut editor,
        &ctx,
        "SQLite physical model",
        egui::PointerButton::Secondary,
    );
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "Update from logical model (match)").is_some());
    assert!(find_text(&output, "Add actual database...").is_some());
    click_label(
        &mut editor, &ctx, "Update from logical model (match)", egui::PointerButton::Primary,
    );
    assert!(editor.diagram.models[0].physical_models[0].schema.tables.is_empty());
    ui_frame(&mut editor, &ctx, vec![key_event(egui::Key::Escape, egui::Modifiers::NONE)]);
    editor.diagram.add_table();
    editor.diagram.models[0].logical.tables = editor.diagram.tables.clone();
    click_label(&mut editor, &ctx, "SQLite physical model", egui::PointerButton::Secondary);
    click_label(
        &mut editor,
        &ctx,
        "Update from logical model",
        egui::PointerButton::Primary,
    );
    assert_eq!(editor.diagram.models[0].physical_models[0].schema.tables.len(), 1);
    assert!(find_text(&ui_frame(&mut editor, &ctx, vec![]), "Update physical model — Database").is_none());
    editor.diagram.models[0].physical_models[0].schema.tables[0].columns[0].data_type = "TEXT".into();
    assert!(editor.reverse_update_model_label(0, 0).1);
    click_label(&mut editor, &ctx, "SQLite physical model", egui::PointerButton::Secondary);
    click_label(&mut editor, &ctx, "Update logical from physical model", egui::PointerButton::Primary);
    assert_eq!(editor.diagram.models[0].logical.tables[0].columns[0].data_type, "TEXT", "error: {:?}, physical: {}", editor.error, editor.diagram.models[0].physical_models[0].schema.tables[0].columns[0].data_type);
    click_label(
        &mut editor,
        &ctx,
        "Production",
        egui::PointerButton::Secondary,
    );
    assert_eq!(
        editor.explorer.selection,
        Some(Node::Actual(0, 0, source.clone()))
    );
    click_label(&mut editor, &ctx, "Rename", egui::PointerButton::Primary);
    ui_frame(&mut editor, &ctx, vec![]);
    ui_frame(
        &mut editor,
        &ctx,
        vec![
            key_event(egui::Key::A, egui::Modifiers::COMMAND),
            egui::Event::Text("Staging".into()),
        ],
    );
    ui_frame(
        &mut editor,
        &ctx,
        vec![key_event(egui::Key::Enter, egui::Modifiers::NONE)],
    );
    assert_eq!(
        editor.diagram.models[0].physical_models[0].actuals[0].name,
        "Staging"
    );
    assert_eq!(editor.diagram.models[0].name, "Database");
    assert_eq!(
        editor.diagram.models[0].physical_models[0].actuals[0].source,
        source
    );
}

#[test]
fn physical_folder_context_generates_a_model() {
    let mut editor = Editor::new(Err("no settings".into()));
    editor.error = None;
    editor.diagram.models.push(ImportedModels {
        name: "Database".into(),
        logical: Schema {
            tables: vec![],
            relationships: vec![],
            procedures: Vec::new(),
            functions: Vec::new(),
            sequences: Vec::new(),
            synonyms: Vec::new(),
            catalog: Default::default(),
            views: Vec::new(),
            refresh_baseline: None,
            island_names: vec![],
        },
        physical_models: vec![],
    });
    editor.reset_history();
    let ctx = egui::Context::default();
    click_label(
        &mut editor,
        &ctx,
        "Physical models",
        egui::PointerButton::Secondary,
    );
    click_label(&mut editor, &ctx, "SQLite", egui::PointerButton::Primary);
    assert_eq!(editor.diagram.models[0].physical_models.len(), 1);
    assert_eq!(
        editor.diagram.models[0].physical_models[0].dbms,
        Some(Dbms::Sqlite)
    );
}

#[test]
fn decomposition_nodes_are_independently_selectable_with_details() {
    let mut editor = Editor::new(Err("no settings".into()));
    for name in ["Alpha", "Beta", "Gamma", "Detached"] {
        editor.diagram.add_table();
        editor.diagram.tables.last_mut().unwrap().name = name.into();
    }
    let ids: Vec<_> = editor.diagram.tables.iter().map(|t| t.id).collect();
    editor.diagram.link_tables(ids[0], ids[1]).unwrap();
    editor.diagram.link_tables(ids[1], ids[0]).unwrap();
    editor.diagram.link_tables(ids[2], ids[0]).unwrap();
    let schema = Schema {
        tables: editor.diagram.tables.clone(),
        relationships: editor.diagram.relationships.clone(),
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    };
    let members = schema.decomposition().0[0].clone();
    let group = schema.cycle_groups(&members).0[0].clone();
    editor.diagram.models.push(ImportedModels {
        name: "Graph".into(),
        logical: schema,
        physical_models: vec![],
    });
    editor.explorer.width = 500.0;
    let ctx = egui::Context::default();
    let toggle = |editor: &mut Editor, label: &str| {
        let output = ui_frame(editor, &ctx, vec![]);
        let mut pos = text_left(&output, label).unwrap_or_else(|| panic!("missing toggle {label}"));
        pos.x -= 13.0;
        pointer_click(editor, &ctx, pos, egui::PointerButton::Primary);
    };
    click_label(
        &mut editor,
        &ctx,
        "Decomposition",
        egui::PointerButton::Primary,
    );
    assert_eq!(
        editor.explorer.selection,
        Some(Node::Schema(
            0,
            ModelKind::Logical,
            SchemaNode::Decomposition
        ))
    );
    assert!(find_text(&ui_frame(&mut editor, &ctx, vec![]), "Decomposition").is_some());
    toggle(&mut editor, "Decomposition");
    click_label(
        &mut editor,
        &ctx,
        "Island 1 (3)",
        egui::PointerButton::Primary,
    );
    assert_eq!(
        editor.explorer.selection,
        Some(Node::Schema(
            0,
            ModelKind::Logical,
            SchemaNode::Island(members.clone())
        ))
    );
    assert!(find_text(&ui_frame(&mut editor, &ctx, vec![]), "Island").is_some());
    toggle(&mut editor, "Island 1 (3)");
    click_label(
        &mut editor,
        &ctx,
        "Cycle groups (1)",
        egui::PointerButton::Primary,
    );
    assert_eq!(
        editor.explorer.selection,
        Some(Node::Schema(
            0,
            ModelKind::Logical,
            SchemaNode::Cycles(members.clone())
        ))
    );
    click_label(
        &mut editor,
        &ctx,
        "Cycle group 1 (2)",
        egui::PointerButton::Primary,
    );
    assert_eq!(
        editor.explorer.selection,
        Some(Node::Schema(
            0,
            ModelKind::Logical,
            SchemaNode::Cycle(members.clone(), group.clone())
        ))
    );
    assert!(find_text(&ui_frame(&mut editor, &ctx, vec![]), "Cycle group").is_some());
    toggle(&mut editor, "Cycle group 1 (2)");
    click_label(
        &mut editor,
        &ctx,
        "Non-cyclic tables (1)",
        egui::PointerButton::Primary,
    );
    assert_eq!(
        editor.explorer.selection,
        Some(Node::Schema(
            0,
            ModelKind::Logical,
            SchemaNode::NonCyclic(members)
        ))
    );
    click_label(
        &mut editor,
        &ctx,
        "Disconnected tables (1)",
        egui::PointerButton::Primary,
    );
    assert_eq!(
        editor.explorer.selection,
        Some(Node::Schema(
            0,
            ModelKind::Logical,
            SchemaNode::Disconnected
        ))
    );
    assert!(find_text(&ui_frame(&mut editor, &ctx, vec![]), "Disconnected tables").is_some());
}

#[test]
fn same_named_rows_keep_distinct_typed_selection_and_folders_collapse() {
    let mut editor = Editor::new(Err("no settings".into()));
    editor.diagram.add_table();
    editor.diagram.tables[0].name = "Shared".into();
    let table_id = editor.diagram.tables[0].id;
    let schema = Schema {
        tables: editor.diagram.tables.clone(),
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
    editor.diagram.models.push(ImportedModels {
        name: "Shared".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            presentation: Default::default(),
            schema,
            dbms: Some(Dbms::Sqlite),
            actuals: vec![],
        }],
    });
    editor.explorer.width = 500.0;
    let ctx = egui::Context::default();
    let output = ui_frame(&mut editor, &ctx, vec![]);
    let positions: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().trim() == "Shared" => {
                Some(t.pos + t.galley.size() / 2.0)
            }
            _ => None,
        })
        .collect();
    assert_eq!(positions.len(), 3);
    pointer_click(
        &mut editor,
        &ctx,
        positions[1],
        egui::PointerButton::Primary,
    );
    assert_eq!(
        editor.explorer.selection,
        Some(Node::Schema(
            0,
            ModelKind::Logical,
            SchemaNode::Table(TableLocation::Tables, table_id)
        ))
    );
    pointer_click(
        &mut editor,
        &ctx,
        positions[2],
        egui::PointerButton::Primary,
    );
    assert_eq!(
        editor.explorer.selection,
        Some(Node::Schema(
            0,
            ModelKind::Physical(0),
            SchemaNode::Table(TableLocation::Tables, table_id)
        ))
    );
    assert_eq!(editor.selected, None);
    let output = ui_frame(&mut editor, &ctx, vec![]);
    let mut arrow = text_left(&output, "Physical models").unwrap();
    arrow.x -= 13.0;
    pointer_click(&mut editor, &ctx, arrow, egui::PointerButton::Primary);
    for _ in 0..20 {
        ui_frame(&mut editor, &ctx, vec![]);
    }
    let output = ui_frame(&mut editor, &ctx, vec![]);
    assert!(find_text(&output, "SQLite physical model").is_none());
    assert_eq!(
        editor.explorer.selection,
        Some(Node::Schema(
            0,
            ModelKind::Physical(0),
            SchemaNode::Table(TableLocation::Tables, table_id)
        ))
    );
    pointer_click(&mut editor, &ctx, arrow, egui::PointerButton::Primary);
    for _ in 0..20 {
        ui_frame(&mut editor, &ctx, vec![]);
    }
    assert!(
        find_text(
            &ui_frame(&mut editor, &ctx, vec![]),
            "SQLite physical model"
        )
        .is_some()
    );
}

#[test]
fn query_completion_uses_only_the_matching_model_and_source() {
    let mut explorer = Explorer::default();
    let source = DatabaseSource::SqlServer {
        profile_name: "test".into(),
        host: "localhost".into(),
        port: "1433".into(),
        database: "example".into(),
        windows_auth: true,
        ca_file: String::new(),
        trust_server_certificate: false,
    };
    let other = DatabaseSource::Sqlite {
        path: "other.db".into(),
    };
    let schema = Schema {
        tables: vec![],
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
    explorer.live.insert((0, source.clone()), schema);
    assert!(explorer.schema_for_source(0, &source).is_some());
    assert!(explorer.schema_for_source(1, &source).is_none());
    assert!(explorer.schema_for_source(0, &other).is_none());
    explorer.live.remove(&(0, source.clone()));
    assert!(explorer.schema_for_source(0, &source).is_none());
}

#[test]
fn sql_server_context_menu_opens_query_tab() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let schema = Schema {
        tables: vec![],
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
    let source = DatabaseSource::SqlServer {
        profile_name: "test".into(),
        host: "localhost".into(),
        port: "1433".into(),
        database: "example".into(),
        windows_auth: true,
        ca_file: String::new(),
        trust_server_certificate: false,
    };
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            presentation: Default::default(),
            dbms: Some(Dbms::SqlServer),
            schema,
            actuals: vec![ActualDatabase {
                name: "test".into(),
                source: source.clone(),
            }],
        }],
    });
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 800.0))),
                events,
                ..Default::default()
            },
            |root| editor.show_explorer(root),
        )
    };
    fn label(shape: &egui::Shape, text: &str) -> Option<Rect> {
        match shape {
            egui::Shape::Text(t) if t.galley.text().trim() == text => {
                Some(Rect::from_min_size(t.pos, t.galley.size()))
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| label(s, text)),
            _ => None,
        }
    }
    let output = frame(&mut editor, vec![]);
    let pos = output
        .shapes
        .iter()
        .find_map(|s| label(&s.shape, "test — localhost / example"))
        .unwrap()
        .center();
    let pointer = |pos, button, pressed| egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = frame(
        &mut editor,
        vec![
            egui::Event::PointerMoved(pos),
            pointer(pos, egui::PointerButton::Secondary, true),
        ],
    );
    let _ = frame(
        &mut editor,
        vec![pointer(pos, egui::PointerButton::Secondary, false)],
    );
    let output = frame(&mut editor, vec![]);
    let query = output
        .shapes
        .iter()
        .find_map(|s| label(&s.shape, "Query"))
        .expect("query context menu")
        .center();
    frame(
        &mut editor,
        vec![
            egui::Event::PointerMoved(query),
            pointer(query, egui::PointerButton::Primary, true),
        ],
    );
    frame(
        &mut editor,
        vec![pointer(query, egui::PointerButton::Primary, false)],
    );
    assert!(matches!(editor.active_tab, DesignTab::Query(_)));
    assert_eq!(editor.queries.tabs().count(), 1);
    assert_eq!(editor.explorer.pending_refresh.front(), Some(&(0, source)));
}

#[test]
fn attach_sqlite_source_to_model_and_refresh_after_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("source.db");
    let connection = rusqlite::Connection::open(&database).unwrap();
    connection
        .execute_batch("CREATE TABLE live_table (id INTEGER PRIMARY KEY);")
        .unwrap();
    let path = dir.path().join("legacy.json");
    let mut original = Diagram::new();
    original.add_table();
    original.models.push(ImportedModels {
        name: "Example".into(),
        logical: Schema {
            tables: original.tables.clone(),
            relationships: original.relationships.clone(),
            procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(),
            synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
            refresh_baseline: None, island_names: vec![],
        },
        physical_models: vec![],
    });
    crate::storage::save_diagram(&path, &original).unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.open_diagram(&path).unwrap();
    let before_tables = editor.diagram.tables.clone();
    let logical = editor.diagram.models[0].logical.clone();
    editor.diagram.models[0]
        .add_physical(crate::system(Dbms::Sqlite))
        .unwrap();
    let physical = editor.diagram.models[0].physical_models[0].schema.clone();
    assert!(
        editor.diagram.models[0].physical_models[0]
            .actuals
            .is_empty()
    );
    editor
        .attach_database_source(
            0,
            0,
            DatabaseSource::Sqlite {
                path: database.clone(),
            },
        )
        .unwrap();
    assert!(
        editor
            .attach_database_source(
                0,
                0,
                DatabaseSource::Sqlite {
                    path: database.clone()
                }
            )
            .is_err()
    );
    assert!(
        editor
            .attach_database_source(
                99,
                0,
                DatabaseSource::Sqlite {
                    path: database.clone()
                }
            )
            .is_err()
    );
    assert!(editor.diagram.tables == before_tables);
    assert!(editor.diagram.models[0].logical == logical);
    assert!(editor.diagram.models[0].physical_models[0].schema == physical);
    assert!(editor.explorer.live.is_empty());
    editor.save_diagram(&path).unwrap();
    let mut reopened = Editor::new(Ok(dir.path().join("settings.json")));
    assert_eq!(
        reopened.diagram.models[0].physical_models[0].actuals[0].source,
        DatabaseSource::Sqlite {
            path: database.clone()
        }
    );
    let ctx = egui::Context::default();
    reopened
        .refresh_explorer(
            0,
            DatabaseSource::Sqlite {
                path: database.clone(),
            },
            &ctx,
        )
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while reopened.explorer.worker.is_some() {
        assert!(std::time::Instant::now() < deadline);
        let _ = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
            reopened.show_explorer(root)
        });
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(reopened.error.is_none(), "{:?}", reopened.error);
    assert_eq!(
        reopened.explorer.live[&(
            0,
            DatabaseSource::Sqlite {
                path: database.clone()
            }
        )]
            .tables[0]
            .name,
        "live_table"
    );
    assert!(reopened.diagram.models[0].logical == logical);
    assert!(reopened.diagram.models[0].physical_models[0].schema == physical);
}

#[test]
fn island_name_is_editable_in_inspector_independently() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let parent = editor.diagram.add_table();
    let child = editor.diagram.add_table();
    editor.diagram.link_tables(child, parent).unwrap();
    let schema = Schema {
        tables: editor.diagram.tables.clone(),
        relationships: editor.diagram.relationships.clone(),
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    };
    let members = schema.decomposition().0[0].clone();
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            presentation: Default::default(),
            dbms: None,
            schema,
            actuals: vec![],
        }],
    });
    editor.explorer.island = Some(IslandSelection {
        model: 0,
        kind: ModelKind::Physical(0),
        members: members.clone(),
    });
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| editor.inspector(ui));
            },
        )
    };
    let output = frame(&mut editor, vec![]);
    let pos = output
        .shapes
        .iter()
        .find_map(|shape| {
            if let egui::Shape::Text(text) = &shape.shape {
                (text.galley.text() == "Island 1").then(|| text.pos + text.galley.size() / 2.0)
            } else {
                None
            }
        })
        .expect("island name input");
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(
        &mut editor,
        vec![egui::Event::PointerMoved(pos), button(true)],
    );
    frame(&mut editor, vec![button(false)]);
    frame(
        &mut editor,
        vec![
            egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    ctrl: true,
                    command: true,
                    ..Default::default()
                },
            },
            egui::Event::Text("Sales".into()),
        ],
    );
    assert_eq!(
        editor.diagram.models[0].physical_models[0]
            .schema
            .island_name(&members, 0),
        "Sales"
    );
    assert_eq!(
        editor.diagram.models[0].logical.island_name(&members, 0),
        "Island 1"
    );
}

#[test]
fn tree_click_selects_snapshot_identity_without_targeting_same_named_canvas_table() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.add_table();
    editor.diagram.tables[0].schema_name = Some("dbo".into());
    editor.diagram.tables[0].name = "Example".into();
    editor.diagram.tables[0].columns[0].name = "HiddenColumn".into();
    let mut table = editor.diagram.tables[0].clone();
    table.id += 100;
    let schema = Schema {
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
        tables: vec![table],
        relationships: vec![],
    };
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: schema,
        physical_models: vec![],
    });
    let ctx = egui::Context::default();
    let mut frame = |events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                events,
                ..Default::default()
            },
            |root| editor.show_explorer(root),
        )
    };
    let output = frame(vec![]);
    let mut position = None;
    for shape in &output.shapes {
        if let egui::Shape::Text(text) = &shape.shape {
            assert!(!text.galley.text().contains("HiddenColumn"));
            if text.galley.text().trim() == "dbo.Example" {
                position = Some(text.pos + text.galley.size() / 2.0);
            }
        }
    }
    let pos = position.expect("table row");
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(vec![egui::Event::PointerMoved(pos), button(true)]);
    frame(vec![button(false)]);
    assert_eq!(editor.selected, None);
    assert!(editor.selected_tables.is_empty());
    assert!(matches!(
        editor.explorer.selection,
        Some(Node::Schema(0, ModelKind::Logical, SchemaNode::Table(_, _)))
    ));
}

#[test]
fn icons_follow_canvas_colors_by_name_not_snapshot_id() {
    let mut diagram = Diagram::new();
    diagram.add_table();
    diagram.tables[0].name = "dbo.Example".into();
    diagram.tables[0].header_color = [20, 100, 180];
    let mut snapshot = diagram.tables[0].clone();
    snapshot.id += 100;
    snapshot.name = "DBO.example".into();
    snapshot.header_color = [180, 90, 20];
    assert_eq!(icon_color(&snapshot, &diagram.tables), [20, 100, 180]);
    diagram.tables[0].header_color = [80, 160, 40];
    assert_eq!(icon_color(&snapshot, &diagram.tables), [80, 160, 40]);
    snapshot.name = "Different".into();
    assert_eq!(icon_color(&snapshot, &diagram.tables), [180, 90, 20]);
    snapshot.name = "example".into();
    snapshot.schema_name = Some("sales".into());
    diagram.tables[0].name = "example".into();
    diagram.tables[0].schema_name = Some("dbo".into());
    assert_eq!(icon_color(&snapshot, &diagram.tables), [180, 90, 20]);
    diagram.tables[0].schema_name = Some("SALES".into());
    assert_eq!(icon_color(&snapshot, &diagram.tables), [80, 160, 40]);
    snapshot.schema_name = None;
    assert_eq!(icon_color(&snapshot, &diagram.tables), [180, 90, 20]);
}

#[test]
fn multiple_actuals_attach_and_refresh_independently_by_source() {
    let dir = tempfile::tempdir().unwrap();
    let first_path = dir.path().join("uat.db");
    let second_path = dir.path().join("prod.db");
    rusqlite::Connection::open(&first_path)
        .unwrap()
        .execute_batch("CREATE TABLE uat_table (id INTEGER);")
        .unwrap();
    rusqlite::Connection::open(&second_path)
        .unwrap()
        .execute_batch("CREATE TABLE prod_table (id INTEGER);")
        .unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let schema = Schema {
        tables: vec![],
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
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            presentation: Default::default(),
            dbms: Some(Dbms::Sqlite),
            schema,
            actuals: vec![],
        }],
    });
    let first = DatabaseSource::Sqlite {
        path: first_path.clone(),
    };
    let second = DatabaseSource::Sqlite {
        path: second_path.clone(),
    };
    editor.attach_database_source(0, 0, first.clone()).unwrap();
    editor.attach_database_source(0, 0, second.clone()).unwrap();
    assert_eq!(
        editor.diagram.models[0].physical_models[0]
            .actuals
            .iter()
            .map(|actual| actual.name.as_str())
            .collect::<Vec<_>>(),
        vec!["uat", "prod"]
    );
    assert!(editor.attach_database_source(0, 0, first.clone()).is_err());
    let mismatch = DatabaseSource::SqlServer {
        profile_name: "test".into(),
        host: "localhost".into(),
        port: "1433".into(),
        database: "example".into(),
        windows_auth: true,
        ca_file: String::new(),
        trust_server_certificate: false,
    };
    assert!(editor.attach_database_source(0, 0, mismatch).is_err());

    let ctx = egui::Context::default();
    let wait_for_refresh = |editor: &mut Editor| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while editor.explorer.worker.is_some() {
            assert!(std::time::Instant::now() < deadline);
            let _ = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
                editor.show_explorer(root)
            });
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    };
    editor.refresh_explorer(0, first.clone(), &ctx).unwrap();
    wait_for_refresh(&mut editor);
    assert_eq!(
        editor.explorer.schema_for_source(0, &first).unwrap().tables[0].name,
        "uat_table"
    );
    assert!(editor.explorer.schema_for_source(0, &second).is_none());
    editor.refresh_explorer(0, second.clone(), &ctx).unwrap();
    wait_for_refresh(&mut editor);
    assert_eq!(
        editor
            .explorer
            .schema_for_source(0, &second)
            .unwrap()
            .tables[0]
            .name,
        "prod_table"
    );
    assert_eq!(
        editor.explorer.schema_for_source(0, &first).unwrap().tables[0].name,
        "uat_table"
    );
}

#[test]
fn physical_regeneration_is_explicit_atomic_and_undoable() {
    let mut diagram = Diagram::new();
    diagram.add_table();
    let logical = Schema {
        tables: diagram.tables.clone(),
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
    let source = DatabaseSource::Sqlite {
        path: "uat.db".into(),
    };
    let mut old_schema = logical.clone();
    old_schema.tables[0].columns[0].data_type = "BLOB".into();
    let mut editor = Editor::new(Ok("explorer-settings.json".into()));
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: logical.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            presentation: Default::default(),
            dbms: Some(Dbms::Sqlite),
            schema: old_schema.clone(),
            actuals: vec![ActualDatabase {
                name: "UAT".into(),
                source: source.clone(),
            }],
        }],
    });
    editor.reset_history();
    editor.regenerate_physical_model(0, 0).unwrap();
    let generated = editor.diagram.models[0].physical_models[0].schema.clone();
    assert!(generated != old_schema);
    assert_eq!(
        editor.diagram.models[0].physical_models[0].actuals[0].source,
        source
    );
    let ctx = egui::Context::default();
    let click_history_button = |editor: &mut Editor, label: &str| {
        let frame = |editor: &mut Editor, events| {
            crate::editor::test_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 200.0))),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| editor.history_buttons(ui));
                },
            )
        };
        let output = frame(editor, vec![]);
        let position = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.pos + text.galley.size() / 2.0)
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| match shape {
                    egui::Shape::Text(text) if text.galley.text() == label => {
                        Some(text.pos + text.galley.size() / 2.0)
                    }
                    _ => None,
                }),
                _ => None,
            })
            .unwrap();
        let pointer = |pressed| egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            editor,
            vec![egui::Event::PointerMoved(position), pointer(true)],
        );
        frame(editor, vec![pointer(false)]);
    };
    click_history_button(&mut editor, "Undo");
    assert!(editor.diagram.models[0].physical_models[0].schema == old_schema);
    click_history_button(&mut editor, "Redo");
    assert!(editor.diagram.models[0].physical_models[0].schema == generated);

    editor.diagram.models[0].logical.tables[0].columns[0].data_type = "UNSUPPORTED".into();
    let unchanged = editor.diagram.models[0].physical_models[0].schema.clone();
    editor.reset_history();
    assert!(editor.regenerate_physical_model(0, 0).is_err());
    assert!(editor.diagram.models[0].physical_models[0].schema == unchanged);
}

#[test]
fn logical_update_uses_whole_canvas_and_leaves_physical_snapshot_untouched() {
    let mut editor = Editor::new(Ok("explorer-settings.json".into()));
    let table = editor.diagram.add_table();
    let initial_schema = Schema {
        tables: vec![],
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
    editor.diagram.models.push(ImportedModels {
        name: "Example".into(),
        logical: initial_schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            presentation: Default::default(),
            dbms: Some(Dbms::Sqlite),
            schema: initial_schema,
            actuals: vec![],
        }],
    });
    editor.reset_history();
    let physical_before = editor.diagram.models[0].physical_models[0].schema.clone();
    editor.update_logical_from_design(0).unwrap();
    assert_eq!(editor.diagram.models[0].logical.tables[0].id, table);
    assert!(editor.diagram.models[0].logical.tables == editor.diagram.tables);
    assert!(editor.diagram.models[0].logical.relationships == editor.diagram.relationships);
    assert!(editor.diagram.models[0].physical_models[0].schema == physical_before);
}

#[test]
fn actual_refresh_is_explicit_transient_and_does_not_change_models_or_canvas() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.db");
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute_batch("CREATE TABLE first_table (id INTEGER PRIMARY KEY);")
        .unwrap();
    let preview = crate::dbms::sqlite::import::infer_file(&path).unwrap();
    let schema = physical_schema(&preview).unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let source = DatabaseSource::Sqlite { path: path.clone() };
    editor.diagram.models.push(ImportedModels {
        name: "source".into(),
        logical: schema.clone(),
        physical_models: vec![PhysicalModel { database_properties: None, database_creation: None,
            presentation: Default::default(),
            dbms: Some(Dbms::Sqlite),
            schema,
            actuals: vec![ActualDatabase {
                name: "source".into(),
                source: source.clone(),
            }],
        }],
    });
    editor.diagram.add_table();
    let selected = editor.diagram.tables[0].id;
    editor.click_table(selected);
    let before = serde_json::to_string(&editor.diagram).unwrap();
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor| {
        let _ = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
            editor.show_explorer(root)
        });
    };
    frame(&mut editor);
    assert!(editor.explorer.worker.is_none());
    assert!(editor.explorer.live.is_empty());
    connection
        .execute_batch("CREATE TABLE live_only_table (id INTEGER);")
        .unwrap();
    drop(connection);
    let wait = |editor: &mut Editor| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while editor.explorer.worker.is_some() {
            assert!(std::time::Instant::now() < deadline);
            frame(editor);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    };
    editor.refresh_explorer(0, source.clone(), &ctx).unwrap();
    wait(&mut editor);
    assert!(editor.error.is_none(), "{:?}", editor.error);
    assert_eq!(editor.explorer.live[&(0, source.clone())].tables.len(), 2);
    assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    assert_eq!(editor.selected, Some(selected));
    let saved = dir.path().join("diagram.json");
    editor.save_diagram(&saved).unwrap();
    assert!(
        !std::fs::read_to_string(&saved)
            .unwrap()
            .contains("live_only_table")
    );
    let restored = Editor::new(Ok(dir.path().join("settings.json")));
    assert!(restored.explorer.live.is_empty());
    assert!(restored.explorer.worker.is_none());
    assert_eq!(
        restored.diagram.models[0].physical_models[0]
            .schema
            .tables
            .len(),
        1
    );
    std::fs::remove_file(path).unwrap();
    editor.refresh_explorer(0, source.clone(), &ctx).unwrap();
    wait(&mut editor);
    assert!(
        editor
            .explorer
            .refresh_errors
            .get(&(0, source.clone()))
            .unwrap()
            .contains("Could not refresh actual database")
    );
    assert!(editor.error.is_none());
    assert_eq!(editor.explorer.live[&(0, source)].tables.len(), 2);
}

#[test]
fn explorer_can_collapse_and_reopen_without_changing_canvas_selection() {
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    let id = editor.diagram.add_table();
    editor.click_table(id);
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events| {
        crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                events,
                ..Default::default()
            },
            |root| editor.show_explorer(root),
        )
    };
    let click_label = |editor: &mut Editor, label: &str| {
        frame(editor, vec![]);
        let output = frame(editor, vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == label => {
                    Some(text.pos + text.galley.size() / 2.0)
                }
                _ => None,
            })
            .unwrap();
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(editor, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(editor, vec![button(false)]);
    };
    click_label(&mut editor, "<");
    assert!(!editor.explorer.open);
    click_label(&mut editor, ">");
    assert!(editor.explorer.open);
    assert_eq!(editor.selected, Some(id));
}
