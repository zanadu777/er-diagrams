use super::{
    query_action_cache::QueryActionCache,
    query_editor::State,
    query_syntax::{Diagnostic, QuickAction},
};
use crate::diagram::{Table, models::Schema};
use eframe::egui;
use std::sync::mpsc;

pub struct AnalysisWorker {
    pub key: QueryActionCache,
    pub receiver: mpsc::Receiver<(Vec<Diagnostic>, Vec<QuickAction>)>,
}

pub fn schema_names(schema: &Schema) -> Schema {
    Schema {
        tables: schema.tables.iter().map(|table| Table {
            id: table.id,
            name: table.name.clone(),
            schema_name: table.schema_name.clone(),
            columns: table.columns.clone(),
            x: 0.0,
            y: 0.0,
            header_color: table.header_color,
            is_lookup: false,
            is_subtype: false,
            is_join: false,
            sync_key: false,
            specified_values: false,
            lookup_rows: Vec::new(),
            identity_overrides: Default::default(),
            row_version_columns: Default::default(),
            native: None,
        }).collect(),
        relationships: Vec::new(),
        procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(),
        refresh_baseline: None,
        island_names: Vec::new(),
    }
}

impl AnalysisWorker {
    pub fn start(
        ctx: &egui::Context,
        dialect: std::sync::Arc<dyn crate::dbms::Dialect>,
        sql: &str,
        schemas: &[(&str, &str, &Schema)],
        database: &str,
    ) -> Result<Self, String> {
        let key = QueryActionCache::new(sql, schemas, database, Vec::new());
        let sql = sql.to_owned();
        let database = database.to_owned();
        let schemas = schemas
            .iter()
            .map(|(lookup, name, schema)| {
                (
                    lookup.to_string(),
                    name.to_string(),
                    schema_names(schema),
                )
            })
            .collect::<Vec<_>>();
        let ctx = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("sql-analysis".into())
            .spawn(move || {
                let schemas = schemas
                    .iter()
                    .map(|(lookup, name, schema)| (lookup.as_str(), name.as_str(), schema))
                    .collect::<Vec<_>>();
                let mut state = State { dialect: Some(dialect), ..State::default() };
                state.update_actions(&sql, &schemas, &database);
                let actions = state
                    .action_cache
                    .take()
                    .expect("completed SQL analysis")
                    .actions;
                let _ = sender.send((state.syntax, actions));
                ctx.request_repaint();
            })
            .map_err(|error| format!("Could not start SQL analysis: {error}"))?;
        Ok(Self { key, receiver })
    }
}
