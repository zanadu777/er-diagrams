use super::*;
use crate::diagram::models::DatabaseView;

fn schema() -> Schema {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("view.db");
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection.execute_batch("CREATE TABLE parent (id INTEGER PRIMARY KEY, label TEXT);
                CREATE TABLE child (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES parent(id));
                CREATE TABLE unrelated (id INTEGER PRIMARY KEY);").unwrap();
    super::super::explorer::physical_schema(&crate::dbms::sqlite::import::infer_file(&path).unwrap())
        .unwrap()
}

fn add_view(schema: &mut Schema, name: &str, sql: &str) {
    schema.views.push(DatabaseView {
        name: name.into(),
        definition: Some(sql.into()),
    });
}

#[test]
fn selects_only_source_tables_and_retains_internal_foreign_keys_and_all_columns() {
    let mut schema = schema();
    add_view(&mut schema,"v","CREATE VIEW v AS SELECT c.id, p.label FROM child c
                JOIN parent p ON p.id=c.parent_id WHERE p.label <> 'FROM unrelated'; -- JOIN unrelated");
    let diagram = subset(&schema, "v", crate::system(Dbms::Sqlite), None).unwrap();
    assert_eq!(diagram.tables.len(), 2);
    assert!(diagram.tables.iter().all(|table| table.name != "unrelated"));
    assert_eq!(diagram.relationships.len(), 1);
    assert_eq!(
        diagram
            .tables
            .iter()
            .find(|table| table.name == "child")
            .unwrap()
            .columns
            .len(),
        2
    );
    diagram.validate_native().unwrap();
}

#[test]
fn handles_ctes_unions_subqueries_and_nested_views_without_treating_aliases_as_tables() {
    let mut schema = schema();
    add_view(
        &mut schema,
        "inner_view",
        "CREATE VIEW inner_view AS SELECT id FROM main.parent",
    );
    add_view(
        &mut schema,
        "outer_view",
        "CREATE VIEW outer_view AS WITH cte AS (
                SELECT * FROM inner_view) SELECT id FROM cte UNION ALL
                SELECT id FROM (SELECT * FROM child WHERE EXISTS (SELECT 1 FROM parent)) derived",
    );
    let diagram = subset(&schema, "outer_view", crate::system(Dbms::Sqlite), None).unwrap();
    assert_eq!(diagram.tables.len(), 2);
    assert_eq!(diagram.relationships.len(), 1);
    add_view(
        &mut schema,
        "scoped",
        "CREATE VIEW scoped AS SELECT * FROM (
                WITH parent AS (SELECT * FROM child) SELECT * FROM parent
                ) d JOIN parent p ON p.id = d.parent_id",
    );
    assert_eq!(
        subset(&schema, "scoped", crate::system(Dbms::Sqlite), None)
            .unwrap()
            .tables
            .len(),
        2
    );
}

#[test]
fn sql_server_brackets_alter_headers_default_schema_and_same_database_names() {
    let mut schema = schema();
    for table in &mut schema.tables {
        table.name = format!("HumanResources.{}", table.name);
    }
    add_view(
        &mut schema,
        "HumanResources.vEmployee",
        "/* original header */ ALTER VIEW [HumanResources].[vEmployee] WITH SCHEMABINDING AS
                SELECT e.id, p.label FROM [HumanResources].[child] AS e
                JOIN [AdventureWorks2025].[HumanResources].[parent] p ON p.id=e.parent_id
                WHERE EXISTS (SELECT 1 FROM child c WHERE c.id=e.id) WITH CHECK OPTION;",
    );
    let diagram = subset(
        &schema,
        "HumanResources.vEmployee",
        crate::system(Dbms::SqlServer),
        Some("AdventureWorks2025"),
    )
    .unwrap();
    assert_eq!(diagram.tables.len(), 2);
    assert_eq!(diagram.relationships.len(), 1);
}

