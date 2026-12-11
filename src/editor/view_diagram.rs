use super::*;
use crate::diagram::models::{Dbms, Schema};
use sqlparser::{
    ast::{ObjectName, Query, Statement, TableFactor, Visit, Visitor},
    keywords::Keyword,
    parser::Parser,
    tokenizer::{Token, Tokenizer},
};
use std::ops::ControlFlow;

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

#[derive(Default)]
pub struct References {
    pub scopes: Vec<HashSet<String>>,
    pub names: Vec<Vec<String>>,
}

impl Visitor for References {
    type Break = String;

    fn pre_visit_query(&mut self, query: &Query) -> ControlFlow<String> {
        self.scopes.push(
            query
                .with
                .iter()
                .flat_map(|with| &with.cte_tables)
                .map(|cte| cte.alias.name.value.to_lowercase())
                .collect(),
        );
        ControlFlow::Continue(())
    }

    fn post_visit_query(&mut self, _: &Query) -> ControlFlow<String> {
        self.scopes.pop();
        ControlFlow::Continue(())
    }

    fn pre_visit_table_factor(&mut self, factor: &TableFactor) -> ControlFlow<String> {
        match factor {
            TableFactor::Table {
                name, args: None, ..
            } => {
                let Some(parts) = object_parts(name) else {
                    return ControlFlow::Break(format!(
                        "Dynamic table name '{name}' cannot be diagrammed."
                    ));
                };
                if parts.len() != 1
                    || !self
                        .scopes
                        .iter()
                        .rev()
                        .any(|scope| scope.contains(&parts[0].to_lowercase()))
                {
                    self.names.push(parts);
                }
            }
            TableFactor::Derived { .. }
            | TableFactor::NestedJoin { .. }
            | TableFactor::Pivot { .. }
            | TableFactor::Unpivot { .. } => {}
            _ => {
                return ControlFlow::Break(format!(
                    "This view uses a table source that cannot be resolved from stored tables: {factor}"
                ));
            }
        }
        ControlFlow::Continue(())
    }
}

pub fn object_parts(name: &ObjectName) -> Option<Vec<String>> {
    name.0
        .iter()
        .map(|part| part.as_ident().map(|ident| ident.value.clone()))
        .collect()
}

pub fn parse_view_query(sql: &str, system: &dyn crate::dbms::Dialect) -> Result<Box<Query>, String> {
    let dialect = system.sql_parser();
    let mut tokens = Tokenizer::new(dialect, sql)
        .tokenize()
        .map_err(|error| error.to_string())?;
    tokens.retain(|token| !matches!(token, Token::Whitespace(_)));
    let keyword = |token: &Token, expected| matches!(token, Token::Word(word) if word.quote_style.is_none() && word.keyword == expected);
    if tokens
        .first()
        .is_some_and(|token| keyword(token, Keyword::CREATE) || keyword(token, Keyword::ALTER))
    {
        let view = tokens
            .iter()
            .take(5)
            .position(|token| keyword(token, Keyword::VIEW))
            .ok_or("Expected a stored CREATE VIEW or ALTER VIEW definition.")?;
        let mut depth = 0;
        let body = tokens
            .iter()
            .enumerate()
            .skip(view + 1)
            .find_map(|(index, token)| {
                match token {
                    Token::LParen => depth += 1,
                    Token::RParen => depth -= 1,
                    _ => {}
                }
                (depth == 0 && keyword(token, Keyword::AS)).then_some(index + 1)
            })
            .ok_or("The view definition has no AS query body.")?;
        tokens.drain(..body);
    }
    if tokens.last() == Some(&Token::SemiColon) {
        tokens.pop();
    }
    if tokens.len() >= 3
        && [Keyword::WITH, Keyword::CHECK, Keyword::OPTION]
            .into_iter()
            .zip(&tokens[tokens.len() - 3..])
            .all(|(expected, token)| keyword(token, expected))
    {
        tokens.truncate(tokens.len() - 3);
    }
    let mut statements = Parser::new(dialect)
        .with_recursion_limit(50)
        .with_tokens(tokens)
        .parse_statements()
        .map_err(|error| format!("Could not parse view SQL: {error}"))?;
    if statements.len() != 1 {
        return Err("The view definition must contain one SELECT query.".into());
    }
    match statements.remove(0) {
        Statement::Query(query) => Ok(query),
        _ => Err("The view definition must contain one SELECT query.".into()),
    }
}

