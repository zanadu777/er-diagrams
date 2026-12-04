use super::*;
use std::collections::HashMap;

#[derive(Clone, Copy)]
enum LookupDirection {
    Either,
    Independent,
    Dependent,
}

impl Editor {
    pub(super) fn apply_selection(&mut self, selected: HashSet<u64>) {
        self.clear_explorer_selection();
        self.set_tool(Tool::Select);
        self.selected_tables = selected;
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
    }

    fn select_disconnected(&mut self) {
        let connected: HashSet<_> = self
            .diagram
            .relationships
            .iter()
            .flat_map(|link| [link.from_table, link.to_table])
            .collect();
        let selected = self
            .diagram
            .tables
            .iter()
            .filter(|table| !connected.contains(&table.id))
            .map(|table| table.id)
            .collect();
        self.apply_selection(selected);
    }

    fn select_lookup_tables(&mut self, direction: LookupDirection) {
        let mut neighbors: HashMap<u64, HashSet<u64>> = HashMap::new();
        let mut referenced = HashSet::new();
        let mut dependent = HashSet::new();
        for link in &self.diagram.relationships {
            if link.from_table == link.to_table {
                continue;
            }
            neighbors.entry(link.from_table).or_default().insert(link.to_table);
            neighbors.entry(link.to_table).or_default().insert(link.from_table);
            dependent.insert(link.from_table);
            referenced.insert(link.to_table);
        }
        let selected = self.diagram.tables.iter()
            .filter(|table| {
                neighbors.get(&table.id).is_some_and(|ids| ids.len() == 1)
                    && match direction {
                        LookupDirection::Either => true,
                        LookupDirection::Independent => referenced.contains(&table.id),
                        LookupDirection::Dependent => dependent.contains(&table.id),
                    }
            })
            .map(|table| table.id)
            .collect();
        self.apply_selection(selected);
    }

    fn select_color(&mut self, color: [u8; 3]) {
        let selected = self
            .diagram
            .tables
            .iter()
            .filter(|table| table.header_color == color)
            .map(|table| table.id)
            .collect();
        self.apply_selection(selected);
    }

    fn select_no_foreign_keys(&mut self) {
        let referenced: HashSet<_> = self
            .diagram
            .relationships
            .iter()
            .map(|link| link.to_table)
            .collect();
        let dependent: HashSet<_> = self
            .diagram
            .relationships
            .iter()
            .map(|link| link.from_table)
            .collect();
        let selected = self
            .diagram
            .tables
            .iter()
            .filter(|table| referenced.contains(&table.id) && !dependent.contains(&table.id))
            .map(|table| table.id)
            .collect();
        self.apply_selection(selected);
    }

    fn select_connected(&mut self) {
        let mut neighbors: HashMap<u64, Vec<u64>> = HashMap::new();
        for link in &self.diagram.relationships {
            neighbors
                .entry(link.from_table)
                .or_default()
                .push(link.to_table);
            neighbors
                .entry(link.to_table)
                .or_default()
                .push(link.from_table);
        }
        let mut selected = self.selected_tables.clone();
        if selected.is_empty() {
            selected.extend(neighbors.keys().copied());
        } else {
            let mut pending: Vec<_> = selected.iter().copied().collect();
            while let Some(table) = pending.pop() {
                if let Some(ids) = neighbors.get(&table) {
                    for &neighbor in ids {
                        if selected.insert(neighbor) {
                            pending.push(neighbor);
                        }
                    }
                }
            }
        }
        self.apply_selection(selected);
    }

    fn select_children(&mut self, recursive: bool) {
        let mut children: HashMap<u64, Vec<u64>> = HashMap::new();
        for link in &self.diagram.relationships {
            children
                .entry(link.to_table)
                .or_default()
                .push(link.from_table);
        }
        let mut selected = self.selected_tables.clone();
        let mut pending: Vec<_> = selected.iter().copied().collect();
        while let Some(parent) = pending.pop() {
            if let Some(ids) = children.get(&parent) {
                for &child in ids {
                    if selected.insert(child) && recursive {
                        pending.push(child);
                    }
                }
            }
        }
        self.apply_selection(selected);
    }

