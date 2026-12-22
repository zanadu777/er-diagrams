use super::*;
use crate::diagram::models::DatabaseSource;
pub use super::query_session::QueryResult;
#[cfg(feature = "test-support")]
pub use super::query_session::{ResultBudget, ResultSet, SessionEvent};
use super::query_session::ConnectionState;
use std::{collections::BTreeMap, sync::mpsc, time::{Duration, Instant}};

#[cfg(feature = "test-support")]
pub use crate::dbms::query::{MAX_CELL_BYTES, MAX_COLUMNS, MAX_RESULT_BYTES, MAX_ROWS, MAX_SETS};

pub const MAX_CROSS_DATABASE_SCHEMAS: usize = 16;
pub const SCHEMA_LOOKUP_DELAY: Duration = Duration::from_millis(800);

pub fn script_file_name(title: &str) -> String {
    let name: String = title.chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')') { c } else { '_' })
        .collect();
    format!("{}.sql", name.trim())
}

#[derive(Default)]
pub struct QueryState {
    pub tabs: Vec<QueryTab>,
    pub next_id: u64,
}

pub struct QueryTab {
    pub id: u64,
    pub source: Option<DatabaseSource>,
    pub title: Option<String>,
    pub dbms: Option<crate::diagram::models::Dbms>,
    pub model: Option<usize>,
    pub sql: String,
    pub editor: super::query_editor::State,
    pub session: super::query_session::QuerySession,
    pub reconnect_pending: bool,
    pub messages: bool,
    pub zoom_percent: u32,
    pub output_height: f32,
    pub history: HistoryWindow,
    pub fallback_schema: Option<crate::diagram::models::Schema>,
    pub schema_receiver: Option<mpsc::Receiver<Result<crate::diagram::models::Schema, String>>>,
    pub schema_requested: bool,
    pub schema_error: Option<String>,
    pub cross_schemas: BTreeMap<String, CrossSchema>,
    pub cross_receiver: Option<(String, mpsc::Receiver<Result<(String, crate::diagram::models::Schema), String>>)>,
    pub schema_sql: String,
    pub schema_sql_changed: Instant,
}

pub enum CrossSchema {
    Loaded(String, crate::diagram::models::Schema),
    Failed(String),
}

impl QueryTab {
    pub fn close_warning(&self) -> Option<String> {
        let mut warnings = Vec::new();
        if !self.sql.is_empty() {
            warnings.push("Its SQL text will be lost.");
        }
        match self.session.transaction_state() {
            super::query_session::TransactionState::Open => warnings.push("The open transaction will be rolled back when the connection closes."),
            super::query_session::TransactionState::Unknown => warnings.push("The transaction state is unknown; closing the connection will roll back any open transaction."),
            super::query_session::TransactionState::None => {}
        }
        if warnings.is_empty() {
            None
        } else {
            Some(format!("Close this query? {}", warnings.join(" ")))
        }
    }

