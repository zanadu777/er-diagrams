use super::*;
use crate::storage;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingDiagramAction {
    Exit,
    New,
    Open(PathBuf),
}

#[derive(PartialEq)]
pub struct WorkspaceState {
    pub layout: storage::WorkspaceLayout,
    pub restore_connections: bool,
    pub session: Option<storage::QuerySession>,
    pub clipboard: storage::ClipboardHistory,
}

impl Editor {
    fn synchronize_query_buffers(&mut self) -> Result<(), String> {
        for tab in &mut self.queries.tabs {
            if let Err(error) = super::query_editor_backend::synchronize(&mut tab.sql, &mut tab.editor) {
                tab.editor.error = Some(error.clone());
                return Err(error);
            }
        }
        Ok(())
    }

    fn workspace_matches(&self, state: &WorkspaceState) -> bool {
        state.layout == self.workspace_layout() && state.restore_connections == self.restore_connections
            && state.clipboard == *self.clipboard_history.lock().expect("clipboard history lock")
            && match (&state.session, self.path.as_ref().filter(|_| self.restore_connections)) {
                (Some(session), Some(path)) => self.queries.matches_snapshot(session, path, self.active_tab)
                    && session.connections == self.explorer.saved_connections(),
                (None, None) => true,
                _ => false,
            }
    }

    fn workspace_state(&self) -> WorkspaceState {
        let session = if self.restore_connections {
            self.path.as_ref().map(|path| {
                let mut session = self.queries.snapshot(path.clone(), self.active_tab);
                session.connections = self.explorer.saved_connections();
                session
            })
        } else {
            None
        };
        WorkspaceState {
            layout: self.workspace_layout(),
            restore_connections: self.restore_connections,
            session,
            clipboard: self.clipboard_history.lock().expect("clipboard history lock").clone(),
        }
    }

