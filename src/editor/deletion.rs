use super::*;

impl Editor {
    pub(super) fn request_delete(&mut self) {
        let ids: HashSet<_> = self
            .diagram
            .tables
            .iter()
            .filter(|table| self.selected_tables.contains(&table.id))
            .map(|table| table.id)
            .collect();
        if !ids.is_empty() && self.pending_delete.is_none() {
            self.pending_delete = Some(ids);
            self.selection_start = None;
            self.hand_dragging = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delete_key_requires_confirmation_and_cancel_preserves_diagram() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        let first = editor.diagram.add_table();
        let second = editor.diagram.add_table();
        let survivor = editor.diagram.add_table();
        editor.diagram.link_tables(second, first).unwrap();
        editor.diagram.link_tables(survivor, first).unwrap();
        editor.diagram.link_tables(survivor, survivor).unwrap();
        editor.selected_tables = HashSet::from([first, second]);
        let before = serde_json::to_string(&editor.diagram).unwrap();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| {
            crate::editor::test_frame(&ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                    events,
                    ..Default::default()
                },
                |root| {
                    let ctx_owned = root.ctx().clone();
                    let ctx = &ctx_owned;
                    egui::CentralPanel::default().show(root, |_| {});
                    editor.handle_delete_key(ctx);
                    editor.show_delete_confirmation(ctx);
                },
            )
        };
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(&mut editor, vec![key(egui::Key::Delete)]);
        assert_eq!(editor.pending_delete, Some(HashSet::from([first, second])));
        assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
        let _ = frame(&mut editor, vec![key(egui::Key::Escape)]);
        assert!(editor.pending_delete.is_none());
        assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
        editor.request_delete();
        let output = frame(&mut editor, vec![]);
        let position = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == "Delete tables" => {
                    Some(text.pos + text.galley.size() / 2.0)
                }
                _ => None,
            })
            .unwrap();
        let button = |pressed| egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(
            &mut editor,
            vec![egui::Event::PointerMoved(position), button(true)],
        );
        let _ = frame(&mut editor, vec![button(false)]);
        assert!(editor.pending_delete.is_none());
        assert_eq!(editor.diagram.tables.len(), 1);
        assert_eq!(editor.diagram.tables[0].id, survivor);
        assert_eq!(editor.diagram.relationships.len(), 1);
        assert_eq!(editor.diagram.relationships[0].to_table, survivor);
        assert!(editor.selected_tables.is_empty());
        assert!(editor.selected.is_none());
        editor.diagram.validate().unwrap();
    }

    #[test]
    fn delete_does_not_remove_tables_when_editing_text() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        let id = editor.diagram.add_table();
        editor.click_table(id);
        let ctx = egui::Context::default();
        let mut text = "table name".to_owned();
        for _ in 0..2 {
            let _ = crate::editor::test_frame(&ctx,
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key: egui::Key::Delete,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                },
                |root| {
                    let ctx_owned = root.ctx().clone();
                    let ctx = &ctx_owned;
                    egui::CentralPanel::default().show(root, |ui| {
                        ui.text_edit_singleline(&mut text).request_focus();
                    });
                    editor.handle_delete_key(ctx);
                },
            );
        }
        assert!(editor.pending_delete.is_none());
        assert_eq!(editor.diagram.tables.len(), 1);
    }
}

impl Editor {
    pub(super) fn handle_delete_key(&mut self, ctx: &egui::Context) {
        if self.import_preview.is_none()
            && self.sqlite_preview.is_none()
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

    pub(super) fn confirm_delete(&mut self) {
        let Some(ids) = self.pending_delete.take() else {
            return;
        };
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

    pub(super) fn show_delete_confirmation(&mut self, ctx: &egui::Context) {
        let Some(ids) = &self.pending_delete else {
            return;
        };
        let response =
            egui::Modal::new(egui::Id::unique("delete_tables_confirmation")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.heading(format!("Delete {} selected table(s)?", ids.len()));
                ui.label("Their relationships will also be removed. This cannot be undone.");
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for table in &self.diagram.tables {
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
        }
    }
}
