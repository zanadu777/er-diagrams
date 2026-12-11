use super::*;

impl Editor {
    pub fn request_delete(&mut self) {
        let ids: HashSet<_> = self
            .diagram
            .tables
            .iter()
            .filter(|table| self.selected_tables.contains(&table.id))
            .map(|table| table.id)
            .collect();
        if !ids.is_empty() && self.pending_delete.is_none() {
            self.pending_delete = Some(ids);
            self.pending_delete_logical_model = None;
            self.selection_start = None;
            self.hand_dragging = false;
        }
    }
}

impl Editor {
    pub fn handle_delete_key(&mut self, ctx: &egui::Context) {
        if self.import_preview.is_none()
            && self.database_preview.is_none()
            && !self.server.settings_open
            && !self.server.connection_open
            && self.error.is_none()
            && self.pending_delete.is_none()
            && !ctx.egui_wants_keyboard_input()
            && ctx.input(|input| input.key_pressed(egui::Key::Delete))
        {
            self.request_delete();
        }
    }

    pub fn confirm_delete(&mut self) {
        let Some(ids) = self.pending_delete.take() else {
            return;
        };
        if let Some(model) = self.pending_delete_logical_model.take() {
            let Some(model) = self.diagram.models.get_mut(model) else {
                self.error = Some("The logical model no longer exists.".into());
                return;
            };
            model.logical.tables.retain(|table| !ids.contains(&table.id));
            model.logical.relationships.retain(|link|
                !ids.contains(&link.from_table) && !ids.contains(&link.to_table));
            model.logical.island_names.retain(|island| !island.tables.iter().any(|id| ids.contains(id)));
            self.clear_explorer_selection();
            return;
        }
        self.diagram.tables.retain(|table| !ids.contains(&table.id));
        self.diagram
            .relationships
            .retain(|link| !ids.contains(&link.from_table) && !ids.contains(&link.to_table));
        self.selected_tables.retain(|id| !ids.contains(id));
        self.selected = if self.selected_tables.len() == 1 {
            self.selected_tables.iter().next().copied()
        } else {
            None
        };
        self.link_source = None;
        self.relationship_source = None;
        self.relationship_target_table = None;
        self.relationship_target_column = None;
        self.selection_start = None;
        self.hand_dragging = false;
    }

    pub fn show_delete_confirmation(&mut self, ctx: &egui::Context) {
        let Some(ids) = &self.pending_delete else {
            return;
        };
        let response =
            egui::Modal::new(egui::Id::unique("delete_tables_confirmation")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.heading(format!("Delete {} selected table(s)?", ids.len()));
                ui.label("Their relationships will also be removed.");
                let tables = if let Some(index) = self.pending_delete_logical_model {
                    if let Some(model) = self.diagram.models.get(index) {
                        ui.label(format!("Logical model: {}", model.name));
                        model.logical.tables.as_slice()
                    } else { &[] }
                } else { self.diagram.tables.as_slice() };
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for table in tables {
                            if ids.contains(&table.id) {
                                ui.label(&table.name);
                            }
                        }
                    });
                ui.horizontal(|ui| {
                    let cancel = ui.button("Cancel").clicked();
                    let confirm = ui.button("Delete tables").clicked();
                    (confirm, cancel)
                })
                .inner
            });
        if response.inner.0 {
            self.confirm_delete();
        } else if response.inner.1 || response.should_close() {
            self.pending_delete = None;
            self.pending_delete_logical_model = None;
        }
    }
}
