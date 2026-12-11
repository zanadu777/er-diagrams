use super::*;

impl Editor {
    pub fn open_physical(&mut self, model: usize, physical: usize) {
        if self.diagram.models.get(model).and_then(|m| m.physical_models.get(physical)).is_none() {
            return;
        }

        self.ensure_physical(model, physical);
        self.active_tab = DesignTab::Physical(model, physical);
    }

    pub fn open_physical_columnar(&mut self, model: usize, physical: usize) {
        if self.diagram.models.get(model).and_then(|m| m.physical_models.get(physical)).is_none() {
            return;
        }
        self.ensure_physical_columnar(model, physical);
        self.active_tab = DesignTab::PhysicalColumnar(model, physical);
    }

    pub fn physical_editor_mut(&mut self, model: usize, physical: usize, columnar: bool) -> Option<&mut Editor> {
        if columnar {
            self.physical_columnar_editors.get_mut(&(model, physical)).map(|child| &mut **child)
        } else {
            self.physical_editors.get_mut(&(model, physical)).map(|child| &mut **child)
        }
    }

    pub fn ensure_physical_editor(&mut self, model: usize, physical: usize, columnar: bool) {
        if columnar { self.ensure_physical_columnar(model, physical) } else { self.ensure_physical(model, physical) }
    }

    pub fn sync_physical_editor(&mut self, model: usize, physical: usize, columnar: bool) {
        if columnar { self.sync_physical_columnar(model, physical) } else { self.sync_physical(model, physical, false) }
    }

    fn new_physical_child(&self, source: &crate::diagram::models::PhysicalModel) -> Editor {
        let mut child = Editor::with_registry(Err(String::new()), self.registry.clone(), false);
        child.native_types = true;
        child.physical_dbms = source.dbms;
        child.key_style = self.key_style;
        child.identifier_quoting = self.identifier_quoting;
        child.diagram.tables = source.schema.tables.clone();
        child.diagram.relationships = source.schema.relationships.clone();
        let next_id = child.diagram.tables.iter()
            .flat_map(|t| std::iter::once(t.id).chain(t.columns.iter().map(|c| c.id)))
            .chain(child.diagram.relationships.iter().map(|r| r.id))
            .max().unwrap_or(0).saturating_add(1);
        child.diagram.next_id = source.presentation.next_id.unwrap_or(next_id).max(next_id);
        child.diagram.notation = source.presentation.notation;
        child.diagram.connection_style = source.presentation.connection_style;
        child
    }

    pub fn ensure_physical_columnar(&mut self, model: usize, physical: usize) {
        let Some(source) = self.diagram.models.get(model).and_then(|m| m.physical_models.get(physical)) else {
            return;
        };
        let changed = self.physical_columnar_editors.get(&(model, physical)).is_none_or(|child| {
            child.diagram.tables != source.schema.tables
                || child.diagram.relationships != source.schema.relationships
                || child.diagram.notation != source.presentation.notation
                || child.diagram.connection_style != source.presentation.connection_style
                || child.diagram.columnar_positions != source.presentation.columnar_positions
                || source.presentation.next_id.is_some_and(|id| id != child.diagram.next_id)
        });
        if !changed {
            if let Some(child) = self.physical_columnar_editors.get_mut(&(model, physical)) {
                child.identifier_quoting = self.identifier_quoting;
            }
            return;
        }
        let mut child = self.new_physical_child(source);
        child.active_tab = DesignTab::Columnar;
        child.diagram.columnar_positions = source.presentation.columnar_positions.clone();
        let view = source.presentation.columnar_view.unwrap_or_default();
        child.diagram.view = view;
        child.zoom.scale = view.scale;
        child.zoom.requested_offset = Some(Vec2::from(view.position) * child.zoom.scale);
        let unplaced = !child.diagram.tables.is_empty()
            && child.diagram.tables.iter().all(|t| !child.diagram.columnar_positions.contains_key(&t.id));
        if unplaced {
            child.diagram.columnar_positions.clear();
            let original = child.begin_columnar();
            columnar::arrange(&mut child.diagram);
            child.end_columnar(original);
            child.columnar_route_cache = routing::RouteCache::default();
        }
        child.reset_history();
        self.physical_columnar_editors.insert((model, physical), Box::new(child));
        if unplaced {
            self.sync_physical_columnar(model, physical);
        }
    }