    pub(super) fn selection_menu(&mut self, ui: &mut egui::Ui) {
        if ui
            .button("Select all connected")
            .on_hover_text("Expand to the complete connected groups of selected tables. With no selection, select every table with a relationship.")
            .clicked()
        {
            self.select_connected();
            ui.close();
        }
        if ui
            .button("Select lookup tables")
            .on_hover_text("Select tables connected to exactly one other table, regardless of relationship direction. Self-links and duplicate relationships do not count as additional tables.")
            .clicked()
        {
            self.select_lookup_tables(LookupDirection::Either);
            ui.close();
        }
        if ui
            .button("Select independent lookup tables")
            .on_hover_text("Select tables referenced by their only connected neighbor.")
            .clicked()
        {
            self.select_lookup_tables(LookupDirection::Independent);
            ui.close();
        }
        if ui
            .button("Select dependent lookup tables")
            .on_hover_text("Select tables that reference their only connected neighbor.")
            .clicked()
        {
            self.select_lookup_tables(LookupDirection::Dependent);
            ui.close();
        }
        if ui
            .button("Select disconnected")
            .on_hover_text("Select tables with no incoming or outgoing relationships.")
            .clicked()
        {
            self.select_disconnected();
            ui.close();
        }
        if ui
            .button("Select no foreign keys")
            .on_hover_text("Select tables referenced by other tables that have no foreign keys themselves. Disconnected tables are excluded.")
            .clicked()
        {
            self.select_no_foreign_keys();
            ui.close();
        }
        ui.menu_button("Select by color", |ui| {
            let mut colors: Vec<_> = HEADER_PALETTE
                .iter()
                .map(|&(name, color)| (name.to_owned(), color))
                .collect();
            for table in &self.diagram.tables {
                let color = table.header_color;
                if !colors.iter().any(|(_, existing)| *existing == color) {
                    colors.push((
                        format!("#{:02X}{:02X}{:02X}", color[0], color[1], color[2]),
                        color,
                    ));
                }
            }
            for (name, color) in colors {
                let available = self
                    .diagram
                    .tables
                    .iter()
                    .any(|table| table.header_color == color);
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                    ui.painter().rect_filled(
                        rect,
                        2.0,
                        Color32::from_rgb(color[0], color[1], color[2]),
                    );
                    if ui.add_enabled(available, egui::Button::new(name)).clicked() {
                        self.select_color(color);
                        ui.close();
                    }
                });
            }
        });
        ui.separator();
        ui.add_enabled_ui(!self.selected_tables.is_empty(), |ui| {
            if ui
                .button("Select children")
                .on_hover_text(
                    "Keep selected tables and select all descendants through foreign keys.",
                )
                .clicked()
            {
                self.select_children(true);
                ui.close();
            }
            if ui
                .button("Select direct children")
                .on_hover_text("Keep selected tables and select only their immediate children.")
                .clicked()
            {
                self.select_children(false);
                ui.close();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> (tempfile::TempDir, Editor, [u64; 5]) {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        let ids = std::array::from_fn(|_| editor.diagram.add_table());
        editor.diagram.link_tables(ids[1], ids[0]).unwrap();
        editor.diagram.link_tables(ids[2], ids[1]).unwrap();
        editor.diagram.link_tables(ids[3], ids[0]).unwrap();
        (dir, editor, ids)
    }

    #[test]
    fn lookup_tables_have_exactly_one_distinct_other_neighbor() {
        let (_dir, mut editor, ids) = editor();
        editor.diagram.link_tables(ids[0], ids[3]).unwrap();
        editor.diagram.link_tables(ids[3], ids[3]).unwrap();
        editor.diagram.link_tables(ids[4], ids[4]).unwrap();
        let mut duplicate = editor.diagram.relationships[0].clone();
        duplicate.id = editor.diagram.id();
        editor.diagram.relationships.push(duplicate);
        editor.set_tool(Tool::Link);
        let before = serde_json::to_string(&editor.diagram).unwrap();
        editor.select_lookup_tables(LookupDirection::Either);
        assert_eq!(editor.selected_tables, HashSet::from([ids[2], ids[3]]));
        assert!(editor.tool == Tool::Select);
        assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    }

    #[test]
    fn lookup_direction_distinguishes_parents_children_and_reciprocal_links() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        let ids: Vec<_> = (0..7).map(|_| editor.diagram.add_table()).collect();
        for (child, parent) in [(1, 0), (3, 2), (2, 3), (4, 4), (5, 0)] {
            editor.diagram.link_tables(ids[child], ids[parent]).unwrap();
        }
        let mut duplicate = editor.diagram.relationships[0].clone();
        duplicate.id = editor.diagram.id();
        editor.diagram.relationships.push(duplicate);
        editor.select_lookup_tables(LookupDirection::Independent);
        assert_eq!(editor.selected_tables, HashSet::from([ids[2], ids[3]]));
        editor.select_lookup_tables(LookupDirection::Dependent);
        assert_eq!(editor.selected_tables, HashSet::from([ids[1], ids[2], ids[3], ids[5]]));
        editor.diagram.relationships.retain(|link| link.from_table != ids[5]);
        editor.select_lookup_tables(LookupDirection::Independent);
        assert_eq!(editor.selected_tables, HashSet::from([ids[0], ids[2], ids[3]]));
    }

    #[test]
    fn directional_lookup_menu_items_select_expected_tables() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        let parent = editor.diagram.add_table();
        let child = editor.diagram.add_table();
        editor.diagram.link_tables(child, parent).unwrap();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 500.0))),
                events, ..Default::default()
            }, |root| {
                egui::CentralPanel::default().show(root, |ui| editor.selection_menu(ui));
            },
        );
        for (label, expected) in [
            ("Select independent lookup tables", parent),
            ("Select dependent lookup tables", child),
        ] {
            let output = frame(&mut editor, vec![]);
            let pos = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label =>
                    Some(text.pos + text.galley.size() / 2.0),
                _ => None,
            }).expect("directional lookup menu item");
            let button = |pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            };
            let _ = frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(true)]);
            let _ = frame(&mut editor, vec![button(false)]);
            assert_eq!(editor.selected_tables, HashSet::from([expected]));
        }
    }

    #[test]
    fn lookup_menu_selects_both_ends_of_a_single_relationship() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        let first = editor.diagram.add_table();
        let second = editor.diagram.add_table();
        editor.diagram.link_tables(first, second).unwrap();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| crate::editor::test_frame(&ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 500.0))),
                events, ..Default::default()
            }, |root| {
                egui::CentralPanel::default().show(root, |ui| editor.selection_menu(ui));
            },
        );
        let output = frame(&mut editor, vec![]);
        let pos = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Select lookup tables" =>
                Some(text.pos + text.galley.size() / 2.0),
            _ => None,
        }).expect("lookup selection menu item");
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(true)]);
        let _ = frame(&mut editor, vec![button(false)]);
        assert_eq!(editor.selected_tables, HashSet::from([first, second]));
    }

    #[test]
    fn disconnected_means_no_relationships_not_no_key_columns() {
        let (_dir, mut editor, ids) = editor();
        editor.click_table(ids[0]);
        editor.select_disconnected();
        assert_eq!(editor.selected_tables, HashSet::from([ids[4]]));
        assert_eq!(editor.selected, Some(ids[4]));
        editor.diagram.link_tables(ids[4], ids[4]).unwrap();
        editor.select_disconnected();
        assert!(editor.selected_tables.is_empty());
        assert_eq!(editor.selected, None);
    }

    #[test]
    fn no_foreign_keys_selects_only_referenced_roots() {
        let (_dir, mut editor, ids) = editor();
        editor.click_table(ids[2]);
        let before = serde_json::to_string(&editor.diagram).unwrap();
        editor.select_no_foreign_keys();
        assert_eq!(editor.selected_tables, HashSet::from([ids[0]]));
        assert_eq!(editor.selected, Some(ids[0]));
        assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
        editor.diagram.link_tables(ids[4], ids[4]).unwrap();
        editor.select_no_foreign_keys();
        assert_eq!(editor.selected_tables, HashSet::from([ids[0]]));
        assert_eq!(editor.selected, Some(ids[0]));
        editor.diagram.link_tables(ids[0], ids[2]).unwrap();
        editor.select_no_foreign_keys();
        assert!(editor.selected_tables.is_empty());
        assert_eq!(editor.selected, None);
    }

    #[test]
    fn no_foreign_keys_handles_empty_diagrams() {
        let (_dir, mut editor, _) = editor();
        editor.diagram = Diagram::new();
        editor.select_no_foreign_keys();
        assert!(editor.selected_tables.is_empty());
        assert_eq!(editor.selected, None);
    }

    #[test]
    fn connected_expands_both_directions_but_excludes_other_components() {
        let (_dir, mut editor, ids) = editor();
        editor.diagram.link_tables(ids[4], ids[4]).unwrap();
        editor.diagram.link_tables(ids[0], ids[2]).unwrap();
        editor.click_table(ids[1]);
        let before = serde_json::to_string(&editor.diagram).unwrap();
        editor.select_connected();
        assert_eq!(
            editor.selected_tables,
            HashSet::from([ids[0], ids[1], ids[2], ids[3]])
        );
        assert_eq!(editor.selected, None);
        assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
        editor.selected_tables.insert(ids[4]);
        editor.select_connected();
        assert_eq!(editor.selected_tables, HashSet::from(ids));
    }

    #[test]
    fn connected_without_selection_selects_all_non_disconnected_tables() {
        let (_dir, mut editor, ids) = editor();
        editor.select_connected();
        assert_eq!(
            editor.selected_tables,
            HashSet::from([ids[0], ids[1], ids[2], ids[3]])
        );
        editor.apply_selection(HashSet::new());
        editor.diagram.link_tables(ids[4], ids[4]).unwrap();
        editor.select_connected();
        assert_eq!(editor.selected_tables, HashSet::from(ids));
    }

    #[test]
    fn connected_keeps_selected_isolated_tables_and_handles_empty_diagrams() {
        let (_dir, mut editor, ids) = editor();
        editor.click_table(ids[4]);
        editor.select_connected();
        assert_eq!(editor.selected_tables, HashSet::from([ids[4]]));
        assert_eq!(editor.selected, Some(ids[4]));
        editor.apply_selection(HashSet::from([ids[1], ids[4]]));
        editor.select_connected();
        assert_eq!(editor.selected_tables, HashSet::from(ids));
        editor.apply_selection(HashSet::new());
        editor.diagram = Diagram::new();
        editor.select_connected();
        assert!(editor.selected_tables.is_empty());
        assert_eq!(editor.selected, None);
    }

    #[test]
    fn color_selection_replaces_selection_and_supports_custom_colors() {
        let (_dir, mut editor, ids) = editor();
        editor.diagram.tables[1].header_color = [1, 2, 3];
        editor.diagram.tables[4].header_color = [1, 2, 3];
        editor.click_table(ids[0]);
        editor.select_color([1, 2, 3]);
        assert_eq!(editor.selected_tables, HashSet::from([ids[1], ids[4]]));
        assert_eq!(editor.selected, None);
        editor.select_color([9, 8, 7]);
        assert!(editor.selected_tables.is_empty());
    }

    #[test]
    fn direct_children_keep_roots_without_grandchildren_or_parents() {
        let (_dir, mut editor, ids) = editor();
        editor.click_table(ids[0]);
        editor.select_children(false);
        assert_eq!(
            editor.selected_tables,
            HashSet::from([ids[0], ids[1], ids[3]])
        );
        editor.click_table(ids[1]);
        editor.select_children(false);
        assert_eq!(editor.selected_tables, HashSet::from([ids[1], ids[2]]));
    }

    #[test]
    fn descendants_handle_multiple_roots_cycles_and_duplicate_links() {
        let (_dir, mut editor, ids) = editor();
        editor.diagram.link_tables(ids[0], ids[2]).unwrap();
        editor.diagram.link_tables(ids[1], ids[1]).unwrap();
        let mut duplicate = editor.diagram.relationships[0].clone();
        duplicate.id = editor.diagram.id();
        editor.diagram.relationships.push(duplicate);
        editor.selected_tables = HashSet::from([ids[0], ids[4]]);
        let before = serde_json::to_string(&editor.diagram).unwrap();
        editor.select_children(true);
        assert_eq!(editor.selected_tables, HashSet::from(ids));
        assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    }

    #[test]
    fn selection_actions_reset_pending_interactions_and_handle_empty_selection() {
        let (_dir, mut editor, ids) = editor();
        editor.set_tool(Tool::Link);
        editor.click_table(ids[0]);
        editor.selection_start = Some(Pos2::ZERO);
        editor.hand_dragging = true;
        editor.relationship_source = Some(ids[0]);
        editor.select_color(DEFAULT_HEADER_COLOR);
        assert!(editor.tool == Tool::Select);
        assert!(editor.link_source.is_none());
        assert!(editor.selection_start.is_none());
        assert!(!editor.hand_dragging);
        assert!(editor.relationship_source.is_none());
        editor.apply_selection(HashSet::new());
        editor.select_children(true);
        assert!(editor.selected_tables.is_empty());
    }

    #[test]
    fn selection_menu_executes_disconnected_command() {
        let (_dir, mut editor, ids) = editor();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| {
            crate::editor::test_frame(&ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 500.0))),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| editor.selection_menu(ui));
                },
            )
        };
        let output = frame(&mut editor, vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == "Select disconnected" => {
                    Some(text.pos + text.galley.size() / 2.0)
                }
                _ => None,
            })
            .unwrap();
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &mut editor,
            vec![egui::Event::PointerMoved(pos), button(true)],
        );
        frame(&mut editor, vec![button(false)]);
        assert_eq!(editor.selected_tables, HashSet::from([ids[4]]));
    }
}
