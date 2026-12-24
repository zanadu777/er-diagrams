use super::*;
use crate::diagram::models::{DatabaseView, Dbms, Schema, ViewIdentity};
pub use crate::ddl::view_sql::{object_parts, parse_view_query, references};
use sqlparser::{keywords::Keyword, parser::Parser};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RelationshipDisplay {
    Database,
    Sql,
    #[default]
    Both,
}

pub struct ViewDiagram {
    pub title: String,
    pub editor: Box<Editor>,
    pub fit_pending: bool,
    pub sql: String,
    pub saved_sql: String,
    pub sql_editor: super::query_editor::State,
    pub sql_zoom: u32,
    pub layout: super::view_designer_ui::DesignerLayout,
    pub split_fraction: f32,
    pub schema: Schema,
    pub database: Option<String>,
    pub dbms: Dbms,
    pub name: String,
    pub schema_name: Option<String>,
    pub target: Option<ViewTarget>,
    pub target_definition: Option<Option<String>>,
    pub join_warnings: Vec<String>,
}

#[derive(Clone)]
pub struct ViewTarget {
    pub model: usize,
    pub kind: super::explorer::ModelKind,
    pub source: Option<crate::diagram::models::DatabaseSource>,
}

pub fn validate_view_definition(
    sql: &str,
    name: &str,
    system: &dyn crate::dbms::Dialect,
) -> Result<(), String> {
    validate_view_identity(sql, &ViewIdentity { schema_name: None, name: name.into() }, system)
}

pub fn validate_view_identity(
    sql: &str,
    identity: &ViewIdentity,
    system: &dyn crate::dbms::Dialect,
) -> Result<(), String> {
    if system.dbms() == Dbms::PostgreSql {
        return crate::dbms::postgres::script::view::validate(sql, identity).map(|_| ());
    }
    let mut parser = Parser::new(system.sql_parser())
        .try_with_sql(sql)
        .map_err(|error| error.to_string())?;
    let create = parser.parse_keyword(Keyword::CREATE);
    if create && parser.parse_keyword(Keyword::OR) && !parser.parse_keyword(Keyword::ALTER) {
        return Err("Expected CREATE OR ALTER VIEW.".into());
    }
    if !create && !parser.parse_keyword(Keyword::ALTER) {
        return Err("Save requires a CREATE VIEW or ALTER VIEW definition.".into());
    }
    if !parser.parse_keyword(Keyword::VIEW) {
        return Err("Save requires a CREATE VIEW or ALTER VIEW definition.".into());
    }
    let object = parser
        .parse_object_name(false)
        .map_err(|error| error.to_string())?;
    let parts = object_parts(&object).ok_or("The view name is not supported.")?;
    let expected = match &identity.schema_name {
        Some(schema) => vec![schema.as_str(), identity.name.as_str()],
        None if matches!(system.dbms(), Dbms::DuckDb | Dbms::SqlServer) => vec![identity.name.as_str()],
        None => identity.name.split('.').collect::<Vec<_>>(),
    };
    let same = |a: &str, b: &str| {
        if system.case_sensitive_names() {
            a == b
        } else {
            a.eq_ignore_ascii_case(b)
        }
    };
    let default_schema = system.default_schema();
    let implicit = system.implicit_qualifier();
    let matches = if parts.len() == 1
        && expected.len() == 2
        && default_schema.is_some_and(|schema| same(expected[0], schema))
    {
        same(&parts[0], expected[1])
    } else if parts.len() == 2
        && expected.len() == 1
        && implicit.is_some_and(|qualifier| parts[0].eq_ignore_ascii_case(qualifier))
    {
        parts[1].eq_ignore_ascii_case(expected[0])
    } else {
        parts.len() == expected.len()
            && parts
                .iter()
                .zip(expected)
                .all(|(a, b)| same(a, b))
    };
    if !matches {
        return Err(format!(
            "The definition names '{object}', not the view '{}'.", identity.name
        ));
    }
    Ok(())
}