    pub fn poll_schema(&mut self) {
        let Some(receiver) = &self.schema_receiver else { return; };
        match receiver.try_recv() {
            Ok(result) => {
                self.schema_receiver = None;
                match result {
                    Ok(schema) => { self.fallback_schema = Some(schema); self.schema_error = None; }
                    Err(error) => self.schema_error = Some(error),
                }

            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.schema_receiver = None;
                self.schema_error = Some("Schema loading worker stopped unexpectedly.".into());
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    pub fn poll_cross_schema(&mut self) {
        let Some((name, receiver)) = &self.cross_receiver else { return; };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Disconnected) => Err("Schema loading worker stopped unexpectedly.".into()),
            Err(mpsc::TryRecvError::Empty) => return,
        };
        let name = name.clone();
        self.cross_receiver = None;
        self.cross_schemas.insert(name, match result {
            Ok((canonical, schema)) => CrossSchema::Loaded(canonical, schema),
            Err(error) => CrossSchema::Failed(error),
        });
    }
}

#[derive(Default)]
pub struct HistoryWindow {
    pub open: bool,
    pub search: String,
    pub page: usize,
    pub entries: Vec<super::query_history::Entry>,
    pub selected: Option<i64>,
    pub more: bool,
    pub reload: bool,
    pub error: Option<String>,
}

impl HistoryWindow {
    pub fn show(&mut self, ctx: &egui::Context, id: u64, settings: Result<&std::path::Path, String>, source: &DatabaseSource) -> Option<String> {
        if !self.open {
            return None;
        }
        if self.reload {
            self.reload = false;
            match settings.and_then(|path| super::query_history::search(path, source, &self.search, self.page)) {
                Ok((entries, more)) => {
                    self.entries = entries;
                    self.more = more;
                    self.selected = None;
                    self.error = None;
                }
                Err(error) => {
                    self.entries.clear();
                    self.selected = None;
                    self.more = false;
                    self.error = Some(error);
                }
            }
        }
        let mut open = true;
        let mut chosen = None;
        egui::Window::new("Query history")
            .id(egui::Id::unique(("query_history", id)))
            .open(&mut open)
            .default_size([700.0, 500.0])
            .show(ctx, |ui| {
                if let Some(endpoint) = source.endpoint() {
                    ui.label(format!("{endpoint} — timestamps in UTC"));
                }
                ui.horizontal(|ui| {
                    ui.label("Search SQL:");
                    if ui.text_edit_singleline(&mut self.search).changed() {
                        self.page = 0;
                        self.reload = true;
                        self.selected = None;
                    }
                    if ui.button("Refresh").clicked() {
                        self.reload = true;
                        self.selected = None;
                    }
                });
                if let Some(error) = &self.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                } else if self.entries.is_empty() && !self.reload {
                    ui.label("No matching queries for this database.");
                }
                egui::ScrollArea::vertical().id_salt(("query_history_list", id)).max_height(200.0).show(ui, |ui| {
                    for entry in &self.entries {
                        let first_line = entry.sql.lines().next().unwrap_or("");
                        let preview: String = first_line.chars().take(100).collect();
                        let suffix = if first_line.chars().count() > 100 || entry.sql.contains('\n') { "…" } else { "" };
                        let label = format!("{}  |  {}{}  ({} runs)", entry.last_run, preview, suffix, entry.run_count);
                        if ui.add_enabled(!self.reload, egui::Button::selectable(self.selected == Some(entry.id), label)).clicked() {
                            self.selected = Some(entry.id);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.add_enabled(self.page > 0, egui::Button::new("Previous")).clicked() {
                        self.page -= 1;
                        self.reload = true;
                        self.selected = None;
                    }
                    ui.label(format!("Page {}", self.page + 1));
                    if ui.add_enabled(self.more, egui::Button::new("Next")).clicked() {
                        self.page += 1;
                        self.reload = true;
                        self.selected = None;
                    }
                });
                if let Some(entry) = self.entries.iter().find(|entry| Some(entry.id) == self.selected) {
                    ui.label(format!("First run: {} UTC   Latest: {} UTC   Runs: {}", entry.first_run, entry.last_run, entry.run_count));
                    egui::ScrollArea::both().id_salt(("query_history_preview", id)).max_height(150.0).show(ui, |ui| {
                        ui.monospace(&entry.sql);
                    });
                    if ui.button("Open in new query tab").clicked() {
                        chosen = Some(entry.sql.clone());
                    }
                }
            });
        self.open = open && chosen.is_none();
        if self.reload { ctx.request_repaint(); }
        chosen
    }
}


impl QueryState {
    pub fn open_for_model(&mut self, source: DatabaseSource, model: usize) -> u64 {
        self.open_inner(source, Some(model))
    }

    pub fn open_inner(&mut self, source: DatabaseSource, model: Option<usize>) -> u64 {
        self.open_tab(Some(source), model)
    }

    pub fn open_tab(&mut self, source: Option<DatabaseSource>, model: Option<usize>) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.tabs.push(QueryTab {
            id,
            source,
            title: None,
            dbms: None,
            model,
            sql: String::new(),
            editor: super::query_editor::State::default(),
            session: Default::default(),
            reconnect_pending: false,
            messages: false,
            zoom_percent: 100,
            output_height: crate::storage::default_output_height(),
            history: HistoryWindow::default(),
            fallback_schema: None,
            schema_receiver: None,
            schema_requested: false,
            schema_error: None,
            cross_schemas: BTreeMap::new(),
            cross_receiver: None,
            schema_sql: String::new(),
            schema_sql_changed: Instant::now(),
        });
        id
    }

