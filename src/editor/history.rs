use super::*;

#[derive(Clone)]
struct Snapshot {
    diagram: Diagram,
    selected: HashSet<u64>,
}

impl Snapshot {
    fn new(editor: &Editor) -> Self {
        Self {
            diagram: editor.diagram.clone(),
            selected: editor.selected_tables.clone(),
        }
    }

    fn same_content(&self, diagram: &Diagram) -> bool {
        self.diagram.next_id == diagram.next_id
            && self.diagram.notation == diagram.notation
            && self.diagram.connection_style == diagram.connection_style
            && self.diagram.tables == diagram.tables
            && self.diagram.relationships == diagram.relationships
            && self.diagram.models == diagram.models
            && self.diagram.columnar_positions == diagram.columnar_positions
    }
}

#[derive(Default)]
pub(super) struct History {
    current: Option<Snapshot>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    group: Option<egui::Id>,
}

impl Editor {
    pub(super) fn reset_history(&mut self) {
        self.history = History {
            current: Some(Snapshot::new(self)),
            ..Default::default()
        };
    }

    fn record_history(&mut self, group: Option<egui::Id>) {
        if let Some(previous) = &mut self.history.current {
            if previous.same_content(&self.diagram) {
                previous.selected = self.selected_tables.clone();
                if group.is_none() {
                    self.history.group = None;
                }
                return;
            }
        }
        let snapshot = Snapshot::new(self);
        if let Some(previous) = self.history.current.take() {
            if group.is_none() || self.history.group != group {
                self.history.undo.push(previous);
            }
            self.history.redo.clear();
            self.history.group = group;
        }
        self.history.current = Some(snapshot);
    }

    pub(super) fn capture_history(&mut self, ctx: &egui::Context) {
        let group = if ctx.egui_wants_keyboard_input() {
            ctx.memory(|memory| memory.focused())
        } else if ctx.input(|input| input.pointer.any_down())
            || (self.history.group == Some(egui::Id::unique("diagram_history_pointer"))
                && ctx.input(|input| input.pointer.any_released()))
        {
            Some(egui::Id::unique("diagram_history_pointer"))
        } else {
            None
        };
        self.record_history(group);
    }

    pub(super) fn capture_toolbar_edit(&mut self) {
        if self
            .history
            .current
            .as_ref()
            .is_some_and(|snapshot| !snapshot.same_content(&self.diagram))
        {
            self.record_history(None);
        }
    }