pub(super) fn view_matches_parts(view: &DatabaseView, parts: &[String], system: &dyn crate::dbms::Dialect) -> bool {
    let same = |a: &str, b: &str| {
        if system.case_sensitive_names() { a == b } else { a.eq_ignore_ascii_case(b) }
    };
    match (view.schema_name.as_deref(), parts) {
        (Some(schema), [candidate, name]) => same(schema, candidate) && same(&view.name, name),
        (Some(schema), [name]) => system.default_schema().is_some_and(|default| same(schema, default)) && same(&view.name, name),
        (Some(_), _) => false,
        (None, [name]) if matches!(system.dbms(), Dbms::DuckDb | Dbms::SqlServer | Dbms::PostgreSql) => same(&view.name, name),
        (None, [schema, name]) if matches!(system.dbms(), Dbms::DuckDb | Dbms::SqlServer | Dbms::PostgreSql) =>
            system.default_schema().is_some_and(|default| same(schema, default)) && same(&view.name, name),
        (None, _) if matches!(system.dbms(), Dbms::SqlServer | Dbms::PostgreSql) => false,
        (None, _) => same(&view.name, &parts.join(".")),
    }
}

pub(super) fn find_view<'a>(schema: &'a Schema, identity: &ViewIdentity) -> Result<&'a DatabaseView, String> {
    let mut matches = schema.views.iter().filter(|view| view.schema_name == identity.schema_name && view.name == identity.name);
    let view = matches.next().ok_or("The view no longer exists.")?;
    if matches.next().is_some() {
        return Err("The view identity is duplicated.".into());
    }
    Ok(view)
}

pub(super) fn view_namespace<'a>(identity: &'a ViewIdentity, system: &'a dyn crate::dbms::Dialect, default: &'a str) -> &'a str {
    identity.schema_name.as_deref().unwrap_or_else(|| {
        if matches!(system.dbms(), Dbms::DuckDb | Dbms::SqlServer | Dbms::PostgreSql) {
            default
        } else {
            identity.name.rsplit_once('.').map_or(default, |(namespace, _)| namespace)
        }
    })
}

pub(super) fn table_matches_parts(
    table: &crate::diagram::Table,
    parts: &[String],
    system: &dyn crate::dbms::Dialect,
) -> bool {
    let same = |a: &str, b: &str| {
        if system.case_sensitive_names() { a == b } else { a.eq_ignore_ascii_case(b) }
    };
    match (table.schema_name.as_deref(), parts) {
        (Some(schema), [candidate_schema, name]) =>
            same(schema, candidate_schema) && same(&table.name, name),
        (Some(_), _) => false,
        (None, [name]) => same(&table.name, name),
        (None, [schema, name]) if matches!(system.dbms(), Dbms::DuckDb | Dbms::SqlServer | Dbms::PostgreSql) =>
            system.default_schema().is_some_and(|default| same(schema, default)) && same(&table.name, name),
        (None, _) if matches!(system.dbms(), Dbms::SqlServer | Dbms::PostgreSql) => false,
        (None, _) => same(&table.name, &parts.join(".")),
    }
}

pub fn subset(
    schema: &Schema,
    view_name: &str,
    system: &dyn crate::dbms::Dialect,
    database: Option<&str>,
) -> Result<Schema, String> {
    subset_identity(schema, &ViewIdentity { schema_name: None, name: view_name.into() }, system, database)
}

