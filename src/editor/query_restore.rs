use super::query::{QueryResult, QueryState};
use super::*;

impl QueryState {
    pub fn matches_snapshot(&self, saved: &crate::storage::QuerySession, diagram: &std::path::Path, active: DesignTab) -> bool {
        if saved.diagram != diagram { return false; }
        let mut tabs = self.tabs.iter().filter(|tab| tab.model.is_some());
        let mut active_index = None;
        for (index, old) in saved.tabs.iter().enumerate() {
            let Some(tab) = tabs.next() else { return false; };
            if active == DesignTab::Query(tab.id) { active_index = Some(index); }
            if tab.model != Some(old.model) || tab.source != old.source || tab.title != old.title
                || tab.dbms != old.dbms || tab.sql != old.sql || tab.output_height != old.output_height
                || tab.zoom_percent != old.zoom_percent || tab.messages != old.messages {
                return false;
            }
        }
        tabs.next().is_none() && saved.active == active_index
    }

    pub fn snapshot(&self, diagram: PathBuf, active: DesignTab) -> crate::storage::QuerySession {
        let mut tabs = Vec::new();
        let mut active_index = None;
        for tab in &self.tabs {
            if let Some(model) = tab.model {
                if active == DesignTab::Query(tab.id) {
                    active_index = Some(tabs.len());
                }
                tabs.push(crate::storage::SavedQuery {
                    model,
                    source: tab.source.clone(),
                    title: tab.title.clone(),
                    dbms: tab.dbms,
                    sql: tab.sql.clone(),
                    output_height: tab.output_height,
                    zoom_percent: tab.zoom_percent,
                    messages: tab.messages,
                });
            }
        }
        crate::storage::QuerySession {
            diagram,
            tabs,
            active: active_index,
            connections: Vec::new(),
        }
    }

    pub fn restore(&mut self, saved: crate::storage::QuerySession) -> Option<u64> {
        let mut selected = None;
        for (index, tab) in saved.tabs.into_iter().enumerate() {
            let id = self.open_tab(tab.source, Some(tab.model));
            let restored = self.tabs.last_mut().expect("query was just opened");
            restored.sql = tab.sql;
            restored.title = tab.title;
            restored.dbms = tab.dbms;
            restored.output_height = if tab.output_height.is_finite() {
                tab.output_height.max(100.0)
            } else {
                crate::storage::default_output_height()
            };
            restored.zoom_percent = tab.zoom_percent.clamp(50, 200);
            restored.messages = tab.messages;
            restored.reconnect_pending = restored.source.is_some();
            if saved.active == Some(index) {
                selected = Some(id);
            }
        }
        selected
    }
}

impl Editor {
    pub fn reconnect_restored_queries(&mut self, ctx: &egui::Context) {
        let pending: Vec<_> = self
            .queries
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| tab.reconnect_pending)
            .filter_map(|(index, tab)| Some((index, tab.source.clone()?, tab.model)))
            .collect();
        for (index, source, model) in pending {
            self.queries.tabs[index].reconnect_pending = false;
            match self.explorer_connection(&source) {
                Ok(profile) => {
                    let tab = &mut self.queries.tabs[index];
                    if let Err(error) = tab.session.start(
                        Box::new(super::sql_server_query::SqlServerBackend::new(profile)),
                        ctx.clone(),
                    ) {
                        self.error = Some(format!("Could not restore connection: {error}"));
                        continue;
                    }
                    if let Some(model) = model {
                        if self
                            .diagram
                            .models
                            .get(model)
                            .is_some_and(|entry| entry.has_source(&source))
                            && self.explorer.schema_for_source(model, &source).is_none()
                        {
                            self.explorer.queue_refresh(model, source.clone());
                        }
                    }
                }
                Err(error) => {
                    let tab = &mut self.queries.tabs[index];
                    tab.session.result = Some(QueryResult {
                        message: format!("Could not restore connection: {error}"),
                        failed: true,
                        ..Default::default()
                    });
                    tab.messages = true;
                }
            }
        }
    }
}
