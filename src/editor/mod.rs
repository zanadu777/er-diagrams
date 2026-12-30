pub mod auto_layout;
pub mod canvas;
pub mod clipboard;
mod command_strip;
pub mod columnar;
pub mod connection_file;
pub mod cursor;
pub mod deletion;
pub mod explorer;
mod explorer_servers;
pub mod explorer_folders;
pub mod history;
pub mod graph_cache;
pub mod import;
pub mod import_preview_cache;
mod error_logging;
pub mod inspector;
pub mod keys;
pub mod layout;
pub mod logical_grid;
mod logical_update;
pub mod notation;
pub mod persistence;
pub mod physical;
mod physical_update;
pub mod query;
pub mod query_backend;
pub mod query_session;
pub mod query_completion;
pub mod query_editor;
pub mod query_editor_backend;
#[cfg(windows)]
pub mod query_editor_scintilla;
#[cfg(windows)]
pub mod query_completion_worker;
pub mod query_action_cache;
pub mod query_analysis_worker;
pub mod query_history;
pub mod query_restore;
pub mod query_results;
pub mod query_result_layout;
pub mod query_syntax;
pub mod routing;
pub mod selection;
pub mod server;
pub mod tabs;
pub mod table_details;
pub mod table_type_cache;
pub mod view_diagram;
pub mod view_designer_ui;
pub mod view_sql_joins;
pub mod window;
pub mod zoom;


use crate::diagram::{Column, DEFAULT_HEADER_COLOR, Diagram, Relationship, Table};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use inspector::inspector_content_width;
use std::{collections::{HashMap, HashSet}, path::PathBuf};

pub const CANVAS_SIZE: Vec2 = Vec2::new(2200.0, 1600.0);
pub const TABLE_WIDTH: f32 = 220.0;
pub const HEADER_HEIGHT: f32 = 28.0;
pub const ROW_HEIGHT: f32 = 22.0;
pub const KEY_DIVIDER_HEIGHT: f32 = 8.0;
pub const HEADER_PALETTE: [(&str, [u8; 3]); 8] = [
    ("Blue", DEFAULT_HEADER_COLOR),
    ("Lavender", [220, 214, 242]),
    ("Yellow", [250, 243, 177]),
    ("Green", [207, 240, 198]),
    ("Cyan", [197, 237, 238]),
    ("Pink", [246, 210, 220]),
    ("Orange", [250, 220, 187]),
    ("Gray", [230, 230, 230]),
];