    pub fn tabs(&self) -> impl Iterator<Item = (u64, String)> + '_ {
        self.tabs
            .iter()
            .map(|tab| (tab.id, tab.title.clone().unwrap_or_else(|| format!("Query {}", tab.id))))
    }

    pub fn open_creation_text(&mut self, model: usize, title: String, sql: String, dbms: crate::diagram::models::Dbms, source: Option<DatabaseSource>, schema: crate::diagram::models::Schema) -> u64 {
        let id = self.open_tab(source, Some(model));
        let tab = self.tabs.last_mut().expect("query was just opened");
        tab.title = Some(title);
        tab.sql = sql;
        tab.dbms = Some(dbms);
        tab.fallback_schema = Some(schema);
        tab.schema_requested = true;
        id
    }

    pub fn clear(&mut self) {
        self.tabs.clear();
    }

    pub fn is_running(&self) -> bool {
        self.tabs.iter().any(|tab| tab.session.connection_state() == ConnectionState::Executing)
    }

    pub fn has_work(&self) -> bool {
        self.tabs
            .iter()
            .any(|tab| !tab.sql.is_empty() || tab.session.connection_state() != ConnectionState::Disconnected)
    }

    pub fn replacement_warning(&self, preserve_session: bool) -> Option<String> {
        let unsaved_sql = self.tabs.iter().any(|tab| {
            !tab.sql.is_empty() && (!preserve_session || tab.model.is_none())
        });
        let mut warnings = Vec::new();
        if unsaved_sql {
            warnings.push("Unsaved query text will be lost.");
        }
        if self.tabs.iter().any(|tab| tab.session.transaction_state() == super::query_session::TransactionState::Open) {
            warnings.push("Open transactions will be rolled back.");
        }
        if self.tabs.iter().any(|tab| tab.session.transaction_state() == super::query_session::TransactionState::Unknown) {
            warnings.push("Transaction state is unknown; any open transactions will be rolled back.");
        }
        (!warnings.is_empty()).then(|| warnings.join(" "))
    }

    pub fn exit_warning(&self) -> Option<String> {
        let mut warnings = Vec::new();
        if self.is_running() {
            warnings.push("SQL is still running. Closing the app does not guarantee it will be cancelled.");
        }
        if self.tabs.iter().any(|tab| tab.session.connection_state() != ConnectionState::Executing && tab.session.transaction_state() == super::query_session::TransactionState::Open) {
            warnings.push("A query session has an open transaction. It will be rolled back when its connection closes.");
        }
        if self.tabs.iter().any(|tab| tab.session.connection_state() != ConnectionState::Executing && tab.session.transaction_state() == super::query_session::TransactionState::Unknown) {
            warnings.push("A query session's transaction state is unknown. Any open transaction will be rolled back when its connection closes.");
        }
        if warnings.is_empty() {
            None
        } else {
            Some(format!("{}\n\nExit?", warnings.join("\n\n")))
        }
    }

    pub fn poll(&mut self) -> Vec<(Option<DatabaseSource>, String)> {
        let mut errors = Vec::new();
        for tab in &mut self.tabs {
            if tab.session.poll() {
                if let Some(result) = &tab.session.result {
                    tab.messages = result.failed || result.transaction_check_error.is_some() || result.sets.is_empty();
                    if result.failed || result.transaction_check_error.is_some() {
                        errors.push((tab.source.clone(), result.message.clone()));
                    }
                }
            }
        }
        errors
    }
}


impl Editor {
    pub fn poll_queries(&mut self) {
        for (source, error) in self.queries.poll() {
            if let Some(source) = source.as_ref().filter(|source|
                source.dbms() == crate::diagram::models::Dbms::Access
                    && super::import::requires_access_password(&error)
            ).cloned() {
                self.request_access_password_for_query(source);
            }
            let result = self.settings_path.as_ref().map_err(Clone::clone)
                .and_then(|settings| crate::error_log::append(settings, "query-session",
                    &source.as_ref().map(super::explorer::source_label).unwrap_or_default(), &error));
            if let Err(reason) = result {
                self.error = Some(format!("{error}\nCould not write error log: {reason}"));
            }
        }
    }