#[test]
fn saving_view_requires_the_correct_named_definition() {
    assert!(validate_view_definition(
        "CREATE VIEW [HumanResources].[vEmployee] AS SELECT 1",
        "HumanResources.vEmployee", crate::system(Dbms::SqlServer)
    ).is_ok());
    assert!(validate_view_definition(
        "CREATE OR ALTER VIEW [HumanResources].[vEmployee] AS SELECT 1",
        "HumanResources.vEmployee", crate::system(Dbms::SqlServer)
    ).is_ok());
    assert!(validate_view_definition(
        "ALTER VIEW dbo.other AS SELECT 1",
        "HumanResources.vEmployee", crate::system(Dbms::SqlServer)
    ).is_err());
    assert!(validate_view_definition("SELECT 1", "v", crate::system(Dbms::Sqlite)).is_err());
}

#[test]
fn employee_view_resolves_all_nine_tables_from_the_screenshot() {
    let sql = "CREATE VIEW [HumanResources].[vEmployee] AS SELECT
            e.[BusinessEntityID], p.[FirstName], pnt.[Name] AS [PhoneNumberType]
            FROM [HumanResources].[Employee] e
            INNER JOIN [Person].[Person] p ON p.[BusinessEntityID] = e.[BusinessEntityID]
            INNER JOIN [Person].[BusinessEntityAddress] bea ON bea.[BusinessEntityID] = e.[BusinessEntityID]
            INNER JOIN [Person].[Address] a ON a.[AddressID] = bea.[AddressID]
            INNER JOIN [Person].[StateProvince] sp ON sp.[StateProvinceID] = a.[StateProvinceID]
            INNER JOIN [Person].[CountryRegion] cr ON cr.[CountryRegionCode] = sp.[CountryRegionCode]
            LEFT OUTER JOIN [Person].[PersonPhone] pp ON pp.BusinessEntityID = p.[BusinessEntityID]
            LEFT OUTER JOIN [Person].[PhoneNumberType] pnt ON pnt.[PhoneNumberTypeID] = pp.[PhoneNumberTypeID]
            LEFT OUTER JOIN [Person].[EmailAddress] ea ON ea.[BusinessEntityID] = p.[BusinessEntityID];";
    let names = references(sql, crate::system(Dbms::SqlServer)).unwrap();
    assert_eq!(names.len(), 9);
    assert_eq!(names[0], ["HumanResources", "Employee"]);
    assert_eq!(names[8], ["Person", "EmailAddress"]);
    let mut schema = schema();
    let mut template = schema.tables[0].clone();
    schema.tables.clear();
    schema.relationships.clear();
    for (index, name) in names.iter().enumerate() {
        template.id = (index as u64 + 1) * 100;
        let column = template.columns[0].clone();
        template.columns = ["BusinessEntityID", "AddressID", "StateProvinceID", "CountryRegionCode", "PhoneNumberTypeID"]
            .iter().enumerate().map(|(i, name)| {
                let mut column = column.clone();
                column.id = template.id + i as u64 + 1;
                column.name = (*name).into();
                column
            }).collect();
        template.name = name.join(".");
        schema.tables.push(template.clone());
    }
    add_view(&mut schema, "HumanResources.vEmployee", sql);
    assert_eq!(
        subset(&schema, "HumanResources.vEmployee", crate::system(Dbms::SqlServer), None)
            .unwrap()
            .tables
            .len(),
        9
    );
    let joins = er_diagrams::test_support::editor::view_sql_joins::extract(
        &schema, "HumanResources.vEmployee", crate::system(Dbms::SqlServer), None).unwrap();
    assert_eq!(joins.edges.len(), 8);
    assert!(joins.warnings.is_empty());
}