fn header_color_button(ui: &mut egui::Ui, color: [u8; 3], active: bool, enabled: bool) -> egui::Response {
    ui.scope(|ui| {
        // Button strokes contribute to egui's layout, so reserve the selected stroke's space.
        if !active {
            ui.spacing_mut().button_padding += Vec2::splat(1.0);
        }
        let fill = Color32::from_rgb(color[0], color[1], color[2]);
        ui.add_enabled(enabled, egui::Button::new("")
            .fill(fill)
            .stroke(Stroke::new(if active { 2.0 } else { 1.0 }, Color32::from_gray(100)))
            .min_size(Vec2::new(22.0, 20.0)))
    }).inner
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    ColumnSelect,
    Link,
    Hand,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesignTab {
    None,
    Logical,
    Columnar,
    Grid,
    Physical(usize, usize),
    PhysicalColumnar(usize, usize),
    ViewDiagram(u64),
    Query(u64),
}

impl DesignTab {
    pub fn physical(self) -> Option<(usize, usize, bool)> {
        match self {
            DesignTab::Physical(model, physical) => Some((model, physical, false)),
            DesignTab::PhysicalColumnar(model, physical) => Some((model, physical, true)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AccessPasswordPurpose {
    Import,
    Query,
}

pub(super) struct AccessPasswordPrompt {
    pub(super) source: crate::diagram::models::DatabaseSource,
    pub(super) password: zeroize::Zeroizing<String>,
    pub(super) purpose: AccessPasswordPurpose,
}

pub struct Editor {
    /// Database systems injected at startup; children share their parent's registry.
    pub registry: std::sync::Arc<crate::dbms::Registry>,
    pub diagram: Diagram,
    pub saved_diagram: Diagram,
    pub selected: Option<u64>,
    pub selected_tables: HashSet<u64>,
    pub selected_column: Option<(u64, u64)>,
    pub selected_columns: HashSet<(u64, u64)>,
    pub column_selection_anchor: Option<(u64, u64)>,
    pub column_drag: Option<(u64, u64)>,
    pub clipboard_history: std::sync::Arc<std::sync::Mutex<crate::storage::ClipboardHistory>>,
    pub clipboard_tab_open: bool,
    pub canvas_paste_completed: bool,
    pub canvas_table_update_completed: bool,
    canvas_update_logical: Option<logical_update::Scope>,
    pub selected_relationship: Option<u64>,
    pub selection_start: Option<Pos2>,
    pub inspector_auto_width: bool,
    pub path: Option<PathBuf>,
    pub pending_diagram_action: Option<persistence::PendingDiagramAction>,
    pub pending_save_focus: bool,
    pub discard_close_requested: bool,
    pub error: Option<String>,
    pub logged_error: Option<String>,
    pub relationship_source: Option<u64>,
    pub relationship_target_table: Option<u64>,
    pub relationship_target_column: Option<u64>,
    pub settings_path: Result<PathBuf, String>,
    pub key_style: crate::storage::KeyStyle,
    pub index_folder_placement: crate::storage::IndexFolderPlacement,
    pub wrap_completion_names: bool,
    pub identifier_quoting: crate::ddl::identifier_quoting::IdentifierQuoting,
    pub dbms_type_mappings: crate::physical_generation::TypeMappings,
    pub physical_model_mapping_preset: crate::storage::TypeMappingPreset,
    pub physical_model_use_size: bool,
    pub type_mapping_profiles: crate::storage::TypeMappingProfiles,
    pub dbms_creation_options: HashMap<crate::diagram::models::Dbms, crate::dbms::DatabaseCreationOptions>,
    pub restore_connections: bool,
    pub restore_pending: bool,
    pub workspace_save_attempt: Option<persistence::WorkspaceState>,
    pub workspace_pending: Option<(persistence::WorkspaceState, f64)>,
    pub tool: Tool,
    pub link_source: Option<u64>,
    pub hand_dragging: bool,
    pub pending_delete: Option<HashSet<u64>>,
    pub pending_delete_logical_model: Option<usize>,
    pub window_checked: bool,
    pub active_tab: DesignTab,
    pub open_design_tabs: [bool; 3],
    pub pinned_tabs: Vec<DesignTab>,
    pub columnar_drag_remainder: f32,
    pub import_preview: Option<crate::import::csv::InferredTable>,
    pub import_is_json: bool,
    pub database_preview: Option<crate::import::ImportPreview>,
    pub database_preview_is_server: bool,
    pub(super) access_password_prompt: Option<AccessPasswordPrompt>,
    pub(super) access_profiles: HashMap<PathBuf, crate::vault::Profile>,
    pub server: server::ServerState,
    pub route_cache: routing::RouteCache,
    pub columnar_route_cache: routing::RouteCache,
    pub zoom: zoom::ZoomState,
    pub history: history::History,
    pub explorer: explorer::Explorer,
    pub logical_grid: Option<logical_grid::LogicalGrid>,
    pub queries: query::QueryState,
    pub physical_editors: std::collections::BTreeMap<(usize, usize), Box<Editor>>,
    pub physical_columnar_editors: std::collections::BTreeMap<(usize, usize), Box<Editor>>,
    pub view_diagrams: std::collections::BTreeMap<u64, view_diagram::ViewDiagram>,
    pub native_types: bool,
    pub physical_dbms: Option<crate::diagram::models::Dbms>,
    pub physical_logical_tables: Vec<Table>,
    pub physical_logical_table_sources: std::collections::BTreeMap<u64, u64>,
    pub sql_join_ids: HashSet<u64>,
    pub relationship_display: view_diagram::RelationshipDisplay,
}

impl Default for Editor {
    fn default() -> Self {
        Self::startup(std::sync::Arc::new(crate::dbms::Registry::builtin()))
    }
}

impl Editor {
    /// The application editor with the default settings location and injected database systems.
    pub fn startup(registry: std::sync::Arc<crate::dbms::Registry>) -> Self {
        let settings_path = directories::ProjectDirs::from("", "", "er-diagrams")
            .map(|dirs| dirs.config_dir().join("settings.json"))
            .ok_or_else(|| "Could not determine the application settings directory.".to_owned());
        let initialized = settings_path.as_ref().map_err(Clone::clone)
            .and_then(|settings| crate::error_log::clear(settings));
        let mut editor = Self::with_registry(settings_path, registry, true);
        if let Err(error) = initialized {
            editor.error = Some(format!("Could not initialize error log: {error}"));
        }
        editor
    }
}

#[cfg(feature = "test-support")]
impl Editor {
    /// Test constructor with the built-in database systems.
    pub fn new(settings_path: Result<PathBuf, String>) -> Self {
        Self::new_inner(settings_path, true)
    }

    pub fn new_inner(settings_path: Result<PathBuf, String>, restore: bool) -> Self {
        Self::with_registry(settings_path, std::sync::Arc::new(crate::dbms::Registry::builtin()), restore)
    }
}

impl Editor {
    pub fn with_registry(settings_path: Result<PathBuf, String>, registry: std::sync::Arc<crate::dbms::Registry>, restore: bool) -> Self {
        let mut editor = Self {
            registry,
            diagram: Diagram::new(),
            saved_diagram: Diagram::new(),
            selected: None,
            selected_tables: HashSet::new(),
            selected_column: None,
            selected_columns: HashSet::new(),
            column_selection_anchor: None,
            column_drag: None,
            clipboard_history: Default::default(),
            clipboard_tab_open: false,
            canvas_paste_completed: false,
            canvas_table_update_completed: false,
            canvas_update_logical: None,
            selected_relationship: None,
            selection_start: None,
            inspector_auto_width: true,
            path: None,
            pending_diagram_action: None,
            pending_save_focus: false,
            discard_close_requested: false,
            error: None,
            logged_error: None,
            relationship_source: None,
            relationship_target_table: None,
            relationship_target_column: None,
            settings_path,
            key_style: crate::storage::KeyStyle::default(),
            index_folder_placement: Default::default(),
            wrap_completion_names: false,
            identifier_quoting: Default::default(),
            dbms_type_mappings: Default::default(),
            physical_model_mapping_preset: Default::default(),
            physical_model_use_size: true,
            type_mapping_profiles: Default::default(),
            dbms_creation_options: Default::default(),
            restore_connections: false,
            restore_pending: false,
            workspace_save_attempt: None,
            workspace_pending: None,
            tool: Tool::Select,
            link_source: None,
            hand_dragging: false,
            pending_delete: None,
            pending_delete_logical_model: None,
            window_checked: false,
            active_tab: DesignTab::Logical,
            open_design_tabs: [true; 3],
            pinned_tabs: Vec::new(),
            columnar_drag_remainder: 0.0,
            import_preview: None,
            import_is_json: false,
            database_preview: None,
            database_preview_is_server: false,
            access_password_prompt: None,
            access_profiles: HashMap::new(),
            server: server::ServerState::default(),
            route_cache: routing::RouteCache::default(),
            columnar_route_cache: routing::RouteCache::default(),
            zoom: zoom::ZoomState::default(),
            history: history::History::default(),
            explorer: explorer::Explorer::default(),
            logical_grid: None,
            queries: query::QueryState::default(),
            physical_editors: Default::default(),
            physical_columnar_editors: Default::default(),
            view_diagrams: Default::default(),
            native_types: false,
            physical_dbms: None,
            physical_logical_tables: Vec::new(),
            physical_logical_table_sources: Default::default(),
            sql_join_ids: HashSet::new(),
            relationship_display: Default::default(),
        };
        if restore {
            if let Err(error) = editor.restore_last_diagram() {
                editor.error = Some(format!("Could not restore the last diagram: {error}"));
            }
        }
        editor.reset_history();
        editor
    }

    pub fn set_tool(&mut self, tool: Tool) {
        if self.tool != tool {
            self.tool = tool;
            self.link_source = None;
            self.selection_start = None;
            self.column_drag = None;
            self.hand_dragging = false;
        }
    }

    pub fn click_table(&mut self, table_id: u64) {
        self.clear_explorer_selection();
        if self.tool != Tool::Hand {
            self.clear_column_selection();
            self.selected_relationship = None;
        }
        match self.tool {
            Tool::Select | Tool::ColumnSelect => {
                self.selected = Some(table_id);
                self.selected_tables.clear();
                self.selected_tables.insert(table_id);
                self.relationship_source = None;
            }
            Tool::Link => {
                if let Some(primary_table) = self.link_source.take() {
                    if let Err(error) = self.diagram.link_tables(table_id, primary_table) {
                        self.error = Some(error);
                    }
                } else {
                    self.link_source = Some(table_id);
                    self.selected = Some(table_id);
                    self.selected_tables.clear();
                    self.selected_tables.insert(table_id);
                    self.relationship_source = None;
                }
            }
            Tool::Hand => {}
        }
    }

    pub fn clear_column_selection(&mut self) {
        self.selected_column = None;
        self.selected_columns.clear();
        self.column_selection_anchor = None;
    }

    pub fn is_column_selected(&self, table: u64, column: u64) -> bool {
        self.selected_column == Some((table, column)) || self.selected_columns.contains(&(table, column))
    }

    fn select_canvas_column(&mut self, table: u64, column: u64, modifiers: egui::Modifiers, preserve: bool) {
        if preserve && self.is_column_selected(table, column) {
            return;
        }
        if self.selected_column.is_none_or(|(id, _)| id != table) {
            self.clear_column_selection();
        }
        if let Some(current) = self.selected_column {
            self.selected_columns.insert(current);
        }
        let anchor = self.column_selection_anchor.filter(|(id, _)| *id == table)
            .or(self.selected_column);
        if modifiers.shift {
            if let Some((_, anchor)) = anchor {
                if let Some(table_data) = self.diagram.tables.iter().find(|item| item.id == table) {
                    let ordered: Vec<_> = canvas::ordered_columns(table_data).map(|item| item.id).collect();
                    if let (Some(a), Some(b)) = (
                        ordered.iter().position(|id| *id == anchor),
                        ordered.iter().position(|id| *id == column),
                    ) {
                        if !modifiers.command {
                            self.selected_columns.clear();
                        }
                        self.selected_columns.extend(ordered[a.min(b)..=a.max(b)].iter().map(|id| (table, *id)));
                        self.selected_column = Some((table, column));
                        self.column_selection_anchor = Some((table, anchor));
                        return;
                    }
                }
            }
        } else if modifiers.command {
            if !self.selected_columns.insert((table, column)) {
                self.selected_columns.remove(&(table, column));
                self.selected_column = self.diagram.tables.iter().find(|item| item.id == table)
                    .and_then(|item| canvas::ordered_columns(item)
                        .find(|item| self.selected_columns.contains(&(table, item.id))))
                    .map(|item| (table, item.id));
                self.column_selection_anchor = self.selected_column;
                return;
            }
            self.selected_column = Some((table, column));
            self.column_selection_anchor = Some((table, column));
            return;
        }
        self.selected_columns.clear();
        self.selected_columns.insert((table, column));
        self.selected_column = Some((table, column));
        self.column_selection_anchor = Some((table, column));
    }
}

impl eframe::App for Editor {
    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        if let Err(error) = self.save_workspace() {
            self.error = Some(format!("Could not save workspace: {error}"));
        }
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn ui(&mut self, root: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        let ctx = &ctx;
        self.handle_platform_clipboard_keys(ctx);
        #[cfg(windows)]
        if let Err(error) = query_editor_backend::set_host(frame, ctx) {
            self.error = Some(error);
        }
        for tab in &mut self.queries.tabs {
            if let Err(error) = query_editor_backend::synchronize(&mut tab.sql, &mut tab.editor) {
                tab.editor.error = Some(error);
            }
            if self.active_tab != DesignTab::Query(tab.id) {
                query_editor_backend::hide(&tab.editor);
            }
        }
        self.poll_queries();
        if self.restore_pending {
            self.restore_pending = false;
            self.reconnect_restored_queries(ctx);
        }
        if ctx.input(|input| input.viewport().close_requested()) {
            let warning = self.queries.exit_warning();
            let discard_diagram = std::mem::take(&mut self.discard_close_requested);
            if !discard_diagram && self.confirm_unsaved_diagram(persistence::PendingDiagramAction::Exit) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else if self.view_diagrams.values().any(|view| view.sql != view.saved_sql)
                && rfd::MessageDialog::new()
                    .set_title("Unsaved view SQL")
                    .set_description("View designer SQL has not been saved to its model. Exit and discard it?")
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show() != rfd::MessageDialogResult::Yes
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else if warning.as_ref().is_some_and(|warning| rfd::MessageDialog::new()
                .set_title("Exit")
                .set_description(warning)
                .set_buttons(rfd::MessageButtons::YesNo)
                .show() != rfd::MessageDialogResult::Yes)
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else if !discard_diagram && self.restore_connections && self.queries.has_work() && self.path.is_none() {
                self.error = Some("Save the diagram before exiting to restore query tabs.".into());
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else if let Err(error) = self.save_workspace() {
                self.error = Some(format!("Could not save workspace: {error}"));
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }
        self.capture_history(ctx);
        if !self.window_checked {
            self.window_checked = true;
            if let Err(error) = window::fit_window(frame, ctx) {
                self.error = Some(error);
            }
        }
        egui::Panel::top("menu_bar").show(root, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("New").clicked() {
                        ui.close();
                        self.new_diagram();
                    }
                    if ui.button("Open...").clicked() {
                        ui.close();
                        self.open();
                    }
                    if ui.button("Save").clicked() {
                        ui.close();
                        self.save(false);
                    }
                    if ui.button("Save as...").clicked() {
                        ui.close();
                        self.save(true);
                    }
                    if let DesignTab::Query(id) = self.active_tab {
                        let title = self.queries.tabs().find(|(query, _)| *query == id).map(|(_, title)| title);
                        if let Some(title) = title {
                            ui.separator();
                            if ui.button(format!("Save {title} As...")).clicked() {
                                ui.close();
                                self.save_query_as(id);
                            }
                        }
                    }
                    ui.separator();
                    if ui.button("Settings...").clicked() {
                        ui.close();
                        self.server.settings_open = true;
                    }
                    if ui.button("Copy error log").clicked() {
                        ui.close();
                        let result = self.settings_path.as_ref().map_err(Clone::clone)
                            .and_then(|settings| {
                                let path = crate::error_log::path(settings);
                                std::fs::read_to_string(&path)
                                    .map_err(|error| format!("{}: {error}", path.display()))
                            });
                        match result {
                            Ok(text) => ctx.copy_text(text),
                            Err(error) => self.error = Some(format!("Could not read error log: {error}")),
                        }
                    }
                });
                ui.menu_button("Import", |ui| {
                    if ui.button("CSV...").clicked() {
                        ui.close();
                        self.choose_csv();
                    }
                    if ui.button("JSON...").clicked() {
                        ui.close();
                        self.choose_json();
                    }
                    let registry = self.registry.clone();
                    for system in registry.systems().filter(|system| !system.capabilities().file_extensions.is_empty()) {
                        let label = if system.capabilities().server { format!("{} file...", system.label()) } else { format!("{}...", system.label()) };
                        if ui.button(label).clicked() {
                            ui.close();
                            self.choose_database_file(system.dbms());
                        }
                    }
                    for system in registry.systems().filter(|system| system.capabilities().server) {
                        let label = if !system.capabilities().file_extensions.is_empty() { format!("{} server...", system.label()) } else { format!("{}...", system.label()) };
                        if ui.button(label).clicked() {
                            ui.close();
                            self.server.set_dbms(system);
                            self.server.connection_open = true;
                        }
                    }
                });
                if let Some((model, physical, columnar)) = self.active_tab.physical() {
                    self.ensure_physical_editor(model, physical, columnar);
                    if let Some(child) = self.physical_editor_mut(model, physical, columnar) {
                        ui.menu_button("Selection", |ui| child.selection_menu(ui));
                    }
                } else if let DesignTab::ViewDiagram(id) = self.active_tab {
                    if let Some(view) = self.view_diagrams.get_mut(&id) {
                        ui.menu_button("Selection", |ui| view.editor.selection_menu(ui));
                    }
                } else {
                    ui.add_enabled_ui(self.active_tab != DesignTab::None, |ui| {
                        ui.menu_button("Selection", |ui| self.selection_menu(ui));
                    });
                }
                ui.menu_button("View", |ui| self.design_view_menu(ui));
            });
        });
        egui::Panel::top("toolbar").show(root, |ui| self.show_toolbar(ui));
        self.capture_toolbar_edit();
        self.show_command_strip(root);
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.link_source = None;
            self.selection_start = None;
            self.column_drag = None;
            if let Some((model, physical, columnar)) = self.active_tab.physical() {
                if let Some(child) = self.physical_editor_mut(model, physical, columnar) {
                    child.link_source = None;
                    child.selection_start = None;
                    child.column_drag = None;
                }
            }
            if let DesignTab::ViewDiagram(id) = self.active_tab {
                if let Some(view) = self.view_diagrams.get_mut(&id) {
                    view.editor.selection_start = None;
                    view.editor.hand_dragging = false;
                }
            }
        }
        self.show_explorer(root);
        self.show_creation_text(ctx);
        self.physical_editors.retain(|(m, p), _| self.diagram.models.get(*m).is_some_and(|model| *p < model.physical_models.len()));
        self.physical_columnar_editors.retain(|(m, p), _| self.diagram.models.get(*m).is_some_and(|model| *p < model.physical_models.len()));
        let physical_tabs = self.physical_tab_titles();
        let physical_tab_errors: Vec<_> = physical_tabs.iter().filter_map(|(tab, _)| {
            let (model, physical) = match tab {
                DesignTab::Physical(model, physical) | DesignTab::PhysicalColumnar(model, physical) => (*model, *physical),
                _ => return None,
            };
            let physical_model = self.diagram.models.get(model)?.physical_models.get(physical)?;
            let dbms = physical_model.dbms?;
            let errors = table_type_cache::schema_errors(&physical_model.schema, self.registry.get(dbms));
            (!errors.is_empty()).then(|| (*tab, errors.join("\n")))
        }).collect();
        self.prune_pinned_tabs();
        let command = egui::Panel::top("design_tabs")
            .frame(egui::Frame::NONE)
            .show_separator_line(false)
            .show(root, |ui| tabs::tab_strip_with_errors(ui, &mut self.active_tab, &self.open_design_tabs, &self.queries, &physical_tabs,
                &self.view_diagrams.iter().map(|(id, view)| (*id, view.title.clone(), view.editor.native_types)).collect::<Vec<_>>(),
                &self.pinned_tabs, &physical_tab_errors)).inner;
        if let Some(command) = command {
            self.apply_tab_command(command);
        }
        self.show_active_tab(root);
        self.diagram_clipboard_shortcuts(ctx);
        self.show_import_preview(ctx);
        self.show_database_preview(ctx);
        self.show_access_password_prompt(ctx);
        self.show_server_windows(ctx);
        self.show_unsaved_diagram_confirmation(ctx);
        if let Err(error) = self.save_workspace_after_idle(ctx) {
            self.error = Some(format!("Could not save workspace: {error}"));
        }
        if self.error != self.logged_error {
            if let Some(error) = &self.error {
                let result = self.settings_path.as_ref().map_err(Clone::clone)
                    .and_then(|settings| crate::error_log::append(settings, "application", "", error));
                if let Err(reason) = result {
                    self.error = Some(format!("{error}\nCould not write error log: {reason}"));
                }
            }
            self.logged_error.clone_from(&self.error);
        }
        if let Some(error) = &self.error {
            let mut dismiss = false;
            egui::Window::new("Error")
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.label(error);
                    dismiss = ui.button("OK").clicked();
                });
            if dismiss {
                self.error = None;
                self.logged_error = None;
            }
        }
        for tab in &self.queries.tabs {
            if self.active_tab != DesignTab::Query(tab.id) || query_editor_backend::obscured(ctx) {
                query_editor_backend::hide(&tab.editor);
            }
        }
        if matches!(self.active_tab, DesignTab::Logical | DesignTab::Columnar) {
            self.handle_delete_key(ctx);
        }
        self.show_delete_confirmation(ctx);
        self.capture_history(ctx);
        if matches!(self.active_tab, DesignTab::Logical | DesignTab::Columnar | DesignTab::Physical(_, _) | DesignTab::PhysicalColumnar(_, _)) {
            self.history_shortcuts(ctx);
        }
    }
}