pub fn references(sql: &str, system: &dyn crate::dbms::Dialect) -> Result<Vec<Vec<String>>, String> {
    let query = parse_view_query(sql, system)?;
    let mut visitor = References::default();
    if let ControlFlow::Break(error) = query.visit(&mut visitor) {
        return Err(error);
    }
    Ok(visitor.names)
}

pub fn validate_view_definition(sql: &str, name: &str, system: &dyn crate::dbms::Dialect) -> Result<(), String> {
    let mut parser = Parser::new(system.sql_parser()).try_with_sql(sql).map_err(|error| error.to_string())?;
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
    let object = parser.parse_object_name(false).map_err(|error| error.to_string())?;
    let parts = object_parts(&object).ok_or("The view name is not supported.")?;
    let expected = name.split('.').collect::<Vec<_>>();
    let same = |a: &str, b: &str| if system.case_sensitive_names() { a == b } else { a.eq_ignore_ascii_case(b) };
    let default_schema = system.default_schema();
    let implicit = system.implicit_qualifier();
    let matches = if parts.len() == 1 && expected.len() == 2 && default_schema.is_some_and(|schema| same(expected[0], schema)) {
        same(&parts[0], expected[1])
    } else if parts.len() == 2 && expected.len() == 1 && implicit.is_some_and(|qualifier| parts[0].eq_ignore_ascii_case(qualifier)) {
        parts[1].eq_ignore_ascii_case(expected[0])
    } else {
        parts.len() == expected.len() && parts.iter().zip(expected).all(|(a, b)| a.eq_ignore_ascii_case(b))
    };
    if !matches {
        return Err(format!("The definition names '{object}', not the view '{name}'."));
    }
    Ok(())
}

