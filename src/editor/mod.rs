mod auto_layout;
mod canvas;
mod columnar;
mod cursor;
mod deletion;
mod explorer;
mod history;
mod import;
mod inspector;
mod keys;
mod layout;
mod logical_grid;
mod notation;
mod persistence;
mod query;
mod query_editor;
mod routing;
mod selection;
mod server;
mod tabs;
#[cfg(test)]
mod tests;
mod window;
mod zoom;

#[cfg(test)]
fn test_frame(
    ctx: &egui::Context,
    input: egui::RawInput,
    ui: impl FnMut(&mut egui::Ui),
) -> egui::FullOutput {
    let mut output = ctx.run_ui(input, ui);
    output.textures_delta.clear();
    output
}

use crate::diagram::{Column, DEFAULT_HEADER_COLOR, Diagram, Relationship, Table};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use inspector::inspector_content_width;
use std::{collections::HashSet, path::PathBuf};

const CANVAS_SIZE: Vec2 = Vec2::new(2200.0, 1600.0);
const TABLE_WIDTH: f32 = 220.0;
const HEADER_HEIGHT: f32 = 28.0;
const ROW_HEIGHT: f32 = 22.0;
const KEY_DIVIDER_HEIGHT: f32 = 8.0;
const HEADER_PALETTE: [(&str, [u8; 3]); 8] = [
    ("Blue", DEFAULT_HEADER_COLOR),
    ("Lavender", [220, 214, 242]),
    ("Yellow", [250, 243, 177]),
    ("Green", [207, 240, 198]),
    ("Cyan", [197, 237, 238]),
    ("Pink", [246, 210, 220]),
    ("Orange", [250, 220, 187]),
    ("Gray", [230, 230, 230]),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Select,
    Link,
    Hand,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DesignTab {
    Logical,
    Columnar,
    Grid,
    Query(u64),
}

pub(crate) struct Editor {
    diagram: Diagram,
    selected: Option<u64>,
    selected_tables: HashSet<u64>,
    selection_start: Option<Pos2>,
    inspector_auto_width: bool,
    path: Option<PathBuf>,
    error: Option<String>,
    relationship_source: Option<u64>,
    relationship_target_table: Option<u64>,
    relationship_target_column: Option<u64>,
    settings_path: Result<PathBuf, String>,
    key_style: crate::storage::KeyStyle,
    tool: Tool,
    link_source: Option<u64>,
    hand_dragging: bool,
    pending_delete: Option<HashSet<u64>>,
    window_checked: bool,
    active_tab: DesignTab,
    columnar_drag_remainder: f32,
    import_preview: Option<crate::import::csv::InferredTable>,
    import_is_json: bool,
    sqlite_preview: Option<crate::import::sqlite::SqlitePreview>,
    database_preview_is_server: bool,
    server: server::ServerState,
    route_cache: routing::RouteCache,
    zoom: zoom::ZoomState,
    history: history::History,
    explorer: explorer::Explorer,
    logical_grid: Option<logical_grid::LogicalGrid>,
    queries: query::QueryState,
}

impl Default for Editor {
    fn default() -> Self {
        let settings_path = directories::ProjectDirs::from("", "", "er-diagrams")
            .map(|dirs| dirs.config_dir().join("settings.json"))
            .ok_or_else(|| "Could not determine the application settings directory.".to_owned());
        Self::new(settings_path)
    }
}

impl Editor {
    fn new(settings_path: Result<PathBuf, String>) -> Self {
        let mut editor = Self {
            diagram: Diagram::new(),
            selected: None,
            selected_tables: HashSet::new(),
            selection_start: None,
            inspector_auto_width: true,
            path: None,
            error: None,
            relationship_source: None,
            relationship_target_table: None,
            relationship_target_column: None,
            settings_path,
            key_style: crate::storage::KeyStyle::default(),
            tool: Tool::Select,
            link_source: None,
            hand_dragging: false,
            pending_delete: None,
            window_checked: false,
            active_tab: DesignTab::Logical,
            columnar_drag_remainder: 0.0,
            import_preview: None,
            import_is_json: false,
            sqlite_preview: None,
            database_preview_is_server: false,
            server: server::ServerState::default(),
            route_cache: routing::RouteCache::default(),
            zoom: zoom::ZoomState::default(),
            history: history::History::default(),
            explorer: explorer::Explorer::default(),
            logical_grid: None,
            queries: query::QueryState::default(),
        };
        if let Err(error) = editor.restore_last_diagram() {
            editor.error = Some(format!("Could not restore the last diagram: {error}"));
        }
        editor.reset_history();
        editor
    }

    fn set_tool(&mut self, tool: Tool) {
        if self.tool != tool {
            self.tool = tool;
            self.link_source = None;
            self.selection_start = None;
            self.hand_dragging = false;
        }
    }

    fn click_table(&mut self, table_id: u64) {
        self.clear_explorer_selection();
        match self.tool {
            Tool::Select => {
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
}

impl eframe::App for Editor {
    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn ui(&mut self, root: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        let ctx = &ctx;
        self.queries.poll();
        if ctx.input(|input| input.viewport().close_requested())
            && (self.queries.has_work() || self.queries.is_running())
            && rfd::MessageDialog::new()
                .set_title("Exit")
                .set_description("Closing discards query text and connections. Running SQL may still complete, and open transactions may be rolled back. Exit?")
                .set_buttons(rfd::MessageButtons::YesNo)
                .show() != rfd::MessageDialogResult::Yes
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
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
                    ui.separator();
                    if ui.button("Settings...").clicked() {
                        ui.close();
                        self.server.settings_open = true;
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
                    if ui.button("SQLite...").clicked() {
                        ui.close();
                        self.choose_sqlite();
                    }
                    if ui.button("SQL Server...").clicked() {
                        ui.close();
                        self.server.connection_open = true;
                    }
                });
                ui.menu_button("Selection", |ui| self.selection_menu(ui));
            });
        });
        egui::Panel::top("toolbar").show(root, |ui| {
            ui.horizontal(|ui| {
                ui.label("Tools:");
                if ui
                    .selectable_label(self.tool == Tool::Select, "Select")
                    .clicked()
                {
                    self.set_tool(Tool::Select);
                }
                if ui
                    .selectable_label(self.tool == Tool::Link, "Link")
                    .clicked()
                {
                    self.set_tool(Tool::Link);
                }
                if ui
                    .selectable_label(self.tool == Tool::Hand, "Hand")
                    .clicked()
                {
                    self.set_tool(Tool::Hand);
                }
                ui.separator();
                if ui.button("+ Add table").clicked() {
                    self.set_tool(Tool::Select);
                    let id = self.diagram.add_table();
                    self.click_table(id);
                }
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
                    let fill = Color32::from_rgb(color[0], color[1], color[2]);
                    let button = egui::Button::new("")
                        .fill(fill)
                        .stroke(Stroke::new(if active { 2.0_f32 } else { 1.0_f32 }, Color32::from_gray(100)))
                        .min_size(Vec2::new(22.0, 20.0));
                    if ui.add_enabled(!self.selected_tables.is_empty(), button)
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
            ui.label(if self.active_tab == DesignTab::Grid {
                "Logical grid is read-only; edit tables in the design views."
            } else {
                match (self.tool, self.link_source) {
                    (Tool::Select, _) => "Drag empty canvas to select tables; drag a selected table to move the group.",
                    (Tool::Link, None) => "Link: click the referenced primary-key table.",
                    (Tool::Link, Some(_)) => {
                        "Link: click the table that will receive the foreign key. Press Escape to cancel."
                    }
                    (Tool::Hand, _) => "Drag to pan. Scroll to zoom around the pointer.",
                }
            });
        });
        self.capture_toolbar_edit();
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.link_source = None;
            self.selection_start = None;
        }
        self.show_explorer(root);
        let close_query = egui::Panel::top("design_tabs")
            .frame(egui::Frame::NONE)
            .show_separator_line(false)
            .show(root, |ui| tabs::tab_strip(ui, &mut self.active_tab, &self.queries)).inner;
        if let Some(id) = close_query {
            self.close_query(id);
        }
        match self.active_tab {
            DesignTab::Logical | DesignTab::Columnar => self.show_logical_design(root),
            DesignTab::Grid => self.show_logical_grid(root),
            DesignTab::Query(id) => self.show_query(root, id),
        }
        self.show_import_preview(ctx);
        self.show_sqlite_preview(ctx);
        self.show_server_windows(ctx);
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
            }
        }
        if matches!(self.active_tab, DesignTab::Logical | DesignTab::Columnar) {
            self.handle_delete_key(ctx);
        }
        self.show_delete_confirmation(ctx);
        self.capture_history(ctx);
        if matches!(self.active_tab, DesignTab::Logical | DesignTab::Columnar) {
            self.history_shortcuts(ctx);
        }
    }
}

impl Editor {
    fn show_logical_design(&mut self, root: &mut egui::Ui) {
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
                egui::ScrollArea::vertical().show(ui, |ui| self.inspector(ui));
            });
        egui::CentralPanel::default().show(root, |ui| {
            egui::Panel::bottom("canvas_zoom")
                .show_separator_line(false)
                .show(ui, |ui| self.zoom_control(ui));
            self.canvas(ui);
        });
    }
}