pub fn subset_identity(
    schema: &Schema,
    identity: &ViewIdentity,
    system: &dyn crate::dbms::Dialect,
    database: Option<&str>,
) -> Result<Schema, String> {
    fn expand(
        schema: &Schema,
        identity: &ViewIdentity,
        system: &dyn crate::dbms::Dialect,
        database: Option<&str>,
        visiting: &mut HashSet<ViewIdentity>,
        expanded: &mut HashSet<ViewIdentity>,
        tables: &mut HashSet<u64>,
    ) -> Result<(), String> {
        if expanded.contains(identity) {
            return Ok(());
        }
        if visiting.len() >= 50 || !visiting.insert(identity.clone()) {
            return Err(format!(
                "Circular or excessively nested view dependency at '{}'.", identity.name
            ));
        }
        let view = find_view(schema, identity)?;
        let name = view.qualified_name();
        let sql = view.definition.as_deref().ok_or_else(|| format!("The definition of view '{name}' is encrypted or inaccessible (VIEW DEFINITION permission required)."))?;
        for mut parts in references(sql, system).map_err(|error| format!("{name}: {error}"))? {
            if parts.len() >= 3 {
                if parts.len() != 3
                    || !database.is_some_and(|database| database.eq_ignore_ascii_case(&parts[0]))
                {
                    return Err(format!(
                        "View '{name}' references '{}', which is outside this schema snapshot.",
                        parts.join(".")
                    ));
                }
                parts.remove(0);
            }
            if parts.len() == 2
                && system
                    .implicit_qualifier()
                    .is_some_and(|qualifier| parts[0].eq_ignore_ascii_case(qualifier))
            {
                parts.remove(0);
            }
            let candidates = if let (1, Some(default)) = (parts.len(), system.default_schema()) {
                let namespace = view_namespace(identity, system, default);
                vec![
                    vec![namespace.to_owned(), parts[0].clone()],
                    vec![default.to_owned(), parts[0].clone()],
                ]
            } else {
                vec![parts.clone()]
            };
            let mut found = false;
            for candidate in candidates {
                let matches: Vec<_> = schema
                    .tables
                    .iter()
                    .filter(|table| table_matches_parts(table, &candidate, system))
                    .map(|table| (None, Some(table.id)))
                    .chain(schema.views.iter()
                        .filter(|view| view_matches_parts(view, &candidate, system))
                        .map(|view| (Some(view.identity()), None)))
                    .collect();
                if matches.len() > 1 {
                    return Err(format!(
                        "View '{name}' has an ambiguous dependency '{}'.", candidate.join(".")
                    ));
                }
                if let Some((dependency, table)) = matches.first() {
                    if let Some(id) = table {
                        tables.insert(*id);
                    } else {
                        expand(
                            schema, dependency.as_ref().expect("view dependency"), system, database, visiting, expanded, tables,
                        )?;
                    }
                    found = true;
                    break;
                }
            }
            if !found {
                return Err(format!(
                    "View '{name}' references '{}', which is not in this schema snapshot. Refresh the actual database to load missing tables or views.",
                    parts.join(".")
                ));
            }
        }
        visiting.remove(identity);
        expanded.insert(identity.clone());
        Ok(())
    }
    let mut ids = HashSet::new();
    expand(
        schema,
        identity,
        system,
        database,
        &mut HashSet::new(),
        &mut HashSet::new(),
        &mut ids,
    )?;
    if ids.is_empty() {
        return Err(format!(
            "View '{}' has no stored source tables to diagram.", identity.name
        ));
    }
    Ok(Schema {
        tables: schema
            .tables
            .iter()
            .filter(|table| ids.contains(&table.id))
            .cloned()
            .collect(),
        relationships: schema
            .relationships
            .iter()
            .filter(|link| ids.contains(&link.from_table) && ids.contains(&link.to_table))
            .cloned()
            .collect(),
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        views: Vec::new(),
        island_names: Vec::new(),
        refresh_baseline: None,
    })
}

fn with_sql_joins(
    schema: &Schema,
    identity: &ViewIdentity,
    system: &dyn crate::dbms::Dialect,
    database: Option<&str>,
) -> Result<(Schema, HashSet<u64>, u64, Vec<String>), String> {
    let mut result = subset_identity(schema, identity, system, database)?;
    let mut next_id = result
        .tables
        .iter()
        .flat_map(|table| {
            std::iter::once(table.id).chain(table.columns.iter().map(|column| column.id))
        })
        .chain(result.relationships.iter().map(|link| link.id))
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or("Model ID space exhausted.")?;
    let extraction = match super::view_sql_joins::extract_identity(schema, identity, system, database) {
        Ok(extraction) => extraction,
        Err(error) => super::view_sql_joins::JoinExtraction {
            edges: Vec::new(),
            warnings: vec![format!("Could not inspect SQL relationships: {error}")],
        },
    };
    let mut ids = HashSet::new();
    for edge in extraction.edges {
        let id = next_id;
        next_id = next_id.checked_add(1).ok_or("Model ID space exhausted.")?;
        ids.insert(id);
        result.relationships.push(Relationship {
            id,
            from_table: edge.from_table,
            from_column: edge.from_column,
            to_table: edge.to_table,
            to_column: edge.to_column,
            foreign_key: None,
        });
    }
    Ok((result, ids, next_id, extraction.warnings))
}