    /// Query backend of the source's database system, injected through the registry.
    pub fn query_backend(&self, source: &DatabaseSource, profile: Option<crate::vault::Profile>)
        -> Result<Box<dyn super::query_backend::QueryBackend>, String> {
        self.registry.get(source.dbms()).query_backend(source, profile)
            .ok_or_else(|| format!("{} databases cannot be queried.", source.dbms().label()))
    }

    /// Connection profile for a server source or an Access file opened this session.
    pub fn source_connection(&mut self, source: &DatabaseSource) -> Result<Option<crate::vault::Profile>, String> {
        if source.server_address().is_some() {
            self.explorer_connection(source).map(Some)
        } else if source.dbms() == crate::diagram::models::Dbms::Access {
            Ok(source.file_path().and_then(|path| self.access_profiles.get(path)).cloned())
        } else {
            Ok(None)
        }
    }

    pub fn load_query_schema(&mut self, index: usize, ctx: &egui::Context) {
        let Some(source) = self.queries.tabs[index].source.clone() else { return };
        let tab = &mut self.queries.tabs[index];
        tab.schema_requested = true;
        tab.schema_error = None;
        let profile = match self.source_connection(&source) {
            Ok(profile) => profile,
            Err(error) => {
                self.queries.tabs[index].schema_error = Some(error);
                return;
            }
        };
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        let settings = self.settings_path.clone();
        let registry = self.registry.clone();
        std::thread::spawn(move || {
            let mut result = registry.read_source(&source, profile.as_ref())
                .and_then(|preview| { preview.require_complete()?; super::explorer::physical_schema(&preview) });
            if let Err(error) = &result {
                let target = match &profile {
                    Some(profile) => format!("{} / {}", profile.host, profile.database),
                    None => super::query_history::identity(&source).map(|(_, _, path)| path.to_owned()).unwrap_or_default(),
                };
                result = Err(super::error_logging::record(&settings, "query-schema", &target, error));
            }
            let _ = sender.send(result);
            ctx.request_repaint();
        });
        self.queries.tabs[index].schema_receiver = Some(receiver);
    }

    pub fn update_cross_schemas(&mut self, index: usize, ctx: &egui::Context) {
        let tab = &mut self.queries.tabs[index];
        tab.poll_cross_schema();
        if tab.schema_sql != tab.sql {
            tab.schema_sql.clone_from(&tab.sql);
            tab.schema_sql_changed = Instant::now();
        }
        tab.editor.update_references(&tab.sql);
        let refs = &tab.editor.referenced_databases;
        let Some(source) = &tab.source else { return };
        let system = self.registry.get(source.dbms());
        if !system.capabilities().cross_database_queries { return; }
        let Some(database) = source.database_name() else { return };
        if tab.cross_schemas.len() >= MAX_CROSS_DATABASE_SCHEMAS {
            tab.cross_schemas.retain(|name, _| refs.contains(name));
        }
        let missing = refs.iter().find(|name| *name != database && !tab.cross_schemas.contains_key(*name)).cloned();
        if tab.cross_receiver.is_some() || missing.is_none() { return; }
        let elapsed = tab.schema_sql_changed.elapsed();
        if elapsed < SCHEMA_LOOKUP_DELAY {
            ctx.request_repaint_after(SCHEMA_LOOKUP_DELAY - elapsed);
            return;
        }
        let name = missing.unwrap();
        if tab.cross_schemas.len() >= MAX_CROSS_DATABASE_SCHEMAS {
            return;
        }
        let Some(source) = tab.source.clone() else { return };
        let profile = match self.explorer_connection(&source) {
            Ok(profile) => profile,
            Err(error) => {
                self.queries.tabs[index].cross_schemas.insert(name, CrossSchema::Failed(error));
                ctx.request_repaint();
                return;
            }
        };
        let (sender, receiver) = mpsc::channel();
        let requested = name.clone();
        let ctx = ctx.clone();
        let settings = self.settings_path.clone();
        let system = self.registry.shared(source.dbms()).clone();
        std::thread::spawn(move || {
            let mut result = system.import_other_database(&profile, &requested)
                .and_then(|(name, preview)| super::explorer::physical_schema(&preview).map(|schema| (name, schema)));
            if let Err(error) = &result {
                result = Err(super::error_logging::record(&settings, "cross-database-schema",
                    &format!("{} / {requested}", profile.host), error));
            }
            let _ = sender.send(result);
            ctx.request_repaint();
        });
        self.queries.tabs[index].cross_receiver = Some((name, receiver));
    }

