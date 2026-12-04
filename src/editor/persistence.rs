use super::*;
use crate::storage;
use std::path::Path;

impl Editor {
    pub(super) fn restore_last_diagram(&mut self) -> Result<(), String> {
        let settings_path = self.settings_path.as_ref().map_err(Clone::clone)?;
        self.key_style = storage::key_style(settings_path)?;
        if let Some(path) = storage::last_diagram(settings_path)? {
            self.load_diagram(&path)?;
        }
        Ok(())
    }

    fn load_diagram(&mut self, path: &Path) -> Result<(), String> {
        self.queries.poll();
        if self.queries.is_running() {
            return Err("Wait for running SQL queries to finish before opening another diagram.".into());
        }
        self.diagram = storage::load_diagram(path)?;
        if self.diagram.models.is_empty() && !self.diagram.tables.is_empty() {
            let schema = crate::diagram::models::Schema {
                island_names: vec![],
                tables: self.diagram.tables.clone(),
                relationships: self.diagram.relationships.clone(),
            };
            self.diagram.models.push(crate::diagram::models::ImportedModels {
                name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                logical: schema.clone(),
                physical: schema,
                physical_dbms: None,
                source: None,
            });
        }
        self.path = Some(path.to_path_buf());
        self.selected = None;
        self.selected_tables.clear();
        self.selection_start = None;
        self.relationship_source = None;
        self.relationship_target_table = None;
        self.relationship_target_column = None;
        self.link_source = None;
        self.import_preview = None;
        self.sqlite_preview = None;
        self.server.cancel_connection();
        self.zoom = super::zoom::ZoomState::default();
        self.zoom.scale = self.diagram.view.scale;
        self.zoom.requested_offset = Some(Vec2::from(self.diagram.view.position) * self.zoom.scale);
        self.hand_dragging = false;
        self.pending_delete = None;
        self.explorer = super::explorer::Explorer::default();
        self.queries.clear();
        self.active_tab = DesignTab::Logical;
        self.columnar_drag_remainder = 0.0;
        self.reset_history();
        Ok(())
    }

    fn remember_diagram(&self, path: &Path) -> Result<(), String> {
        let settings_path = self.settings_path.as_ref().map_err(Clone::clone)?;
        storage::remember_diagram(settings_path, path)
    }

    pub(super) fn open(&mut self) {
        self.queries.poll();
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
        if (!self.diagram.tables.is_empty() || self.queries.has_work())
            && rfd::MessageDialog::new()
                .set_title("Open diagram")
                .set_description("Opening a diagram replaces the current work, discards query text, and closes query connections (rolling back any open transactions). Continue?")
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

    pub(super) fn open_diagram(&mut self, path: &Path) -> Result<(), String> {
        self.load_diagram(path)?;
        self.record_last_diagram(path);
        Ok(())
    }

    fn record_last_diagram(&mut self, path: &Path) {
        if let Err(error) = self.remember_diagram(path) {
            self.error = Some(format!(
                "The diagram was opened or saved, but it could not be remembered for next time: {error}"
            ));
        }
    }

    pub(super) fn save(&mut self, save_as: bool) {
        let path = if save_as || self.path.is_none() {
            rfd::FileDialog::new()
                .add_filter("ER diagram", &["json"])
                .set_file_name("diagram.json")
                .save_file()
        } else {
            self.path.clone()
        };
        let Some(path) = path else { return };
        if let Err(error) = self.save_diagram(&path) {
            self.error = Some(format!("Could not save diagram: {error}"));
        }
    }

    pub(super) fn save_diagram(&mut self, path: &Path) -> Result<(), String> {
        let position = self.zoom.requested_offset.unwrap_or(self.zoom.offset) / self.zoom.scale;
        self.diagram.view = crate::diagram::DiagramView {
            scale: self.zoom.scale,
            position: [position.x, position.y],
        };
        storage::save_diagram(path, &self.diagram)?;
        self.path = Some(path.to_path_buf());
        self.record_last_diagram(path);
        Ok(())
    }
}

#[cfg(test)]
mod view_tests {
    use super::*;

    #[test]
    fn legacy_diagrams_get_explorer_snapshots_without_an_invented_source() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.json");
        let mut diagram = Diagram::new();
        diagram.add_table();
        let mut json = serde_json::to_value(&diagram).unwrap();
        json.as_object_mut().unwrap().remove("models");
        std::fs::write(&path, json.to_string()).unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.open_diagram(&path).unwrap();
        let model = &editor.diagram.models[0];
        assert_eq!(model.name, "legacy");
        assert!(model.source.is_none());
        assert!(model.logical == model.physical);
        assert!(model.logical.tables == diagram.tables);
        assert!(editor.diagram.tables == diagram.tables);
        editor.diagram.validate().unwrap();
    }

    #[test]
    fn key_style_survives_restart_and_loading_other_diagrams() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.json");
        storage::remember_key_style(&settings, storage::KeyStyle::Icon).unwrap();
        let mut editor = Editor::new(Ok(settings.clone()));
        assert_eq!(editor.key_style, storage::KeyStyle::Icon);
        let path = dir.path().join("diagram.json");
        editor.save_diagram(&path).unwrap();
        editor.load_diagram(&path).unwrap();
        assert_eq!(editor.key_style, storage::KeyStyle::Icon);
        let restored = Editor::new(Ok(settings));
        assert_eq!(restored.key_style, storage::KeyStyle::Icon);
    }

    #[test]
    fn saving_restores_zoom_and_pending_pan_with_last_diagram() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.json");
        let path = dir.path().join("diagram.json");
        let mut editor = Editor::new(Ok(settings.clone()));
        editor.diagram.add_table();
        editor.zoom.scale = 2.0;
        editor.zoom.offset = Vec2::new(20.0, 30.0);
        editor.zoom.requested_offset = Some(Vec2::new(400.0, 300.0));
        editor.save_diagram(&path).unwrap();
        let mut restored = Editor::new(Ok(settings));
        assert_eq!(restored.zoom.scale, 2.0);
        assert_eq!(
            restored.zoom.requested_offset,
            Some(Vec2::new(400.0, 300.0))
        );
        let ctx = egui::Context::default();
        let _ = crate::editor::test_frame(&ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| restored.canvas(ui));
            },
        );
        assert_eq!(restored.zoom.offset, Vec2::new(400.0, 300.0));
        assert_eq!(restored.zoom.scale, 2.0);
    }

    #[test]
    fn legacy_files_reset_view_and_invalid_views_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("diagram.json");
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        let mut json = serde_json::to_value(Diagram::new()).unwrap();
        json.as_object_mut().unwrap().remove("view");
        std::fs::write(&path, json.to_string()).unwrap();
        editor.zoom.scale = 4.0;
        editor.load_diagram(&path).unwrap();
        assert_eq!(editor.zoom.scale, 1.0);
        assert_eq!(editor.zoom.requested_offset, Some(Vec2::ZERO));
        for view in [
            serde_json::json!({"scale": 0.0, "position": [0.0, 0.0]}),
            serde_json::json!({"scale": 1.0, "position": [-1.0, 0.0]}),
        ] {
            json["view"] = view;
            std::fs::write(&path, json.to_string()).unwrap();
            assert!(editor.load_diagram(&path).is_err());
        }
    }
}