    pub fn save_workspace_after_idle(&mut self, ctx: &egui::Context) -> Result<(), String> {
        const DELAY: f64 = 0.3;
        self.synchronize_query_buffers()?;
        if self.workspace_save_attempt.as_ref().is_some_and(|state| self.workspace_matches(state)) {
            self.workspace_pending = None;
            return Ok(());
        }
        let now = ctx.input(|input| input.time);
        if !self.workspace_pending.as_ref().is_some_and(|(state, _)| self.workspace_matches(state)) {
            self.workspace_pending = Some((self.workspace_state(), now));
        }
        let elapsed = now - self.workspace_pending.as_ref().expect("pending workspace save").1;
        if elapsed < DELAY {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(DELAY - elapsed));
            return Ok(());
        }
        self.save_workspace_if_changed()
    }

    pub fn save_workspace_if_changed(&mut self) -> Result<(), String> {
        self.synchronize_query_buffers()?;
        self.workspace_pending = None;
        if self.workspace_save_attempt.as_ref().is_some_and(|state| self.workspace_matches(state)) {
            return Ok(());
        }
        // Report a failed attempt once, rather than reopening an error every frame.
        // The next workspace change (or normal exit) attempts to save again.
        self.workspace_save_attempt = Some(self.workspace_state());
        self.save_workspace()
    }

    pub fn workspace_layout(&self) -> storage::WorkspaceLayout {
        storage::WorkspaceLayout {
            explorer_open: self.explorer.open,
            explorer_width: self.explorer.width,
            design_view: match self.active_tab {
                DesignTab::Logical => Some(storage::DesignView::Logical),
                DesignTab::Columnar => Some(storage::DesignView::Columnar),
                DesignTab::Grid => Some(storage::DesignView::Grid),
                _ => None,
            },
            open_design_tabs: self.open_design_tabs,
            open_physical_tabs: if self.path.is_some() { self.physical_editors.keys().copied().collect() } else { Vec::new() },
            active_physical_tab: if self.path.is_some() {
                if let DesignTab::Physical(model, physical) = self.active_tab { Some((model, physical)) } else { None }
            } else { None },
            open_physical_columnar_tabs: if self.path.is_some() { self.physical_columnar_editors.keys().copied().collect() } else { Vec::new() },
            active_physical_columnar_tab: if self.path.is_some() {
                if let DesignTab::PhysicalColumnar(model, physical) = self.active_tab { Some((model, physical)) } else { None }
            } else { None },
        }
    }

    pub fn restore_last_diagram(&mut self) -> Result<(), String> {
        let settings_path = self.settings_path.as_ref().map_err(Clone::clone)?;
        *self.clipboard_history.lock().expect("clipboard history lock") =
            storage::read_settings(settings_path)?.clipboard_history;
        self.clipboard_history.lock().expect("clipboard history lock").normalize();
        self.key_style = storage::key_style(settings_path)?;
        self.index_folder_placement = storage::read_settings(settings_path)?.index_folder_placement;
        self.wrap_completion_names = storage::wrap_completion_names(settings_path)?;
        self.identifier_quoting = storage::read_settings(settings_path)?.identifier_quoting;
        self.dbms_type_mappings = storage::read_settings(settings_path)?.dbms_type_mappings;
        self.physical_model_mapping_preset = storage::read_settings(settings_path)?.physical_model_mapping_preset;
        self.physical_model_use_size = storage::read_settings(settings_path)?.physical_model_use_size.unwrap_or(true);
        self.type_mapping_profiles = storage::read_settings(settings_path)?.type_mapping_profiles;
        self.physical_model_mapping_preset.mappings(&self.type_mapping_profiles)?;
        self.server.selected_mapping_profile = self.physical_model_mapping_preset.clone();
        self.dbms_creation_options = storage::read_settings(settings_path)?.dbms_creation_options;
        self.explorer.folders.roots = storage::read_settings(settings_path)?.database_folders;
        let (restore, _) = storage::connection_session(settings_path)?;
        self.restore_connections = restore;
        if let Some(path) = storage::last_diagram(settings_path)? {
            self.load_diagram(&path)?;
        }
        let layout = storage::workspace_layout(self.settings_path.as_ref().map_err(Clone::clone)?)?;
        self.explorer.open = layout.explorer_open;
        self.explorer.width = if layout.explorer_width.is_finite() { layout.explorer_width.max(160.0) } else { 260.0 };
        self.open_design_tabs = layout.open_design_tabs;
        if self.path.is_some() {
            for &(model, physical) in &layout.open_physical_tabs {
                self.ensure_physical(model, physical);
            }
            for &(model, physical) in &layout.open_physical_columnar_tabs {
                self.ensure_physical_columnar(model, physical);
            }
        }
        self.active_tab = match layout.design_view {
            Some(storage::DesignView::Logical) => DesignTab::Logical,
            Some(storage::DesignView::Columnar) => DesignTab::Columnar,
            Some(storage::DesignView::Grid) => DesignTab::Grid,
            None => DesignTab::None,
        };
        if let Some((model, physical)) = layout.active_physical_tab {
            if self.physical_editors.contains_key(&(model, physical)) {
                self.active_tab = DesignTab::Physical(model, physical);
            }
        }
        if let Some((model, physical)) = layout.active_physical_columnar_tab {
            if self.physical_columnar_editors.contains_key(&(model, physical)) {
                self.active_tab = DesignTab::PhysicalColumnar(model, physical);
            }
        }
        if self.active_tab.physical().is_none() && !self.design_tab_open(self.active_tab) { self.select_open_tab(); }
        if restore {
            if let Some(path) = self.path.clone() {
                self.restore_diagram_session(&path)?;
            }
        }
        Ok(())
    }

    pub fn restore_diagram_session(&mut self, path: &Path) -> Result<(), String> {
        let settings_path = self.settings_path.as_ref().map_err(Clone::clone)?;
        if let Some(session) = storage::query_session_for_diagram(settings_path, path)? {
            self.restore_session(session);
        }
        Ok(())
    }

    pub fn restore_session(&mut self, session: storage::QuerySession) {
        for connection in &session.connections {
            if self.diagram.models.get(connection.model).is_some_and(|model| model.has_source(&connection.source)) {
                self.explorer.restore_connection(connection.model, connection.source.clone());
            }
        }
        if let Some(id) = self.queries.restore(session) {
            self.active_tab = DesignTab::Query(id);
        }
        self.restore_pending = true;
        if self.active_tab == DesignTab::None { self.select_open_tab(); }
    }

    pub fn save_workspace(&mut self) -> Result<(), String> {
        let path = self.settings_path.as_ref().map_err(Clone::clone)?;
        storage::save_workspace_and_clipboard(path, self.workspace_layout(),
            self.clipboard_history.lock().expect("clipboard history lock").clone())?;
        if self.restore_connections && self.path.is_some() {
            self.save_query_session()?;
        }
        Ok(())
    }

    pub fn save_query_session(&mut self) -> Result<(), String> {
        if !self.restore_connections { return Ok(()); }
        self.synchronize_query_buffers()?;
        let path = self.settings_path.as_ref().map_err(Clone::clone)?;
        let Some(diagram) = &self.path else {
            return Err("Save the diagram before restoring query tabs.".into());
        };
        let diagram = std::fs::canonicalize(diagram)
            .map_err(|error| format!("{}: {error}", diagram.display()))?;
        let mut session = self.queries.snapshot(diagram, self.active_tab);
        session.connections = self.explorer.saved_connections();
        storage::save_query_session(path, session)
    }

    pub fn load_diagram(&mut self, path: &Path) -> Result<(), String> {
        self.poll_queries();
        if self.queries.is_running() {
            return Err("Wait for running SQL queries to finish before opening another diagram.".into());
        }
        let diagram = storage::load_diagram(path)?;
        self.replace_diagram(diagram, Some(path.to_path_buf()));
        Ok(())
    }

    pub fn replace_diagram(&mut self, mut diagram: Diagram, path: Option<PathBuf>) {
        let saved_diagram = diagram.clone();
        let mut ambiguous_design_models = false;
        if diagram.design_model.is_none() && !diagram.tables.is_empty() {
            let filename = path.as_deref().and_then(Path::file_stem)
                .map(|name| name.to_string_lossy());
            let candidates: Vec<_> = diagram.models.iter().enumerate().filter(|(_, model)| {
                !model.physical_models.is_empty()
                    && (filename.as_deref() == Some(model.name.as_str()) || model.name == "New model")
                    && model.physical_models.iter().all(|physical| physical.actuals.is_empty())
                    && model.logical.tables == diagram.tables
                    && model.logical.relationships == diagram.relationships
                    && model.logical.views.is_empty()
                    && model.logical.procedures.is_empty()
                    && model.logical.functions.is_empty()
                    && model.logical.sequences.is_empty()
                    && model.logical.synonyms.is_empty()
                    && model.logical.catalog.is_empty()
                    && model.logical.island_names.is_empty()
                    && model.logical.refresh_baseline.is_none()
            }).map(|(index, _)| index).collect();
            if let [index] = candidates.as_slice() {
                let model = &mut diagram.models[*index];
                model.logical.tables.clear();
                model.logical.relationships.clear();
                diagram.design_model = Some(*index);
            } else if candidates.len() > 1 {
                ambiguous_design_models = true;
            }
        }
        self.diagram = diagram;
        self.physical_editors.clear();
        self.physical_columnar_editors.clear();
        self.view_diagrams.clear();
        self.route_cache = routing::RouteCache::restore(self.diagram.logical_routes.take());
        self.columnar_route_cache = routing::RouteCache::restore(self.diagram.columnar_routes.take());
        self.path = path;
        self.pending_diagram_action = None;
        self.pending_save_focus = false;
        self.discard_close_requested = false;
        self.selected = None;
        self.selected_tables.clear();
        self.clear_column_selection();
        self.column_drag = None;
        self.selected_relationship = None;
        self.selection_start = None;
        self.relationship_source = None;
        self.relationship_target_table = None;
        self.relationship_target_column = None;
        self.link_source = None;
        self.import_preview = None;
        self.database_preview = None;
        self.server.cancel_connection();
        self.zoom = super::zoom::ZoomState::default();
        self.zoom.scale = self.diagram.view.scale;
        self.zoom.requested_offset = Some(Vec2::from(self.diagram.view.position) * self.zoom.scale);
        self.hand_dragging = false;
        self.tool = Tool::Select;
        self.pending_delete = None;
        self.pending_delete_logical_model = None;
        self.explorer = super::explorer::Explorer::default();
        self.queries.clear();
        self.restore_pending = false;
        self.active_tab = DesignTab::Logical;
        self.open_design_tabs = [true; 3];
        self.columnar_drag_remainder = 0.0;
        self.logical_grid = None;
        self.workspace_save_attempt = None;
        self.saved_diagram = saved_diagram;
        self.reset_history();
        if ambiguous_design_models {
            self.error = Some("Several model snapshots match the logical model. They were left unchanged to avoid merging physical models or losing connections.".into());
        }
    }

    pub fn new_diagram(&mut self) {
        self.poll_queries();
        if self.queries.is_running() {
            self.error = Some("Wait for running SQL queries to finish before creating a new diagram.".into());
            return;
        }
        if self.confirm_unsaved_diagram(PendingDiagramAction::New) {
            return;
        }
        if let Err(error) = self.new_diagram_with_confirmation(|warning| {
            rfd::MessageDialog::new()
                .set_title("New diagram")
                .set_description(format!("{warning}\n\nContinue?"))
                .set_buttons(rfd::MessageButtons::YesNo)
                .show() == rfd::MessageDialogResult::Yes
        }) {
            self.error = Some(format!("Could not create a new diagram: {error}"));
        }
    }

    pub fn new_diagram_with_confirmation(&mut self, confirm: impl FnOnce(&str) -> bool) -> Result<bool, String> {
        self.poll_queries();
        if self.queries.is_running() {
            return Err("Wait for running SQL queries to finish before creating a new diagram.".into());
        }
        let warnings = self.replacement_warnings();
        if !warnings.is_empty() && !confirm(&warnings.join("\n")) {
            return Ok(false);
        }
        if self.restore_connections && self.path.is_some() {
            self.save_query_session()?;
        }
        let settings_path = self.settings_path.as_ref().map_err(Clone::clone)?;
        storage::clear_last_diagram(settings_path)?;
        self.replace_diagram(Diagram::new(), None);
        Ok(true)
    }

    pub fn replacement_warnings(&self) -> Vec<String> {
        let mut warnings = Vec::new();
        if !history::same_diagram_content(&self.diagram, &self.saved_diagram) {
            warnings.push("Unsaved diagram changes will be lost.".to_owned());
        }
        if let Some(warning) = self.queries.replacement_warning(self.restore_connections && self.path.is_some()) {
            warnings.push(warning);
        }
        if self.view_diagrams.values().any(|view| view.sql != view.saved_sql) {
            warnings.push("Unsaved view designer SQL will be lost.".to_owned());
        }
        warnings
    }

    pub fn remember_diagram(&self, path: &Path) -> Result<(), String> {
        let settings_path = self.settings_path.as_ref().map_err(Clone::clone)?;
        storage::remember_diagram(settings_path, path)
    }

    pub fn open(&mut self) {
        self.poll_queries();
        if self.queries.is_running() {
            self.error = Some("Wait for running SQL queries to finish before opening another diagram.".into());
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("ER diagram", &["json"])
            .pick_file()
        else {
            return;
        };
        self.open_selected(path);
    }

    pub fn open_selected(&mut self, path: PathBuf) {
        if self.confirm_unsaved_diagram(PendingDiagramAction::Open(path.clone())) {
            return;
        }
        let warnings = self.replacement_warnings();
        if !warnings.is_empty() && rfd::MessageDialog::new()
                .set_title("Open diagram")
                .set_description(format!("{}\n\nContinue?", warnings.join("\n")))
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()
                != rfd::MessageDialogResult::Yes
        {
            return;
        }
        if let Err(error) = self.open_diagram(&path) {
            self.error = Some(format!("Could not open diagram: {error}"));
        }
    }

    pub fn open_diagram(&mut self, path: &Path) -> Result<(), String> {
        self.poll_queries();
        if self.queries.is_running() {
            return Err("Wait for running SQL queries to finish before opening another diagram.".into());
        }
        let diagram = storage::load_diagram(path)?;
        let session = if self.restore_connections {
            if self.path.is_some() {
                self.save_query_session()?;
            }
            let settings_path = self.settings_path.as_ref().map_err(Clone::clone)?;
            storage::query_session_for_diagram(settings_path, path)?
        } else {
            None
        };
        self.replace_diagram(diagram, Some(path.to_path_buf()));
        if let Some(session) = session {
            self.restore_session(session);
        }
        self.record_last_diagram(path);
        Ok(())
    }

    pub fn record_last_diagram(&mut self, path: &Path) {
        if let Err(error) = self.remember_diagram(path) {
            self.error = Some(format!(
                "The diagram was opened or saved, but it could not be remembered for next time: {error}"
            ));
        }
    }

    pub fn save(&mut self, save_as: bool) {
        if let Err(error) = self.save_with_picker(save_as, || {
            rfd::FileDialog::new()
                .add_filter("ER diagram", &["json"])
                .set_file_name("diagram.json")
                .save_file()
        }) {
            self.error = Some(format!("Could not save diagram: {error}"));
        }
    }

    pub fn save_with_picker(
        &mut self,
        save_as: bool,
        pick_path: impl FnOnce() -> Option<PathBuf>,
    ) -> Result<bool, String> {
        let path = if save_as || self.path.is_none() {
            pick_path()
        } else {
            self.path.clone()
        };
        let Some(path) = path else { return Ok(false) };
        self.save_diagram(&path)?;
        Ok(true)
    }

    pub fn confirm_unsaved_diagram(&mut self, action: PendingDiagramAction) -> bool {
        if self.pending_diagram_action.is_some() {
            return true;
        }
        if history::same_diagram_content(&self.diagram, &self.saved_diagram) {
            return false;
        }
        self.pending_diagram_action = Some(action);
        self.pending_save_focus = true;
        true
    }

    pub fn resolve_unsaved_diagram(
        &mut self,
        ctx: &egui::Context,
        save_as: bool,
        pick_path: impl FnOnce() -> Option<PathBuf>,
    ) {
        let Some(action) = self.pending_diagram_action.take() else { return };
        match self.save_with_picker(save_as, pick_path) {
            Ok(true) => match action {
                PendingDiagramAction::Exit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                PendingDiagramAction::New => self.new_diagram(),
                PendingDiagramAction::Open(path) => self.open_selected(path),
            },
            Ok(false) => {}
            Err(error) => self.error = Some(format!("Could not save diagram: {error}")),
        }
    }

    pub fn show_unsaved_diagram_confirmation(&mut self, ctx: &egui::Context) {
        if self.pending_diagram_action.is_none() {
            return;
        }
        let response = egui::Modal::new(egui::Id::unique("unsaved_diagram_confirmation"))
            .show(ctx, |ui| {
                ui.heading("Unsaved diagram");
                ui.label("The diagram has unsaved changes, including physical designs.");
                ui.horizontal(|ui| {
                    let save = ui.button("Save");
                    if self.pending_save_focus {
                        save.request_focus();
                        self.pending_save_focus = false;
                    }
                    let save_as = ui.button("Save As...");
                    let discard = ui.button("Don't Save");
                    let cancel = ui.button("Cancel");
                    (save.clicked(), save_as.clicked(), discard.clicked(), cancel.clicked())
                }).inner
            });
        if response.inner.0 || response.inner.1 {
            self.resolve_unsaved_diagram(ctx, response.inner.1, || {
                rfd::FileDialog::new()
                    .add_filter("ER diagram", &["json"])
                    .set_file_name("diagram.json")
                    .save_file()
            });
        } else if response.inner.2 {
            self.discard_unsaved_diagram(ctx);
        } else if response.inner.3 || response.should_close() {
            self.pending_diagram_action = None;
        }
    }

    pub fn discard_unsaved_diagram(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending_diagram_action.take() else { return };
        if action == PendingDiagramAction::Exit {
            self.discard_close_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let mut warnings = Vec::new();
        if let Some(warning) = self.queries.replacement_warning(self.restore_connections && self.path.is_some()) {
            warnings.push(warning);
        }
        if self.view_diagrams.values().any(|view| view.sql != view.saved_sql) {
            warnings.push("Unsaved view designer SQL will be lost.".to_owned());
        }
        if !warnings.is_empty() && rfd::MessageDialog::new()
            .set_title("Discard other unsaved work?")
            .set_description(format!("{}\n\nContinue?", warnings.join("\n")))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show() != rfd::MessageDialogResult::Yes
        {
            return;
        }
        let result = match action {
            PendingDiagramAction::New => self.new_diagram_with_confirmation(|_| true).map(|_| ()),
            PendingDiagramAction::Open(path) => self.open_diagram(&path),
            PendingDiagramAction::Exit => unreachable!(),
        };
        if let Err(error) = result {
            self.error = Some(format!("Could not replace diagram: {error}"));
        }
    }

    pub fn save_diagram(&mut self, path: &Path) -> Result<(), String> {
        self.sync_all_physical_routes();
        let position = self.zoom.requested_offset.unwrap_or(self.zoom.offset) / self.zoom.scale;
        self.diagram.view = crate::diagram::DiagramView {
            scale: self.zoom.scale,
            position: [position.x, position.y],
        };
        let logical_routes = self.route_cache.snapshot(&self.diagram);
        let columnar_routes = if self.columnar_route_cache.has_geometry() {
            let old_tab = self.active_tab;
            self.active_tab = DesignTab::Columnar;
            let original = self.begin_columnar();
            let routes = self.route_cache.snapshot(&self.diagram);
            self.end_columnar(original);
            self.active_tab = old_tab;
            routes
        } else {
            None
        };
        let mut diagram = self.diagram.clone();
        diagram.logical_routes = logical_routes;
        diagram.columnar_routes = columnar_routes;
        storage::save_diagram(path, &diagram)?;
        self.saved_diagram = self.diagram.clone();
        self.path = Some(path.to_path_buf());
        self.record_last_diagram(path);
        Ok(())
    }
}