    pub fn close_query(&mut self, id: u64) {
        self.close_query_with_confirmation(id, |warning| {
            rfd::MessageDialog::new()
                .set_title("Close query")
                .set_description(warning)
                .set_buttons(rfd::MessageButtons::YesNo)
                .show() == rfd::MessageDialogResult::Yes
        });
    }

    pub fn close_query_with_confirmation(&mut self, id: u64, confirm: impl FnOnce(&str) -> bool) {
        let Some(index) = self.queries.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        let tab = &self.queries.tabs[index];
        if tab.session.connection_state() == ConnectionState::Executing {
            self.error =
                Some("Wait for the running query to finish before closing its tab.".into());
            return;
        }
        if tab.close_warning().is_some_and(|warning| !confirm(&warning)) {
            return;
        }
        self.queries.tabs.remove(index);
        if self.active_tab == DesignTab::Query(id) {
            self.select_open_tab();
        }
    }

    pub fn save_query_as(&mut self, id: u64) {
        let Some(tab) = self.queries.tabs.iter().find(|tab| tab.id == id) else { return };
        let title = tab.title.clone().unwrap_or_else(|| format!("Query {id}"));
        if let Some(path) = rfd::FileDialog::new().add_filter("SQL script", &["sql"])
            .set_file_name(script_file_name(&title)).save_file()
        {
            if let Err(reason) = std::fs::write(&path, &tab.sql) {
                self.error = Some(format!("Could not save {}: {reason}", path.display()));
            }
        }
    }