pub fn subset(
    schema: &Schema,
    view_name: &str,
    system: &dyn crate::dbms::Dialect,
    database: Option<&str>,
) -> Result<Schema, String> {
    fn expand(
        schema: &Schema,
        name: &str,
        system: &dyn crate::dbms::Dialect,
        database: Option<&str>,
        visiting: &mut HashSet<String>,
        expanded: &mut HashSet<String>,
        tables: &mut HashSet<u64>,
    ) -> Result<(), String> {
        if expanded.contains(name) {
            return Ok(());
        }
        if visiting.len() >= 50 || !visiting.insert(name.to_owned()) {
            return Err(format!(
                "Circular or excessively nested view dependency at '{name}'."
            ));
        }
        let view = schema
            .views
            .iter()
            .find(|view| view.name == name)
            .ok_or("The view no longer exists.")?;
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
            if parts.len() == 2 && system.implicit_qualifier().is_some_and(|qualifier| parts[0].eq_ignore_ascii_case(qualifier)) {
                parts.remove(0);
            }
            let candidates = if let (1, Some(default)) = (parts.len(), system.default_schema()) {
                let namespace = name.rsplit_once('.').map_or(default, |(namespace, _)| namespace);
                vec![format!("{namespace}.{}", parts[0]), format!("{default}.{}", parts[0])]
            } else {
                vec![parts.join(".")]
            };
            let mut found = false;
            for candidate in candidates {
                let matches: Vec<_> = schema
                    .tables
                    .iter()
                    .map(|table| (table.name.as_str(), Some(table.id)))
                    .chain(schema.views.iter().map(|view| (view.name.as_str(), None)))
                    .filter(|(name, _)| name.eq_ignore_ascii_case(&candidate))
                    .collect();
                if matches.len() > 1 {
                    return Err(format!(
                        "View '{name}' has an ambiguous dependency '{candidate}'."
                    ));
                }
                if let Some((dependency, table)) = matches.first() {
                    if let Some(id) = table {
                        tables.insert(*id);
                    } else {
                        expand(
                            schema, dependency, system, database, visiting, expanded, tables,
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
        visiting.remove(name);
        expanded.insert(name.to_owned());
        Ok(())
    }
    let mut ids = HashSet::new();
    expand(
        schema,
        view_name,
        system,
        database,
        &mut HashSet::new(),
        &mut HashSet::new(),
        &mut ids,
    )?;
    if ids.is_empty() {
        return Err(format!(
            "View '{view_name}' has no stored source tables to diagram."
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
        procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
        island_names: Vec::new(),
        refresh_baseline: None,
    })
}

fn with_sql_joins(
    schema: &Schema,
    name: &str,
    system: &dyn crate::dbms::Dialect,
    database: Option<&str>,
) -> Result<(Schema, HashSet<u64>, u64, Vec<String>), String> {
    let mut result = subset(schema, name, system, database)?;
    let mut next_id = result.tables.iter()
        .flat_map(|table| std::iter::once(table.id).chain(table.columns.iter().map(|column| column.id)))
        .chain(result.relationships.iter().map(|link| link.id))
        .max().unwrap_or(0).checked_add(1).ok_or("Model ID space exhausted.")?;
    let extraction = match super::view_sql_joins::extract(schema, name, system, database) {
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
        let definition = schema.views.iter().find(|view| view.name == name)
            .and_then(|view| view.definition.clone())
            .ok_or("The view definition is encrypted or inaccessible (VIEW DEFINITION permission required).")?;
        let original_schema = schema.clone();
        let (schema, sql_join_ids, next_id, join_warnings) = with_sql_joins(schema, name, self.registry.get(dbms), database)?;
        let mut child = Editor::with_registry(Err(String::new()), self.registry.clone(), false);
        child.native_types = native;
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
                name: name.to_owned(),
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
        let view = self.view_diagrams.get_mut(&id).ok_or("The view designer no longer exists.")?;
        let mut schema = view.schema.clone();
        let stored = schema.views.iter_mut().find(|entry| entry.name == view.name)
            .ok_or("The view no longer exists in the designer snapshot.")?;
        stored.definition = Some(view.sql.clone());
        let (subset, sql_join_ids, next_id, join_warnings) =
            with_sql_joins(&schema, &view.name, registry.get(view.dbms), view.database.as_deref())?;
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
        let view = self.view_diagrams.get(&id).ok_or("The view designer no longer exists.")?;
        let target = view.target.clone().ok_or("This view has no model save target.")?;
        let name = view.name.clone();
        let sql = view.sql.clone();
        let expected = view.target_definition.clone();
        let system = self.registry.get(view.dbms);
        validate_view_definition(&sql, &name, system)?;
        let mut schema = view.schema.clone();
        schema.views.iter_mut().find(|entry| entry.name == name)
            .ok_or("The view no longer exists in the designer snapshot.")?
            .definition = Some(sql.clone());
        subset(&schema, &name, system, view.database.as_deref())?;
        let model = self.diagram.models.get_mut(target.model).ok_or("The model no longer exists.")?;
        let target_schema = match target.kind {
            super::explorer::ModelKind::Logical => &mut model.logical,
            super::explorer::ModelKind::Physical(index) => {
                let physical = model.physical_models.get_mut(index).ok_or("The physical model no longer exists.")?;
                if target.source.as_ref().is_some_and(|source| !physical.actuals.iter().any(|actual| &actual.source == source)) {
                    return Err("The database is no longer attached to this physical model.".into());
                }
                &mut physical.schema
            }
            super::explorer::ModelKind::Actual(_) => return Err("Actual database views cannot be saved directly.".into()),
        };
        let current = target_schema.views.iter().find(|entry| entry.name == name);
        if current.map(|entry| entry.definition.clone()) != expected {
            return Err("The model view changed since this designer was opened. Reopen it before saving.".into());
        }
        if let Some(entry) = target_schema.views.iter_mut().find(|entry| entry.name == name) {
            entry.definition = Some(sql.clone());
        } else {
            target_schema.views.push(crate::diagram::models::DatabaseView { name, definition: Some(sql.clone()) });
        }
        let view = self.view_diagrams.get_mut(&id).expect("view designer exists");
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
        let action = egui::CentralPanel::default().show(root, |ui| {
            super::view_designer_ui::show(ui, id, view, self.wrap_completion_names)
        }).inner;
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