impl Editor {
    pub fn open_view_subset(
        &mut self,
        schema: &Schema,
        name: &str,
        dbms: Dbms,
        database: Option<&str>,
        title: String,
        native: bool,
    ) -> Result<(), String> {
        self.open_view_subset_identity(schema, &ViewIdentity { schema_name: None, name: name.into() }, dbms, database, title, native)
    }

    pub(super) fn open_view_subset_identity(
        &mut self,
        schema: &Schema,
        identity: &ViewIdentity,
        dbms: Dbms,
        database: Option<&str>,
        title: String,
        native: bool,
    ) -> Result<(), String> {
        let definition = find_view(schema, identity)?.definition.clone()
            .ok_or("The view definition is encrypted or inaccessible (VIEW DEFINITION permission required).")?;
        let original_schema = schema.clone();
        let (schema, sql_join_ids, next_id, join_warnings) =
            with_sql_joins(schema, identity, self.registry.get(dbms), database)?;
        let mut child = Editor::with_registry(Err(String::new()), self.registry.clone(), false);
        child.native_types = native;
        child.physical_dbms = native.then_some(dbms);
        child.key_style = self.key_style;
        child.diagram.tables = schema.tables;
        child.diagram.relationships = schema.relationships;
        child.diagram.next_id = next_id;
        child.sql_join_ids = sql_join_ids;
        auto_layout::arrange(&mut child.diagram, &HashSet::new());
        child.reset_history();
        let id = self
            .view_diagrams
            .last_key_value()
            .map_or(Some(1), |(id, _)| id.checked_add(1))
            .ok_or("View diagram tab ID space exhausted.")?;
        self.view_diagrams.insert(
            id,
            ViewDiagram {
                title,
                editor: Box::new(child),
                fit_pending: true,
                sql: definition.clone(),
                saved_sql: definition,
                sql_editor: Default::default(),
                sql_zoom: 100,
                layout: super::view_designer_ui::DesignerLayout::Vertical,
                split_fraction: 0.5,
                schema: original_schema,
                database: database.map(str::to_owned),
                dbms,
                name: identity.name.clone(),
                schema_name: identity.schema_name.clone(),
                target: None,
                target_definition: None,
                join_warnings,
            },
        );
        self.active_tab = DesignTab::ViewDiagram(id);
        Ok(())
    }

    pub fn apply_view_sql(&mut self, id: u64) -> Result<(), String> {
        let registry = self.registry.clone();
        let view = self
            .view_diagrams
            .get_mut(&id)
            .ok_or("The view designer no longer exists.")?;
        let mut schema = view.schema.clone();
        let stored = schema
            .views
            .iter_mut()
            .find(|entry| entry.name == view.name && entry.schema_name == view.schema_name)
            .ok_or("The view no longer exists in the designer snapshot.")?;
        stored.definition = Some(view.sql.clone());
        let (subset, sql_join_ids, next_id, join_warnings) = with_sql_joins(
            &schema,
            &ViewIdentity { schema_name: view.schema_name.clone(), name: view.name.clone() },
            registry.get(view.dbms),
            view.database.as_deref(),
        )?;
        view.editor.diagram.tables = subset.tables;
        view.editor.diagram.relationships = subset.relationships;
        view.editor.diagram.next_id = next_id;
        view.editor.sql_join_ids = sql_join_ids;
        view.join_warnings = join_warnings;
        view.editor.route_cache = Default::default();
        view.editor.selected_tables.clear();
        view.editor.selected = None;
        view.editor.selected_relationship = None;
        auto_layout::arrange(&mut view.editor.diagram, &HashSet::new());
        view.editor.reset_history();
        view.fit_pending = true;
        view.schema = schema;
        Ok(())
    }