impl Editor {
    pub fn show_toolbar(&mut self, ui: &mut egui::Ui) {
        ui.add_enabled_ui(self.active_tab != DesignTab::None, |ui| {
            if let DesignTab::ViewDiagram(id) = self.active_tab {
                self.view_diagram_toolbar(ui, id);
                return;
            }
            if let Some((model, physical, columnar)) = self.active_tab.physical() {
                self.physical_toolbar(ui, model, physical, columnar);
                return;
            }
            ui.horizontal(|ui| {
                if ui.button("Open...").clicked() {
                    self.open();
                }
                if ui.button("Save").clicked() {
                    self.save(false);
                }
                if ui.button("Save as...").clicked() {
                    self.save(true);
                }
                ui.separator();
                self.history_buttons(ui);
                ui.separator();
                ui.label("Notation:");
                egui::ComboBox::from_id_salt("diagram_notation")
                    .selected_text(match self.diagram.notation {
                        crate::diagram::Notation::Idef1x => "IDEF1X",
                        crate::diagram::Notation::CrowsFoot => "Crow's Foot",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.diagram.notation, crate::diagram::Notation::Idef1x, "IDEF1X");
                        ui.selectable_value(&mut self.diagram.notation, crate::diagram::Notation::CrowsFoot, "Crow's Foot");
                    });
                ui.separator();
                ui.label("Connections:");
                notation::connection_style_selector(ui, &mut self.diagram.connection_style);
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Header color:");
                for (name, color) in HEADER_PALETTE {
                    let active = !self.selected_tables.is_empty()
                        && self.diagram.tables.iter()
                            .filter(|table| self.selected_tables.contains(&table.id))
                            .all(|table| table.header_color == color);
                    if header_color_button(ui, color, active, !self.selected_tables.is_empty())
                        .on_hover_text(format!("{name} table header"))
                        .clicked()
                    {
                        self.diagram.set_header_color(&self.selected_tables, color);
                    }
                }
            });
            let positions = self.begin_columnar();
            layout::toolbar(ui, &mut self.diagram, &self.selected_tables, self.active_tab == DesignTab::Columnar);
            self.end_columnar(positions);
        });
    }
    pub fn show_active_tab(&mut self, root: &mut egui::Ui) {
        match self.active_tab {
            DesignTab::Logical | DesignTab::Columnar => self.show_logical_design(root),
            DesignTab::Grid => self.show_logical_grid(root),
            DesignTab::Physical(model, physical) => self.show_physical(root, model, physical, false),
            DesignTab::PhysicalColumnar(model, physical) => self.show_physical(root, model, physical, true),
            DesignTab::ViewDiagram(id) => self.show_view_diagram(root, id),
            DesignTab::Query(id) => self.show_query(root, id),
            DesignTab::None => { egui::CentralPanel::default().show(root, |_| {}); }
        }
    }

    pub fn show_logical_design(&mut self, root: &mut egui::Ui) {
        self.show_inspector_panel(root);
        self.show_design_canvas(root);
    }

    pub fn show_inspector_panel(&mut self, root: &mut egui::Ui) {
        let ctx = root.ctx().clone();
        let ctx = &ctx;
        let inspector_id = root.scope_id().with("inspector");
        if ctx
            .read_response(inspector_id.with("__resize"))
            .is_some_and(|r| r.dragged())
        {
            self.inspector_auto_width = false;
        }
        let inspector_width =
            inspector_content_width(ctx).min((root.available_width() - 150.0).max(220.0));
        if self.inspector_auto_width {
            if let Some(mut state) = egui::containers::panel::PanelState::load(ctx, inspector_id) {
                state.outer_rect.min.x = state.outer_rect.max.x - inspector_width;
                ctx.data_mut(|data| data.insert_persisted(inspector_id, state));
            }
        }
        egui::Panel::right("inspector")
            .default_size(inspector_width)
            .min_size(220.0)
            .show(root, |ui| {
                ui.set_min_width(ui.available_width());
                explorer::bottom_tabs(ui, "inspector_bottom_tabs",
                    &[(false, "Properties"), (true, "Clipboard")], &mut self.clipboard_tab_open);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if self.clipboard_tab_open {
                        self.show_clipboard_history(ui);
                    } else {
                        self.inspector(ui);
                    }
                });
            });
    }

    pub fn show_design_canvas(&mut self, root: &mut egui::Ui) {
        self.show_design_canvas_with_status(root, &mut []);
    }

    fn show_design_canvas_with_status(&mut self, root: &mut egui::Ui, status: &mut [physical::PhysicalCreationStatus]) {
        let background = if self.native_types { canvas::PHYSICAL_BACKGROUND } else { canvas::LOGICAL_BACKGROUND };
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(background))
            .show(root, |ui| {
            egui::Panel::bottom("canvas_zoom")
                .show_separator_line(false)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        self.zoom_control(ui);
                        for item in status {
                            ui.separator();
                            let value = item.selector.as_ref().and_then(|selector| {
                                (item.value != "Not captured" && item.value != selector.default_label)
                                    .then_some(selector.custom_summary).flatten()
                            }).unwrap_or(&item.value);
                            let text = format!("{}: {}", item.label, value);
                            if let Some(selector) = &item.selector {
                                egui::ComboBox::from_id_salt(("creation_status", selector.key))
                                    .selected_text(text)
                                    .height(380.0)
                                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                    .show_ui(ui, |ui| {
                                        ui.label(selector.note);
                                        ui.label("Choosing a value enables creation settings; some imported objects or locales cannot yet be scripted.");
                                        if ui.selectable_label(item.value == selector.default_label, selector.default_label).clicked() {
                                            item.changed = Some(String::new());
                                            ui.close();
                                        }
                                        if let Some(label) = selector.custom_label {
                                            ui.separator();
                                            ui.label(label);
                                            let id = ui.scope_id().with(("creation_status_custom", selector.key));
                                            let mut custom = if selector.custom_multiline {
                                                ui.data_mut(|data| data.get_temp::<(String, String)>(id))
                                                    .filter(|(source, _)| source == &item.value)
                                                    .map(|(_, draft)| draft)
                                                    .unwrap_or_else(|| {
                                                        if item.value != "Not captured" && item.value != selector.default_label {
                                                            item.value.clone()
                                                        } else { String::new() }
                                                    })
                                            } else {
                                                ui.data_mut(|data| data.get_temp::<String>(id)).unwrap_or_default()
                                            };
                                            if selector.custom_multiline {
                                                ui.add(egui::TextEdit::multiline(&mut custom).desired_rows(3).desired_width(300.0));
                                            } else {
                                                ui.text_edit_singleline(&mut custom);
                                            }
                                            if selector.custom_multiline {
                                                ui.data_mut(|data| data.insert_temp(id, (item.value.clone(), custom.clone())));
                                            } else {
                                                ui.data_mut(|data| data.insert_temp(id, custom.clone()));
                                            }
                                            let button = if selector.custom_multiline { "Apply custom rules" } else { "Apply custom name" };
                                            if ui.add_enabled(!custom.trim().is_empty(), egui::Button::new(button)).clicked() {
                                                item.changed = Some(if selector.custom_multiline { custom } else { custom.trim().to_owned() });
                                                ui.close();
                                            }
                                        }
                                        ui.separator();
                                        for choice in selector.choices {
                                            if ui.selectable_label(item.value == *choice, *choice).clicked() {
                                                item.changed = Some((*choice).into());
                                                ui.close();
                                            }
                                        }
                                    }).response.on_hover_text(
                                        "Physical-model setting or property captured at import, not a live database property."
                                    );
                            } else {
                                ui.label(text).on_hover_text(
                                    "Physical model creation settings, not live database settings. Database defaults are determined when the database is created; older or imported models may not have captured settings."
                                );
                            }
                        }
                    });
                });
            self.canvas(ui);
        });
    }
}
