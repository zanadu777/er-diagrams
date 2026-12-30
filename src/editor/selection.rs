use super::*;
use std::collections::HashMap;

#[derive(Clone, Copy)]
pub enum LookupDirection {
    Either,
    Independent,
    Dependent,
}

impl Editor {
    pub fn apply_selection(&mut self, selected: HashSet<u64>) {
        self.clear_explorer_selection();
        self.clear_column_selection();
        self.selected_relationship = None;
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

    pub fn select_disconnected(&mut self) {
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

    pub fn select_marked_lookup_tables(&mut self) {
        let selected = self.diagram.tables.iter()
            .filter(|table| table.is_lookup)
            .map(|table| table.id)
            .collect();
        self.apply_selection(selected);
    }

    pub fn select_lookup_tables(&mut self, direction: LookupDirection) {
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

    pub fn select_color(&mut self, color: [u8; 3]) {
        let selected = self
            .diagram
            .tables
            .iter()
            .filter(|table| table.header_color == color)
            .map(|table| table.id)
            .collect();
        self.apply_selection(selected);
    }

    pub fn select_no_foreign_keys(&mut self) {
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

    pub fn select_connected(&mut self) {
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

    pub fn select_children(&mut self, recursive: bool) {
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

    pub fn selection_menu(&mut self, ui: &mut egui::Ui) {
        if ui.add_enabled(!self.selected_tables.is_empty(), egui::Button::new("Copy selected tables"))
            .on_hover_text("Copy selected tables and their internal relationships (Ctrl+C).")
            .clicked()
        {
            match self.copy_selected_tables() {
                Ok(Some(text)) => match self.remember_diagram_clipboard(text.clone()) {
                    Ok(()) => ui.ctx().copy_text(text),
                    Err(error) => self.error = Some(format!("Could not copy tables: {error}")),
                },
                Ok(None) => {}
                Err(error) => self.error = Some(format!("Could not copy tables: {error}")),
            }
            ui.close();
        }
        ui.separator();
        if ui
            .button("Select all connected")
            .on_hover_text("Expand to the complete connected groups of selected tables. With no selection, select every table with a relationship.")
            .clicked()
        {
            self.select_connected();
            ui.close();
        }
        if ui.button("Select marked lookup tables")
            .on_hover_text("Select tables explicitly marked as lookup tables in the inspector.")
            .clicked()
        {
            self.select_marked_lookup_tables();
            ui.close();
        }
        if ui
            .button("Select lookup tables")
            .on_hover_text("Select tables connected to exactly one other table, regardless of relationship direction or the lookup marker. Self-links and duplicate relationships do not count as additional tables.")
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