#[test]
fn unknown_external_ambiguous_encrypted_circular_and_unsupported_sources_fail_explicitly() {
    let mut schema = schema();
    for (name, sql, message) in [
        (
            "missing",
            "CREATE VIEW missing AS SELECT * FROM missing_table",
            "not in this schema",
        ),
        (
            "external",
            "CREATE VIEW external AS SELECT * FROM OtherDb.dbo.parent",
            "outside this schema",
        ),
        (
            "cycle",
            "CREATE VIEW cycle AS SELECT * FROM cycle",
            "Circular",
        ),
        (
            "empty",
            "CREATE VIEW empty AS SELECT 1 AS value",
            "no stored source tables",
        ),
        (
            "function",
            "CREATE VIEW function AS SELECT * FROM dbo.some_function()",
            "cannot be resolved",
        ),
        (
            "invalid",
            "CREATE VIEW invalid AS SELECT FROM",
            "Could not parse",
        ),
    ] {
        add_view(&mut schema, name, sql);
        let error = subset(&schema, name, crate::system(Dbms::Sqlite), None).err().unwrap();
        assert!(error.contains(message), "{name}: {error}");
    }
    schema.views.push(DatabaseView {
        name: "encrypted".into(),
        definition: None,
    });
    assert!(
        subset(&schema, "encrypted", crate::system(Dbms::SqlServer), None)
            .err()
            .unwrap()
            .contains("VIEW DEFINITION")
    );
    add_view(
        &mut schema,
        "ambiguous",
        "CREATE VIEW ambiguous AS SELECT * FROM parent",
    );
    let mut duplicate = schema
        .tables
        .iter()
        .find(|table| table.name == "parent")
        .unwrap()
        .clone();
    duplicate.name = "PARENT".into();
    schema.tables.push(duplicate);
    assert!(
        subset(&schema, "ambiguous", crate::system(Dbms::Sqlite), None)
            .err()
            .unwrap()
            .contains("ambiguous dependency")
    );
}

#[test]
fn subset_tabs_render_and_close_without_modifying_or_saving_model_content() {
    let mut schema = schema();
    add_view(
        &mut schema,
        "v",
        "CREATE VIEW v AS SELECT * FROM child JOIN parent ON parent.id=child.parent_id",
    );
    let dir = tempfile::tempdir().unwrap();
    let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
    editor.diagram.add_table();
    let original = serde_json::to_value(&editor.diagram).unwrap();
    editor
        .open_view_subset(&schema, "v", Dbms::Sqlite, None, "v: diagram".into(), true)
        .unwrap();
    let DesignTab::ViewDiagram(id) = editor.active_tab else {
        panic!("no subset tab")
    };
    assert_eq!(editor.view_diagrams[&id].editor.diagram.tables.len(), 2);
    let ctx = egui::Context::default();
    for _ in 0..3 {
        crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
            egui::Panel::top("toolbar").show(root, |ui| editor.show_toolbar(ui));
            editor.show_active_tab(root);
        });
    }

    assert!(!editor.view_diagrams[&id].fit_pending);
    assert!(editor.error.is_none());
    editor
        .view_diagrams
        .get_mut(&id)
        .unwrap()
        .editor
        .diagram
        .tables[0]
        .x += 10.0;
    assert_eq!(original, serde_json::to_value(&editor.diagram).unwrap());
    editor.close_design_tab(DesignTab::ViewDiagram(id));
    assert!(editor.view_diagrams.is_empty());
    assert_eq!(editor.active_tab, DesignTab::Logical);
    assert_eq!(original, serde_json::to_value(&editor.diagram).unwrap());
}

#[test]
fn designer_displays_both_panes_or_either_pane_and_fits_after_reopening_diagram() {
    use er_diagrams::test_support::editor::view_designer_ui::DesignerLayout;
    let mut schema = schema();
    add_view(&mut schema, "v", "CREATE VIEW v AS SELECT * FROM child");
    let mut editor = Editor::new(Err("no settings".into()));
    editor.open_view_subset(&schema, "v", Dbms::Sqlite, None, "v".into(), true).unwrap();
    let DesignTab::ViewDiagram(id) = editor.active_tab else { panic!("no designer") };
    let ctx = egui::Context::default();
    for (mode, diagram, sql) in [
        (DesignerLayout::Vertical, true, true),
        (DesignerLayout::Horizontal, true, true),
        (DesignerLayout::DiagramOnly, true, false),
        (DesignerLayout::SqlOnly, false, true),
    ] {
        editor.view_diagrams.get_mut(&id).unwrap().layout = mode;
        let output = crate::editor::test_frame(&ctx, egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
            ..Default::default()
        }, |root| editor.show_active_tab(root));
        let mut texts = Vec::new();
        fn collect(shape: &egui::Shape, texts: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) => texts.push(text.galley.text().to_owned()),
                egui::Shape::Vec(shapes) => for shape in shapes { collect(shape, texts); },
                _ => {}
            }

        }
        for shape in &output.shapes { collect(&shape.shape, &mut texts); }
        assert_eq!(texts.iter().any(|text| text == "Diagram zoom:"), diagram, "{mode:?}");
        assert_eq!(texts.iter().any(|text| text == "SQL zoom:"), sql, "{mode:?}");
        assert!(texts.iter().any(|text| text == "Update diagram"));
    }
}