    pub fn show_script_query(&mut self, root: &mut egui::Ui, index: usize) {
        let tab = &mut self.queries.tabs[index];
        egui::CentralPanel::default().show(root, |ui| {
            egui::Panel::bottom(("script_status", tab.id)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt(("script_zoom", tab.id))
                        .selected_text(format!("{} %", tab.zoom_percent))
                        .width(65.0)
                        .show_ui(ui, |ui| {
                            for zoom in [50, 75, 100, 125, 150, 200] {
                                ui.selectable_value(&mut tab.zoom_percent, zoom, format!("{zoom} %"));
                            }
                        });
                    if let Some(error) = &tab.editor.analysis_error {
                        ui.colored_label(ui.visuals().error_fg_color, "SQL analysis failed").on_hover_text(error);
                    } else if let Some(error) = tab.editor.syntax.first() {
                        ui.colored_label(ui.visuals().error_fg_color, "Syntax issue").on_hover_text(&error.message);
                    } else {
                        ui.label("No issues found");
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        super::query_editor_backend::picker(ui, &mut tab.sql, &mut tab.editor);
                    });
                });
            });
            let height = ui.available_height().max(0.0);
            super::query_editor::show(ui, tab.id, &mut tab.sql, &mut tab.editor, height,
                tab.fallback_schema.as_ref(), "", &[], self.wrap_completion_names, tab.zoom_percent);
            tab.editor.execute_requested = false;
        });
    }

    pub fn show_query(&mut self, root: &mut egui::Ui, id: u64) {
        let Some(index) = self.queries.tabs.iter().position(|tab| tab.id == id) else {
            self.select_open_tab();
            return;
        };
        let dbms = {
            let tab = &self.queries.tabs[index];
            tab.source.as_ref().map(DatabaseSource::dbms).or(tab.dbms).unwrap_or_default()
        };
        if self.queries.tabs[index].editor.dialect.is_none() {
            let dialect: std::sync::Arc<dyn crate::dbms::Dialect> = self.registry.shared(dbms).clone();
            self.queries.tabs[index].editor.dialect = Some(dialect);
        }
        let Some(source) = self.queries.tabs[index].source.clone() else {
            self.show_script_query(root, index);
            return;
        };
        let mut execute = false;
        let source_attached = {
            let tab = &self.queries.tabs[index];
            tab.model.and_then(|model| self.diagram.models.get(model))
                .is_some_and(|entry| entry.has_source(&source))
        };
        self.queries.tabs[index].poll_schema();
        if !source_attached && !self.queries.tabs[index].schema_requested {
            self.load_query_schema(index, root.ctx());
        }
        self.update_cross_schemas(index, root.ctx());
        let tab = &self.queries.tabs[index];
        let explorer_schema = tab.model.and_then(|model| {
            self.diagram.models.get(model)
                .filter(|entry| entry.has_source(&source))
                .and_then(|_| self.explorer.schema_for_source(model, &source))
        });
        let mut retry_schema = false;
        let mut retry_cross = false;
        egui::CentralPanel::default().show(root, |ui| {
            let tab = &mut self.queries.tabs[index];
            let schema = explorer_schema.or(tab.fallback_schema.as_ref());
            ui.horizontal(|ui| {
                super::query_editor_backend::picker(ui, &mut tab.sql, &mut tab.editor);
                if ui.add_enabled(tab.session.connection_state() != ConnectionState::Executing, egui::Button::new("Execute (F5)")).clicked() { execute = true; }
                if ui.button("Query history...").clicked() {
                    tab.history.open = true;
                    tab.history.reload = true;
                }
                if tab.session.connection_state() == ConnectionState::Executing { ui.spinner(); ui.label("Executing..."); }
                else if tab.session.connection_state() == ConnectionState::Connecting { ui.spinner(); ui.label("Connecting..."); }
                if let Some(endpoint) = source.endpoint() {
                    let label = ui.label(endpoint);
                    if self.registry.get(source.dbms()).capabilities().cross_database_queries {
                        label.on_hover_text("Casing suggestions also load referenced databases accessible to this connection.");
                    }
                }

            });
            let referenced = &tab.editor.referenced_databases;
            ui.small(match tab.editor.dialect().query_tab_note() {
                Some(note) => format!("SQL runs with the connection's permissions. {note}"),
                None => "SQL runs with the connection's permissions.".into(),
            });
            if schema.is_none() {
                if source_attached {
                    ui.small("Schema unavailable. Use Refresh / Connect in Model Explorer to load names for completion and casing suggestions.");
                } else if let Some(error) = &tab.schema_error {
                    ui.horizontal(|ui| {
                        ui.colored_label(ui.visuals().error_fg_color, format!("Schema unavailable: {error}"));
                        if ui.button("Retry schema").clicked() { retry_schema = true; }
                    });
                } else {
                    ui.small("Loading database schema for completion and casing suggestions...");
                }
                for name in referenced {
                    if let Some(CrossSchema::Failed(error)) = tab.cross_schemas.get(name) {
                        ui.horizontal(|ui| {
                            ui.colored_label(ui.visuals().error_fg_color, format!("Schema for {name} unavailable: {error}"));
                            if ui.button("Retry").clicked() { retry_cross = true; }
                        });
                    }
                }
                if let Some((name, _)) = &tab.cross_receiver {
                    ui.small(format!("Loading schema for {name}..."));
                } else if tab.cross_schemas.len() >= MAX_CROSS_DATABASE_SCHEMAS
                    && referenced.iter().any(|name| {
                        !tab.cross_schemas.contains_key(name)
                            && source.database_name() != Some(name.as_str())
                    })
                {
                    ui.colored_label(ui.visuals().error_fg_color, "Cross-database schema cache limit reached.");
                }
            }
            let output = egui::Panel::bottom(("query_output", id))
                .default_size(tab.output_height)
                .min_size(100.0)
                .max_size((ui.available_height() - 100.0).max(100.0))
                .resizable(true)
                .show(ui, |ui| {
                    ui.set_min_height(ui.available_height());
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt(("query_zoom", id))
                            .selected_text(format!("{} %", tab.zoom_percent))
                            .width(65.0)
                            .show_ui(ui, |ui| {
                                for zoom in [50, 75, 100, 125, 150, 200] {
                                    ui.selectable_value(&mut tab.zoom_percent, zoom, format!("{zoom} %"));
                                }
                            });
                        let status = match tab.session.connection_state() {
                            ConnectionState::Executing => "Executing...",
                            ConnectionState::Connecting => "Connecting...",
                            _ => "Ready",
                        };
                        ui.label(status);
                        if let Some(error) = &tab.editor.analysis_error {
                            ui.colored_label(ui.visuals().error_fg_color, "SQL analysis failed").on_hover_text(error);
                        } else if tab.editor.analysis_worker.is_some() {
                            ui.label("Checking SQL...");
                        } else if let Some(error) = tab.editor.syntax.first() {
                            ui.colored_label(ui.visuals().error_fg_color, "Syntax issue")
                                .on_hover_text(&error.message);
                        } else {
                            ui.label("No syntax issues found (local check)")
                                .on_hover_text(format!("{} syntax checking is partial. Database objects and permissions are not checked.", source.dbms().label()));
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut tab.messages, false, "Results");
                        ui.selectable_value(&mut tab.messages, true, "Messages");
                    });
                    ui.separator();
                    if let Some(result) = &tab.session.result {
                        if tab.messages {
                            egui::ScrollArea::both().id_salt(("query_messages", id)).show(ui, |ui| {
                                ui.add(egui::Label::new(egui::RichText::new(&result.message).monospace()).selectable(true));
                            });
                        } else {
                            if result.truncated {
                                ui.label("Results limited: up to 10,000 rows, 100 result sets, 512 columns per set and 8 MiB displayed.");
                            }
                            super::query_results::show(ui, id, &result.sets);
                        }

                    }
                });
            tab.output_height = output.response.rect.height();
            let height = ui.available_height().max(0.0);
            let database = source.database_name().unwrap_or_default();
            let other_schemas: Vec<_> = tab.cross_schemas.iter().filter_map(|(requested, result)| {
                match result {
                    CrossSchema::Loaded(canonical, schema) => Some((requested.as_str(), canonical.as_str(), schema)),
                    CrossSchema::Failed(_) => None,
                }
            }).collect();
            super::query_editor::show(ui, id, &mut tab.sql, &mut tab.editor, height, schema, database, &other_schemas, self.wrap_completion_names, tab.zoom_percent);
        });
        if retry_schema {
            self.load_query_schema(index, root.ctx());
        }
        if retry_cross {
            self.queries.tabs[index].cross_schemas.retain(|_, value| !matches!(value, CrossSchema::Failed(_)));
            root.ctx().request_repaint();
        }
        let settings = self.settings_path.as_ref().map(|path| path.as_path()).map_err(Clone::clone);
        let tab = &mut self.queries.tabs[index];
        if let Some(sql) = tab.history.show(root.ctx(), id, settings, &source) {
            let model = tab.model;
            let new_id = self.queries.open_inner(source.clone(), model);
            self.queries.tabs.last_mut().expect("query was just opened").sql = sql;
            self.active_tab = DesignTab::Query(new_id);
        }
        if root.ctx().input(|i| i.key_pressed(egui::Key::F5)) {
            execute = true;
        }
        execute |= std::mem::take(&mut self.queries.tabs[index].editor.execute_requested);
        if execute {
            let tab = &mut self.queries.tabs[index];
            if let Err(error) = super::query_editor_backend::synchronize(&mut tab.sql, &mut tab.editor) {
                self.error = Some(format!("Query was not executed: {error}"));
                return;
            }
            let tab = &self.queries.tabs[index];
            if tab.session.connection_state() == ConnectionState::Executing {
                return;
            }
            if tab.sql.trim().is_empty() {
                self.error = Some("Enter a SQL query to execute.".into());
                return;
            }
            let saved = self.settings_path.as_ref().map_err(Clone::clone)
                .and_then(|path| super::query_history::record(path, &source, &tab.sql));
            if let Err(error) = saved {
                self.error = Some(format!("Query was not executed because it could not be saved to query history: {error}"));
                return;
            }
            let profile = if tab.session.connection_state() == ConnectionState::Disconnected {
                match self.source_connection(&source) {
                    Ok(profile) => Some(profile),
                    Err(error) => {
                        self.error = Some(error);
                        return;
                    }
                }
            } else {
                None
            };
            if let Some(model) = self.queries.tabs[index].model {
                if self.diagram.models.get(model).is_some_and(|entry| entry.has_source(&source))
                    && self.explorer.schema_for_source(model, &source).is_none() {
                    self.explorer.queue_refresh(model, source.clone());
                }
                root.ctx().request_repaint();
            }
            if let Some(profile) = profile {
                let started = self.query_backend(&source, profile)
                    .and_then(|backend| self.queries.tabs[index].session.start(backend, root.ctx().clone()));
                if let Err(error) = started {
                    self.error = Some(error);
                    return;
                }
            }
            let tab = &mut self.queries.tabs[index];
            if let Err(error) = tab.session.execute(tab.sql.clone()) {
                self.error = Some(error);
            }
        }
    }
}