    pub fn sync_physical_columnar(&mut self, model: usize, physical: usize) {
        let Some(child) = self.physical_columnar_editors.get_mut(&(model, physical)) else { return };
        let Some(target) = self.diagram.models.get_mut(model).and_then(|m| m.physical_models.get_mut(physical)) else { return };
        if target.schema.tables != child.diagram.tables {
            let table_ids: HashSet<_> = child.diagram.tables.iter().map(|t| t.id).collect();
            target.schema.island_names.retain(|entry| entry.tables.iter().all(|id| table_ids.contains(id)));
            target.schema.tables.clone_from(&child.diagram.tables);
        }
        if target.schema.relationships != child.diagram.relationships {
            target.schema.relationships.clone_from(&child.diagram.relationships);
        }
        if target.presentation.columnar_positions != child.diagram.columnar_positions {
            target.presentation.columnar_positions.clone_from(&child.diagram.columnar_positions);
        }
        let offset = child.zoom.requested_offset.unwrap_or(child.zoom.offset) / child.zoom.scale;
        target.presentation.columnar_view = Some(crate::diagram::DiagramView {
            scale: child.zoom.scale,
            position: [offset.x, offset.y],
        });
        target.presentation.notation = child.diagram.notation;
        target.presentation.connection_style = child.diagram.connection_style;
        target.presentation.next_id = Some(child.diagram.next_id);
        // Keep the regular physical editor current so its next sync cannot overwrite these edits.
        if self.physical_editors.contains_key(&(model, physical)) {
            self.ensure_physical(model, physical);
        }
    }

    pub fn ensure_physical(&mut self, model: usize, physical: usize) {
        let Some(source) = self.diagram.models.get(model).and_then(|m| m.physical_models.get(physical)) else {
            return;
        };
        let changed = self.physical_editors.get(&(model, physical)).is_none_or(|child| {
            child.diagram.tables != source.schema.tables
                || child.diagram.relationships != source.schema.relationships
                || child.diagram.notation != source.presentation.notation
                || child.diagram.connection_style != source.presentation.connection_style
                || source.presentation.next_id.is_some_and(|id| id != child.diagram.next_id)
        });
        if !changed {
            if let Some(child) = self.physical_editors.get_mut(&(model, physical)) {
                child.identifier_quoting = self.identifier_quoting;
            }
            return;
        }
        let mut child = self.new_physical_child(source);
        child.diagram.view = source.presentation.view;
        child.zoom.scale = source.presentation.view.scale;
        child.zoom.requested_offset = Some(Vec2::from(source.presentation.view.position) * child.zoom.scale);
        child.route_cache = routing::RouteCache::restore(source.presentation.routes.clone());
        // Imported tables arrive without positions. Arrange whenever the stored layout is still
        // stacked, regardless of which path (inspector, scripting, refresh, Show full) first opened it.
        let stacked = child.diagram.tables.len() > 1
            && child.diagram.tables.iter().all(|t| [t.x, t.y] == [child.diagram.tables[0].x, child.diagram.tables[0].y]);
        if stacked {
            auto_layout::arrange(&mut child.diagram, &HashSet::new());
            child.route_cache = routing::RouteCache::default();
        }
        child.reset_history();
        self.physical_editors.insert((model, physical), Box::new(child));
        if stacked {
            self.sync_physical(model, physical, true);
        }
    }

    pub fn sync_physical(&mut self, model: usize, physical: usize, routes: bool) {
        let Some(child) = self.physical_editors.get_mut(&(model, physical)) else { return };
        let Some(target) = self.diagram.models.get_mut(model).and_then(|m| m.physical_models.get_mut(physical)) else { return };
        if target.schema.tables != child.diagram.tables {
            let table_ids: HashSet<_> = child.diagram.tables.iter().map(|t| t.id).collect();
            target.schema.island_names.retain(|entry| entry.tables.iter().all(|id| table_ids.contains(id)));
            target.schema.tables.clone_from(&child.diagram.tables);
        }
        if target.schema.relationships != child.diagram.relationships {
            target.schema.relationships.clone_from(&child.diagram.relationships);
        }
        let offset = child.zoom.requested_offset.unwrap_or(child.zoom.offset) / child.zoom.scale;
        target.presentation.view = crate::diagram::DiagramView {
            scale: child.zoom.scale,
            position: [offset.x, offset.y],
        };
        target.presentation.notation = child.diagram.notation;
        target.presentation.connection_style = child.diagram.connection_style;
        target.presentation.next_id = Some(child.diagram.next_id);
        if routes {
            target.presentation.routes = child.route_cache.snapshot(&child.diagram);
        }
        if self.physical_columnar_editors.contains_key(&(model, physical)) {
            self.ensure_physical_columnar(model, physical);
        }
    }

    pub fn sync_all_physical_routes(&mut self) {
        let keys: Vec<_> = self.physical_editors.keys().copied().collect();
        for (model, physical) in keys {
            self.ensure_physical(model, physical);
            self.sync_physical(model, physical, true);
        }
    }