    pub fn save_view_sql(&mut self, id: u64) -> Result<(), String> {
        let view = self
            .view_diagrams
            .get(&id)
            .ok_or("The view designer no longer exists.")?;
        let target = view
            .target
            .clone()
            .ok_or("This view has no model save target.")?;
        let name = view.name.clone();
        let identity = ViewIdentity { schema_name: view.schema_name.clone(), name: name.clone() };
        let sql = view.sql.clone();
        let expected = view.target_definition.clone();
        let system = self.registry.get(view.dbms);
        validate_view_identity(&sql, &identity, system)?;
        let mut schema = view.schema.clone();
        schema
            .views
            .iter_mut()
            .find(|entry| entry.name == name && entry.schema_name == identity.schema_name)
            .ok_or("The view no longer exists in the designer snapshot.")?
            .definition = Some(sql.clone());
        subset_identity(&schema, &identity, system, view.database.as_deref())?;
        let model = self
            .diagram
            .models
            .get_mut(target.model)
            .ok_or("The model no longer exists.")?;
        let target_schema = match target.kind {
            super::explorer::ModelKind::Logical => &mut model.logical,
            super::explorer::ModelKind::Physical(index) => {
                let physical = model
                    .physical_models
                    .get_mut(index)
                    .ok_or("The physical model no longer exists.")?;
                if target.source.as_ref().is_some_and(|source| {
                    !physical
                        .actuals
                        .iter()
                        .any(|actual| &actual.source == source)
                }) {
                    return Err("The database is no longer attached to this physical model.".into());
                }
                &mut physical.schema
            }
            super::explorer::ModelKind::Actual(_) => {
                return Err("Actual database views cannot be saved directly.".into());
            }
        };
        let mut matches = target_schema.views.iter().filter(|entry| entry.name == name && entry.schema_name == identity.schema_name);
        let current = matches.next();
        if matches.next().is_some() {
            return Err("The model contains duplicate view identities.".into());
        }
        if current.map(|entry| entry.definition.clone()) != expected {
            return Err(
                "The model view changed since this designer was opened. Reopen it before saving."
                    .into(),
            );
        }
        if let Some(entry) = target_schema
            .views
            .iter_mut()
            .find(|entry| entry.name == name && entry.schema_name == identity.schema_name)
        {
            entry.definition = Some(sql.clone());
        } else {
            let mut source = find_view(&view.schema, &identity)?.clone();
            source.definition = Some(sql.clone());
            target_schema.views.push(source);
        }
        let view = self
            .view_diagrams
            .get_mut(&id)
            .expect("view designer exists");
        view.saved_sql = sql.clone();
        view.target_definition = Some(Some(sql));
        self.capture_toolbar_edit();
        Ok(())
    }

    pub fn view_diagram_toolbar(&mut self, ui: &mut egui::Ui, id: u64) {
        let Some(view) = self.view_diagrams.get_mut(&id) else {
            return;
        };
        let child = &mut view.editor;
        ui.horizontal(|ui| {
            ui.label("View diagram:");
            for (tool, label) in [(Tool::Select, "Select"), (Tool::Hand, "Hand")] {
                if ui.selectable_label(child.tool == tool, label).clicked() {
                    child.set_tool(tool);
                }
            }
            ui.separator();
            child.history_buttons(ui);
            ui.separator();
            ui.label("Notation:");
            egui::ComboBox::from_id_salt("view_diagram_notation")
                .selected_text(match child.diagram.notation {
                    crate::diagram::Notation::Idef1x => "IDEF1X",
                    crate::diagram::Notation::CrowsFoot => "Crow's Foot",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut child.diagram.notation,
                        crate::diagram::Notation::Idef1x,
                        "IDEF1X",
                    );
                    ui.selectable_value(
                        &mut child.diagram.notation,
                        crate::diagram::Notation::CrowsFoot,
                        "Crow's Foot",
                    );
                });
            notation::connection_style_selector(ui, &mut child.diagram.connection_style);
        });
        layout::toolbar(ui, &mut child.diagram, &child.selected_tables, false);
        child.capture_toolbar_edit();
    }

    pub fn show_view_diagram(&mut self, root: &mut egui::Ui, id: u64) {
        let Some(view) = self.view_diagrams.get_mut(&id) else {
            self.select_open_tab();
            return;
        };
        view.editor.key_style = self.key_style;
        let action = egui::CentralPanel::default()
            .show(root, |ui| {
                super::view_designer_ui::show(ui, id, view, self.wrap_completion_names)
            })
            .inner;
        if action.apply {
            if let Err(error) = self.apply_view_sql(id) {
                self.error = Some(format!("Could not update view diagram: {error}"));
            }
        }
        if action.save {
            if let Err(error) = self.save_view_sql(id) {
                self.error = Some(format!("Could not save view definition: {error}"));
            }
        }
    }
}