#[test]
fn designer_tracks_join_edges_separately_and_preserves_mode_on_update() {
    use er_diagrams::test_support::editor::view_diagram::RelationshipDisplay;
    let mut schema = schema();
    add_view(&mut schema, "v",
        "CREATE VIEW v AS SELECT * FROM child c JOIN parent p ON p.id = c.parent_id");
    let mut editor = Editor::new(Err("no settings".into()));
    let original = serde_json::to_value(&editor.diagram).unwrap();
    editor.open_view_subset(&schema, "v", Dbms::Sqlite, None, "v".into(), true).unwrap();
    let DesignTab::ViewDiagram(id) = editor.active_tab else { panic!("no designer") };
    let view = editor.view_diagrams.get_mut(&id).unwrap();
    assert_eq!(view.editor.relationship_display, RelationshipDisplay::Both);
    assert_eq!(view.editor.sql_join_ids.len(), 1);
    assert_eq!(view.editor.diagram.relationships.len(), 2);
    view.editor.relationship_display = RelationshipDisplay::Sql;
    view.sql = "CREATE VIEW v AS SELECT * FROM child c JOIN parent p ON c.id = p.id".into();
    editor.apply_view_sql(id).unwrap();
    let view = &editor.view_diagrams[&id];
    assert_eq!(view.editor.relationship_display, RelationshipDisplay::Sql);
    assert_eq!(view.editor.sql_join_ids.len(), 1);
    let join = view.editor.diagram.relationships.iter()
        .find(|edge| view.editor.sql_join_ids.contains(&edge.id)).unwrap();
    let child = view.editor.diagram.tables.iter().find(|table| table.name == "child").unwrap();
    let parent = view.editor.diagram.tables.iter().find(|table| table.name == "parent").unwrap();
    assert!(matches!((join.from_table, join.to_table), (a, b) if
        (a == child.id && b == parent.id) || (a == parent.id && b == child.id)));
    assert_eq!(serde_json::to_value(&editor.diagram).unwrap(), original);
}

#[test]
fn sql_join_extraction_handles_aliases_and_reports_unrepresentable_joins() {
    use er_diagrams::test_support::editor::view_sql_joins::extract;
    let mut schema = schema();
    add_view(&mut schema, "v", "CREATE VIEW v AS SELECT * FROM child c JOIN parent p \
        ON c.parent_id = p.id AND c.id = p.id");
    let result = extract(&schema, "v", crate::system(Dbms::Sqlite), None).unwrap();
    assert_eq!(result.edges.len(), 2);
    assert!(result.warnings.is_empty());
    schema.views[0].definition = Some("CREATE VIEW v AS SELECT * FROM child c JOIN parent p \
        ON c.parent_id = p.id OR c.id = p.id".into());
    let result = extract(&schema, "v", crate::system(Dbms::Sqlite), None).unwrap();
    assert!(result.edges.is_empty());
    assert!(!result.warnings.is_empty());
    schema.views[0].definition = Some("CREATE VIEW v AS SELECT * FROM child a JOIN child b ON a.id=b.id".into());
    let result = extract(&schema, "v", crate::system(Dbms::Sqlite), None).unwrap();
    assert!(result.edges.is_empty());
    assert!(!result.warnings.is_empty());
    schema.views[0].definition = Some("CREATE VIEW v AS SELECT * FROM child c JOIN parent p \
        ON c.parent_id=p.id WHERE p.label <> 'old' AND c.id > 1".into());
    let result = extract(&schema, "v", crate::system(Dbms::Sqlite), None).unwrap();
    assert_eq!(result.edges.len(), 1);
    assert!(result.warnings.is_empty());
    schema.views[0].definition = Some("CREATE VIEW v AS SELECT * FROM child c, parent p \
        WHERE c.parent_id=p.id".into());
    let result = extract(&schema, "v", crate::system(Dbms::Sqlite), None).unwrap();
    assert!(result.edges.is_empty());
    assert!(result.warnings.iter().any(|warning| warning.contains("WHERE")));
}