    pub fn physical_toolbar(&mut self, ui: &mut egui::Ui, model: usize, physical: usize, columnar: bool) {
        self.ensure_physical_editor(model, physical, columnar);
        let removed = if columnar { self.physical_columnar_editors.remove(&(model, physical)) } else { self.physical_editors.remove(&(model, physical)) };
        let Some(mut child) = removed else { return };
        let mut save = false;
        let mut save_as = false;
        let mut open = false;
        let mut history_action = (false, false);
        ui.horizontal(|ui| {
            ui.label("Tools:");
            for (tool, label) in [(Tool::Select, "Select"), (Tool::Link, "Link"), (Tool::Hand, "Hand")] {
                if ui.selectable_label(child.tool == tool, label).clicked() { child.set_tool(tool); }
            }
            ui.separator();
            if ui.button("+ Add table").clicked() {
                child.set_tool(Tool::Select);
                let id = child.diagram.add_table();
                let native = child.physical_dbms.and_then(|dbms| child.registry.get(dbms).default_key_type());
                if let Some(native) = native {
                    if let Some(table) = child.diagram.tables.iter_mut().find(|table| table.id == id) {
                        table.columns[0].data_type = native.into();
                    }
                }
                child.click_table(id);
            }
            if ui.button("Open...").clicked() { open = true; }
            if ui.button("Save").clicked() { save = true; }
            if ui.button("Save as...").clicked() { save_as = true; }
            ui.separator();
            ui.add_enabled_ui(child.pending_delete.is_none(), |ui| {
                history_action = self.history_controls(ui);
            });
            ui.separator();
            ui.label("Notation:");
            egui::ComboBox::from_id_salt("physical_notation")
                .selected_text(match child.diagram.notation {
                    crate::diagram::Notation::Idef1x => "IDEF1X",
                    crate::diagram::Notation::CrowsFoot => "Crow's Foot",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut child.diagram.notation, crate::diagram::Notation::Idef1x, "IDEF1X");
                    ui.selectable_value(&mut child.diagram.notation, crate::diagram::Notation::CrowsFoot, "Crow's Foot");
                });
            ui.separator();
            ui.label("Connections:");
            notation::connection_style_selector(ui, &mut child.diagram.connection_style);
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Header color:");
            for (name, color) in HEADER_PALETTE {
                let fill = Color32::from_rgb(color[0], color[1], color[2]);
                let active = !child.selected_tables.is_empty()
                    && child.diagram.tables.iter()
                        .filter(|table| child.selected_tables.contains(&table.id))
                        .all(|table| table.header_color == color);
                if ui.add_enabled(!child.selected_tables.is_empty(), egui::Button::new("").fill(fill)
                    .stroke(Stroke::new(if active { 2.0_f32 } else { 1.0_f32 }, Color32::from_gray(100)))
                    .min_size(Vec2::new(22.0, 20.0))).on_hover_text(name).clicked() {
                    child.diagram.set_header_color(&child.selected_tables, color);
                }
            }
        });
        let positions = child.begin_columnar();
        layout::toolbar(ui, &mut child.diagram, &child.selected_tables, columnar);
        child.end_columnar(positions);
        if columnar {
            self.physical_columnar_editors.insert((model, physical), child);
        } else {
            self.physical_editors.insert((model, physical), child);
        }
        self.sync_physical_editor(model, physical, columnar);
        if history_action.0 { self.undo(); }
        if history_action.1 { self.redo(); }
        if open { self.open(); }
        if save { self.save(false); }
        if save_as { self.save(true); }
    }

    pub fn show_physical(&mut self, root: &mut egui::Ui, model: usize, physical: usize, columnar: bool) {
        self.ensure_physical_editor(model, physical, columnar);
        let blocked = self.import_preview.is_some() || self.database_preview.is_some()
            || self.server.settings_open || self.server.connection_open || self.explorer.has_pending_dialog()
            || self.pending_delete.is_some() || self.error.is_some();
        if self.physical_editor_mut(model, physical, columnar).is_none() {
            self.select_open_tab();
            return;
        }
        root.push_id(("physical_design", model, physical, columnar), |root| {
            self.show_inspector_panel(root);
            let editors = if columnar { &mut self.physical_columnar_editors } else { &mut self.physical_editors };
            if let Some(child) = editors.get_mut(&(model, physical)) {
                child.key_style = self.key_style;
                let selection = (child.selected_tables.clone(), child.selected_relationship);
                child.show_design_canvas(root);
                if selection != (child.selected_tables.clone(), child.selected_relationship) {
                    self.clear_explorer_selection();
                }
            }
        });
        let editors = if columnar { &mut self.physical_columnar_editors } else { &mut self.physical_editors };
        let Some(child) = editors.get_mut(&(model, physical)) else { return };
        child.key_style = self.key_style;
        let ctx = root.ctx();
        if !blocked { child.handle_delete_key(ctx); }
        child.show_delete_confirmation(ctx);
        if let Some(error) = child.error.take() { self.error = Some(error); }
        self.sync_physical_editor(model, physical, columnar);
    }
}