    fn history_available(&self) -> bool {
        self.import_preview.is_none()
            && self.sqlite_preview.is_none()
            && !self.server.settings_open
            && !self.server.connection_open
            && self.explorer.connect_model.is_none()
            && self.pending_delete.is_none()
            && self.error.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columnar_auto_arrange_is_undoable_without_changing_logical_positions() {
        let (_dir, mut editor) = editor();
        let parent = editor.diagram.add_table();
        let child = editor.diagram.add_table();
        editor.diagram.link_tables(child, parent).unwrap();
        editor.active_tab = DesignTab::Columnar;
        let original = editor.begin_columnar();
        editor.end_columnar(original);
        editor.record_history(None);
        let before = editor.diagram.columnar_positions.clone();
        let logical: Vec<_> = editor.diagram.tables.iter().map(|t| [t.x, t.y]).collect();
        let original = editor.begin_columnar();
        super::super::columnar::arrange(&mut editor.diagram);
        editor.end_columnar(original);
        editor.record_history(None);
        let after = editor.diagram.columnar_positions.clone();
        assert_ne!(before, after);
        editor.undo();
        assert_eq!(editor.diagram.columnar_positions, before);
        editor.redo();
        assert_eq!(editor.diagram.columnar_positions, after);
        assert_eq!(
            editor
                .diagram
                .tables
                .iter()
                .map(|t| [t.x, t.y])
                .collect::<Vec<_>>(),
            logical
        );
    }

    #[test]
    fn connection_style_is_undoable() {
        let (_dir, mut editor) = editor();
        editor.diagram.connection_style = crate::diagram::ConnectionStyle::Straight;
        editor.record_history(None);
        editor.undo();
        assert!(editor.diagram.connection_style == crate::diagram::ConnectionStyle::Orthogonal);
        editor.redo();
        assert!(editor.diagram.connection_style == crate::diagram::ConnectionStyle::Straight);
    }

    #[test]
    fn columnar_moves_undo_without_moving_logical_tables() {
        let (_dir, mut editor) = editor();
        let id = editor.diagram.add_table();
        let logical = [editor.diagram.tables[0].x, editor.diagram.tables[0].y];
        editor.active_tab = DesignTab::Columnar;
        let original = editor.begin_columnar();
        editor.end_columnar(original);
        editor.record_history(None);
        let before = editor.diagram.columnar_positions.clone();
        editor.selected_tables.insert(id);
        let original = editor.begin_columnar();
        editor.move_columnar(Vec2::new(1000.0, 100.0));
        editor.end_columnar(original);
        editor.record_history(None);
        let after = editor.diagram.columnar_positions.clone();
        assert_ne!(before, after);
        editor.undo();
        assert_eq!(editor.diagram.columnar_positions, before);
        editor.redo();
        assert_eq!(editor.diagram.columnar_positions, after);
        assert_eq!(
            [editor.diagram.tables[0].x, editor.diagram.tables[0].y],
            logical
        );
    }

    fn editor() -> (tempfile::TempDir, Editor) {
        let dir = tempfile::tempdir().unwrap();
        let editor = Editor::new(Ok(dir.path().join("settings.json")));
        (dir, editor)
    }

    fn content(editor: &Editor) -> String {
        serde_json::to_string(&editor.diagram).unwrap()
    }

    #[test]
    fn undo_redo_restore_layout_edits_imports_and_deletions() {
        let (_dir, mut editor) = editor();
        let empty = content(&editor);
        let parent = editor.diagram.add_table();
        editor.click_table(parent);
        editor.record_history(None);
        let added = content(&editor);
        let child = editor.diagram.add_table();
        editor.diagram.link_tables(child, parent).unwrap();
        let schema = crate::diagram::models::Schema {
            island_names: vec![],
            tables: editor.diagram.tables.clone(),
            relationships: editor.diagram.relationships.clone(),
        };
        editor
            .diagram
            .models
            .push(crate::diagram::models::ImportedModels {
                name: "Imported model".into(),
                logical: schema.clone(),
                physical: schema,
                physical_dbms: None,
                source: None,
            });
        editor.selected_tables = HashSet::from([parent, child]);
        editor.record_history(None);
        let imported = content(&editor);
        super::super::auto_layout::arrange(&mut editor.diagram, &editor.selected_tables);
        editor.record_history(None);
        let layout = content(&editor);
        editor.diagram.tables[0].name = "renamed".into();
        editor.diagram.tables[0].columns[0].nullable = true;
        editor.diagram.tables[0].header_color = [1, 2, 3];
        editor.diagram.notation = crate::diagram::Notation::Idef1x;
        editor.record_history(None);
        let edited = content(&editor);
        editor.selected_tables = HashSet::from([parent]);
        editor.request_delete();
        editor.confirm_delete();
        editor.record_history(None);
        let deleted = content(&editor);
        for expected in [&edited, &layout, &imported, &added, &empty] {
            editor.undo();
            assert_eq!(&content(&editor), expected);
            editor.diagram.validate().unwrap();
        }
        for expected in [&added, &imported, &layout, &edited, &deleted] {
            editor.redo();
            assert_eq!(&content(&editor), expected);
        }
    }

    #[test]
    fn continuous_edits_group_and_new_edits_clear_redo() {
        let (_dir, mut editor) = editor();
        let id = editor.diagram.add_table();
        editor.click_table(id);
        editor.reset_history();
        let original = content(&editor);
        let group = Some(egui::Id::unique("drag"));
        for _ in 0..5 {
            editor.diagram.tables[0].x += 10.0;
            editor.record_history(group);
        }
        editor.record_history(None);
        assert_eq!(editor.history.undo.len(), 1);
        editor.undo();
        assert_eq!(content(&editor), original);
        assert!(!editor.history.redo.is_empty());
        editor.diagram.tables[0].name = "new edit".into();
        editor.record_history(None);
        assert!(editor.history.redo.is_empty());
    }

    #[test]
    fn canvas_drag_is_one_undo_action_through_pointer_events() {
        let (_dir, mut editor) = editor();
        let id = editor.diagram.add_table();
        editor.diagram.tables[0].x = 100.0;
        editor.diagram.tables[0].y = 100.0;
        editor.click_table(id);
        editor.reset_history();
        let original = content(&editor);
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| {
            let _ = crate::editor::test_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
                    events,
                    ..Default::default()
                },
                |root| {
                    let ctx_owned = root.ctx().clone();
                    let ctx = &ctx_owned;
                    editor.capture_history(ctx);
                    egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
                    editor.capture_history(ctx);
                },
            );
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![]);
        let start = Pos2::new(130.0, 120.0);
        frame(
            &mut editor,
            vec![egui::Event::PointerMoved(start), button(start, true)],
        );
        for step in 1..=5 {
            frame(
                &mut editor,
                vec![egui::Event::PointerMoved(
                    start + Vec2::splat(10.0 * step as f32),
                )],
            );
        }
        frame(&mut editor, vec![button(start + Vec2::splat(50.0), false)]);
        assert_eq!(editor.history.undo.len(), 1);
        assert_eq!(editor.diagram.tables[0].x, 150.0);
        editor.undo();
        assert_eq!(content(&editor), original);
        editor.redo();
        assert_eq!(editor.diagram.tables[0].x, 150.0);
    }

    #[test]
    fn toolbar_actions_do_not_merge_with_a_focused_text_session() {
        let (_dir, mut editor) = editor();
        editor.diagram.add_table();
        editor.reset_history();
        editor.diagram.tables[0].name = "renamed".into();
        editor.record_history(Some(egui::Id::unique("table_name")));
        editor.diagram.tables[0].header_color = [1, 2, 3];
        editor.capture_toolbar_edit();
        assert_eq!(editor.history.undo.len(), 2);
        editor.undo();
        assert_eq!(editor.diagram.tables[0].name, "renamed");
        assert_eq!(editor.diagram.tables[0].header_color, DEFAULT_HEADER_COLOR);
    }

    #[test]
    fn selection_view_and_saving_do_not_create_edits_or_clear_redo() {
        let (dir, mut editor) = editor();
        let id = editor.diagram.add_table();
        editor.record_history(None);
        editor.undo();
        editor.zoom.scale = 2.0;
        editor.diagram.view.scale = 2.0;
        editor.selected_tables.clear();
        editor.record_history(None);
        assert!(editor.history.undo.is_empty());
        assert_eq!(editor.history.redo.len(), 1);
        editor.redo();
        assert_eq!(editor.diagram.tables[0].id, id);
        assert_eq!(editor.diagram.view.scale, 2.0);
        assert_eq!(editor.zoom.scale, 2.0);
        editor
            .save_diagram(&dir.path().join("diagram.json"))
            .unwrap();
        editor.record_history(None);
        assert_eq!(editor.history.undo.len(), 1);
    }

    #[test]
    fn opening_a_diagram_resets_both_history_stacks() {
        let (dir, mut editor) = editor();
        editor.diagram.add_table();
        editor.record_history(None);
        let path = dir.path().join("other.json");
        crate::storage::save_diagram(&path, &Diagram::new()).unwrap();
        editor.open_diagram(&path).unwrap();
        assert!(editor.history.undo.is_empty());
        assert!(editor.history.redo.is_empty());
        editor.record_history(None);
        assert!(editor.history.undo.is_empty());
    }

    #[test]
    fn shortcuts_undo_redo_and_leave_focused_text_alone() {
        let (_dir, mut editor) = editor();
        editor.diagram.add_table();
        editor.record_history(None);
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, key, shift, focus: bool| {
            let modifiers = egui::Modifiers {
                ctrl: true,
                command: true,
                shift,
                ..Default::default()
            };
            let _ = crate::editor::test_frame(
                &ctx,
                egui::RawInput {
                    events: vec![
                        egui::Event::ModifiersChanged(modifiers),
                        egui::Event::Key {
                            key,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers,
                        },
                    ],
                    ..Default::default()
                },
                |root| {
                    let ctx_owned = root.ctx().clone();
                    let ctx = &ctx_owned;
                    if focus {
                        egui::CentralPanel::default().show(root, |ui| {
                            let mut text = String::new();
                            ui.text_edit_singleline(&mut text).request_focus();
                        });
                    }
                    editor.history_shortcuts(ctx);
                },
            );
        };
        frame(&mut editor, egui::Key::Z, false, false);
        assert!(editor.diagram.tables.is_empty());
        frame(&mut editor, egui::Key::Y, false, false);
        assert_eq!(editor.diagram.tables.len(), 1);
        frame(&mut editor, egui::Key::Z, false, false);
        frame(&mut editor, egui::Key::Z, true, false);
        assert_eq!(editor.diagram.tables.len(), 1);
        frame(&mut editor, egui::Key::Z, false, true);
        assert_eq!(editor.diagram.tables.len(), 1);
    }
}