#[test]
fn sql_server_unqualified_sources_use_view_schema() {
    use er_diagrams::test_support::editor::view_sql_joins::extract;
    let mut schema = schema();
    for table in &mut schema.tables { table.name = format!("HumanResources.{}", table.name); }
    add_view(&mut schema, "HumanResources.v",
        "CREATE VIEW HumanResources.v AS SELECT * FROM child c JOIN parent p ON c.parent_id = p.id");
    let result = extract(&schema, "HumanResources.v", crate::system(Dbms::SqlServer), None).unwrap();
    assert_eq!(result.edges.len(), 1);
    assert!(result.warnings.is_empty());
}

#[test]
fn nested_views_and_ctes_report_unresolved_lineage_but_keep_inner_joins() {
    use er_diagrams::test_support::editor::view_sql_joins::extract;
    let mut schema = schema();
    add_view(&mut schema, "inner_view",
        "CREATE VIEW inner_view AS SELECT c.id FROM child c JOIN parent p ON c.parent_id=p.id");
    add_view(&mut schema, "outer_view",
        "CREATE VIEW outer_view AS SELECT * FROM inner_view v JOIN parent p ON v.id=p.id");
    let result = extract(&schema, "outer_view", crate::system(Dbms::Sqlite), None).unwrap();
    assert_eq!(result.edges.len(), 1);
    assert!(!result.warnings.is_empty());
    add_view(&mut schema, "cte_view",
        "CREATE VIEW cte_view AS WITH cte AS (SELECT * FROM child c JOIN parent p ON c.parent_id=p.id) \
         SELECT * FROM cte x JOIN parent p ON x.id=p.id");
    let result = extract(&schema, "cte_view", crate::system(Dbms::Sqlite), None).unwrap();
    assert_eq!(result.edges.len(), 1);
    assert!(result.warnings.iter().any(|warning| warning.contains("CTE")));
}

#[test]
fn designer_renders_database_and_sql_lines_in_the_selected_modes() {
    use er_diagrams::test_support::editor::view_diagram::RelationshipDisplay;
    use er_diagrams::test_support::diagram::ConnectionStyle;
    let mut schema = schema();
    add_view(&mut schema, "v",
        "CREATE VIEW v AS SELECT * FROM child c JOIN parent p ON c.parent_id = p.id");
    let mut editor = Editor::new(Err("no settings".into()));
    editor.open_view_subset(&schema, "v", Dbms::Sqlite, None, "v".into(), true).unwrap();
    let DesignTab::ViewDiagram(id) = editor.active_tab else { panic!("no designer") };
    editor.view_diagrams.get_mut(&id).unwrap().editor.diagram.connection_style = ConnectionStyle::Straight;
    let ctx = egui::Context::default();
    for (mode, sql_visible, database_visible) in [
        (RelationshipDisplay::Database, false, true),
        (RelationshipDisplay::Sql, true, false),
        (RelationshipDisplay::Both, true, true),
    ] {
        editor.view_diagrams.get_mut(&id).unwrap().editor.relationship_display = mode;
        let mut output = None;
        for _ in 0..3 {
            output = Some(crate::editor::test_frame(&ctx, egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0))),
                ..Default::default()
            }, |root| editor.show_active_tab(root)));
        }
        fn count_lines(shape: &egui::Shape, color: egui::Color32) -> usize {
            match shape {
                egui::Shape::LineSegment { stroke, .. } if stroke.color == color => 1,
                egui::Shape::Path(path) if path.stroke.color == egui::epaint::ColorMode::Solid(color) => 1,
                egui::Shape::Vec(shapes) => shapes.iter().map(|shape| count_lines(shape, color)).sum(),
                _ => 0,
            }
        }
        let shapes = output.unwrap().shapes;
        let sql_lines: usize = shapes.iter().map(|shape| count_lines(&shape.shape, egui::Color32::from_rgb(156, 66, 196))).sum();
        let db_lines: usize = shapes.iter().map(|shape| count_lines(&shape.shape, egui::Color32::from_gray(85))).sum();
        assert_eq!(sql_lines > 0, sql_visible, "{mode:?}");
        assert_eq!(db_lines > 0, database_visible, "{mode:?}");
    }
}