impl Editor {
    fn restore_snapshot(&mut self, snapshot: Snapshot) {
        let view = self.diagram.view;
        self.diagram = snapshot.diagram;
        self.diagram.view = view;
        self.selected_tables = snapshot.selected;
        self.selected_tables
            .retain(|id| self.diagram.tables.iter().any(|table| table.id == *id));
        self.selected = if self.selected_tables.len() == 1 {
            self.selected_tables.iter().next().copied()
        } else {
            None
        };
        self.selection_start = None;
        self.link_source = None;
        self.hand_dragging = false;
        self.relationship_source = None;
        self.relationship_target_table = None;
        self.relationship_target_column = None;
        self.history.current = Some(Snapshot::new(self));
        self.history.group = None;
    }

    fn undo(&mut self) {
        self.record_history(None);
        if let Some(snapshot) = self.history.undo.pop() {
            self.history.redo.push(Snapshot::new(self));
            self.restore_snapshot(snapshot);
        }
    }

    fn redo(&mut self) {
        self.record_history(None);
        if let Some(snapshot) = self.history.redo.pop() {
            self.history.undo.push(Snapshot::new(self));
            self.restore_snapshot(snapshot);
        }
    }

    pub(super) fn history_buttons(&mut self, ui: &mut egui::Ui) {
        let available = self.history_available();
        if ui
            .add_enabled(
                available && !self.history.undo.is_empty(),
                egui::Button::new("Undo"),
            )
            .on_hover_text("Undo (Ctrl+Z)")
            .clicked()
        {
            self.undo();
        }
        if ui
            .add_enabled(
                available && !self.history.redo.is_empty(),
                egui::Button::new("Redo"),
            )
            .on_hover_text("Redo (Ctrl+Y or Ctrl+Shift+Z)")
            .clicked()
        {
            self.redo();
        }
    }

    pub(super) fn history_shortcuts(&mut self, ctx: &egui::Context) {
        if !self.history_available()
            || ctx.egui_wants_keyboard_input()
            || ctx.input(|input| input.pointer.any_down())
        {
            return;
        }
        let (undo, redo) = ctx.input_mut(|input| {
            let redo = input.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::Z,
            ) || input.consume_key(egui::Modifiers::COMMAND, egui::Key::Y);
            let undo = input.consume_key(egui::Modifiers::COMMAND, egui::Key::Z);
            (undo, redo)
        });
        if redo {
            self.redo();
            ctx.request_repaint();
        } else if undo {
            self.undo();
            ctx.request_repaint();
        }
    }
}
