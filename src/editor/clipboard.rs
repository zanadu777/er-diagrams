use super::*;
use crate::diagram::models::{Dbms, Schema};
use serde::{Deserialize, Serialize};

const PREFIX: &str = "er-diagrams:tables:v1\n";
const COLUMN_PREFIX: &str = "er-diagrams:columns:v1\n";

#[derive(Serialize, Deserialize)]
struct TableClipboard {
    native_types: bool,
    dbms: Option<Dbms>,
    tables: Vec<Table>,
    relationships: Vec<Relationship>,
    columnar_positions: std::collections::BTreeMap<u64, [f32; 2]>,
}

#[derive(Serialize, Deserialize)]
struct ColumnClipboard {
    native_types: bool,
    dbms: Option<Dbms>,
    columns: Vec<CopiedColumn>,
}

#[derive(Serialize, Deserialize)]
struct CopiedColumn {
    column: Column,
    identity_override: Option<bool>,
    metadata: Option<crate::ddl::metadata::ColumnDefinition>,
    #[serde(default)]
    row_version: bool,
}

impl crate::storage::ClipboardHistory {
    pub fn normalize(&mut self) {
        for entry in &mut self.entries {
            if entry.summary.is_empty() {
                entry.summary = clipboard_description(&entry.text)
                    .unwrap_or_else(|_| "Invalid clipboard item".into());
            }
        }
        let selected = self.selected.and_then(|index| self.entries.get(index))
            .map(|entry| entry.text.clone());
        let mut unique_indices: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        let mut unique_entries: Vec<crate::storage::ClipboardEntry> =
            Vec::with_capacity(self.entries.len());
        for entry in self.entries.drain(..) {
            if let Some(index) = unique_indices.get(&entry.text).copied() {
                unique_entries[index].pinned |= entry.pinned;
            } else {
                unique_indices.insert(entry.text.clone(), unique_entries.len());
                unique_entries.push(entry);
            }
        }
        self.entries = unique_entries;
        let mut unpinned = 0;
        self.entries.retain(|entry| {
            if entry.pinned { return true; }
            unpinned += 1;
            unpinned <= 50
        });
        self.selected = selected.and_then(|text| self.entries.iter().position(|entry| entry.text == text))
            .or_else(|| (!self.entries.is_empty()).then_some(0));
    }

    pub fn remember(&mut self, text: String, summary: String) {
        self.normalize();
        let pinned = self.entries.iter().position(|entry| entry.text == text)
            .map(|index| self.entries.remove(index).pinned).unwrap_or(false);
        self.entries.insert(0, crate::storage::ClipboardEntry { text, summary, pinned });
        self.selected = Some(0);
        self.normalize();
    }

    pub fn remove(&mut self, index: usize) {
        if index >= self.entries.len() { return; }
        self.entries.remove(index);
        self.selected = match self.selected {
            Some(selected) if selected == index => None,
            Some(selected) if selected > index => Some(selected - 1),
            other => other,
        };
        self.normalize();
    }

    pub fn selected_text(&self) -> Option<&str> {
        self.selected.and_then(|index| self.entries.get(index)).map(|entry| entry.text.as_str())
    }
}

fn clipboard_description(text: &str) -> Result<String, String> {
    if let Some(json) = text.strip_prefix(COLUMN_PREFIX) {
        let copied: ColumnClipboard = serde_json::from_str(json).map_err(|error| error.to_string())?;
        if copied.columns.is_empty() { return Err("The clipboard contains no columns.".into()); }
        let names = copied.columns.iter().map(|item| item.column.name.as_str()).collect::<Vec<_>>().join(", ");
        Ok(format!("Columns: {names}"))
    } else if let Some(json) = text.strip_prefix(PREFIX) {
        let copied: TableClipboard = serde_json::from_str(json).map_err(|error| error.to_string())?;
        if copied.tables.is_empty() { return Err("The clipboard contains no tables.".into()); }
        let names = copied.tables.iter().map(Table::qualified_name).collect::<Vec<_>>().join(", ");
        Ok(format!("Tables: {names}"))
    } else {
        Err("The clipboard does not contain diagram items.".into())
    }
}

fn can_rename_native(metadata: &crate::ddl::metadata::TableDefinition) -> bool {
    let mut remaining = metadata.clone();
    remaining.original_name.clear();
    remaining.original_schema = None;
    remaining.original_columns.clear();
    remaining.dialect.clear();
    remaining
        .columns
        .retain(|_, column| *column != Default::default());
    remaining == Default::default()
}

impl Editor {
    pub fn handle_platform_clipboard_keys(&self, ctx: &egui::Context) {
        let diagram_active = matches!(self.active_tab,
            DesignTab::Logical | DesignTab::Columnar | DesignTab::Physical(_, _) | DesignTab::PhysicalColumnar(_, _));
        let column_clipboard = if diagram_active && self.history_available()
            && !ctx.egui_wants_keyboard_input() && !ctx.input(|input| input.pointer.any_down())
        {
            self.selected_column_clipboard()
        } else {
            None
        };
        let mut request_paste = false;
        ctx.input_mut(|input| {
            let mut events = Vec::with_capacity(input.events.len());
            for event in std::mem::take(&mut input.events) {
                let action = if let egui::Event::Key { key, pressed: true, modifiers, .. } = &event {
                    if *key == egui::Key::Cut || (modifiers.command_only() && *key == egui::Key::X)
                        || (cfg!(windows) && modifiers.shift && *key == egui::Key::Delete)
                    {
                        Some(egui::Event::Cut)
                    } else if *key == egui::Key::Copy || (modifiers.command_only() && *key == egui::Key::C)
                        || (cfg!(windows) && modifiers.ctrl && *key == egui::Key::Insert)
                    {
                        Some(egui::Event::Copy)
                    } else if *key == egui::Key::Paste || (modifiers.command_only() && *key == egui::Key::V)
                        || (cfg!(windows) && modifiers.shift && *key == egui::Key::Insert)
                    {
                        if let Some(text) = &column_clipboard {
                            Some(egui::Event::Paste(text.clone()))
                        } else {
                            request_paste = true;
                            continue;
                        }
                    } else {
                        None
                    }
                } else {
                    None
                };
                events.push(action.unwrap_or(event));
            }
            input.events = events;
        });
        if request_paste {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        }
    }

    pub fn selected_column_clipboard(&self) -> Option<String> {
        self.clipboard_history.lock().expect("clipboard history lock").selected_text()
            .filter(|text| text.starts_with(COLUMN_PREFIX)).map(str::to_owned)
    }

    pub fn remember_diagram_clipboard(&self, text: String) -> Result<(), String> {
        let summary = clipboard_description(&text)?;
        self.clipboard_history.lock().expect("clipboard history lock").remember(text, summary);
        Ok(())
    }

    pub fn show_clipboard_history(&mut self, ui: &mut egui::Ui) {
        let history = self.clipboard_history.lock().expect("clipboard history lock").clone();
        if history.entries.is_empty() {
            ui.label("Copy columns or tables to add them here.");
            return;
        }
        ui.label("Select an item, then use Ctrl+V. Pinned items are kept.");
        let mut selection = None;
        let mut pin = None;
        let mut remove = None;
        let mut entries: Vec<_> = history.entries.iter().enumerate().collect();
        entries.sort_by_key(|(_, entry)| !entry.pinned);
        for (position, (index, entry)) in entries.iter().copied().enumerate() {
            ui.push_id(index, |ui| {
                let selected = history.selected == Some(index);
                let border = if selected {
                    ui.visuals().hyperlink_color
                } else {
                    egui::Color32::TRANSPARENT
                };
                egui::Frame::new()
                    .inner_margin(4)
                    .stroke(egui::Stroke::new(1.5, border))
                    .fill(if selected { canvas::LOGICAL_BACKGROUND } else { egui::Color32::TRANSPARENT })
                    .show(ui, |ui| {
                        if selected && ui.visuals().dark_mode {
                            *ui.visuals_mut() = egui::Visuals::light();
                        }
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            if super::tabs::pin_button(ui, entry.pinned,
                                if entry.pinned { "Unpin clipboard item" } else { "Pin clipboard item" }).clicked()
                            {
                                pin = Some(index);
                            }
                            if ui.small_button("Remove").clicked() {
                                remove = Some(index);
                            }
                            if !selected && ui.small_button("Select").clicked() {
                                selection = Some(index);
                            }
                            if !entry.text.starts_with(COLUMN_PREFIX) {
                                ui.add(egui::Label::new(&entry.summary).truncate()).on_hover_text(&entry.summary);
                            }
                        });
                        if let Err(error) = self.show_clipboard_contents(ui, &entry.text, selected) {
                            ui.colored_label(ui.visuals().error_fg_color, format!("Invalid clipboard item: {error}"));
                        }
                    });
                if position + 1 < entries.len() {
                    ui.add_space(4.0);
                }
            });
        }
        if selection.is_some() || pin.is_some() || remove.is_some() {
            let mut history = self.clipboard_history.lock().expect("clipboard history lock");
            let previous = history.selected_text().map(str::to_owned);
            if let Some(index) = selection {
                history.selected = Some(index);
            }
            if let Some(index) = pin {
                if let Some(entry) = history.entries.get_mut(index) {
                    entry.pinned = !entry.pinned;
                }
                history.normalize();
            }
            if let Some(index) = remove {
                history.remove(index);
            }
            if selection.is_some() || previous.as_deref() != history.selected_text() {
                if let Some(text) = history.selected_text().filter(|text| text.starts_with(PREFIX)) {
                    ui.ctx().copy_text(text.to_owned());
                }
            }
        }
    }

    fn show_clipboard_contents(&self, ui: &mut egui::Ui, text: &str, selected: bool) -> Result<(), String> {
        use super::table_details::{TableDetails, TableDetailsConfig, TypeRules};

        let (native_types, dbms, tables, relationships) = if let Some(json) = text.strip_prefix(COLUMN_PREFIX) {
            let copied: ColumnClipboard = serde_json::from_str(json).map_err(|error| error.to_string())?;
            if copied.columns.is_empty() { return Err("The clipboard contains no columns.".into()); }
            let mut diagram = Diagram::new();
            diagram.add_table();
            let table = &mut diagram.tables[0];
            table.columns.clear();
            for item in copied.columns {
                if item.row_version {
                    table.row_version_columns.insert(item.column.id);
                }
                if let Some(identity) = item.identity_override {
                    table.identity_overrides.insert(item.column.id, identity);
                }
                if let Some(metadata) = item.metadata {
                    let native = table.native.get_or_insert_with(Default::default);
                    native.original_columns.push(item.column.clone());
                    native.columns.insert(item.column.name.clone(), metadata);
                }
                table.columns.push(item.column);
            }
            (copied.native_types, copied.dbms, diagram.tables, Vec::new())
        } else if let Some(json) = text.strip_prefix(PREFIX) {
            let copied: TableClipboard = serde_json::from_str(json).map_err(|error| error.to_string())?;
            if copied.tables.is_empty() { return Err("The clipboard contains no tables.".into()); }
            (copied.native_types, copied.dbms, copied.tables, copied.relationships)
        } else {
            return Err("The clipboard does not contain diagram items.".into());
        };
        let types = if native_types {
            TypeRules::Native(dbms.map(|dbms| self.registry.get(dbms) as &dyn crate::dbms::Dialect))
        } else {
            TypeRules::Logical(crate::logical_types::TYPES)
        };
        let (header, alternate) = if selected {
            (egui::Color32::from_rgb(210, 227, 241), egui::Color32::WHITE)
        } else if ui.visuals().dark_mode {
            (egui::Color32::from_gray(75), egui::Color32::from_gray(52))
        } else {
            (egui::Color32::from_gray(225), egui::Color32::WHITE)
        };
        for table in &tables {
            if text.starts_with(PREFIX) {
                ui.strong(table.qualified_name());
            }
            TableDetails {
                table,
                tables: &tables,
                relationships: &relationships,
                config: TableDetailsConfig {
                    id: ui.scope_id().with(("clipboard_table", table.id)),
                    types,
                    logical_table: None,
                    identifier_quoting: self.identifier_quoting,
                    editable: false,
                    show_header: false,
                    name_suffix: None,
                    show_relationships: false,
                    linked_column: None,
                    selected_column: None,
                    selected_columns: None,
                    depth: None,
                },
            }.show_with_column_colors(ui, header, alternate);
        }
        Ok(())
    }

    pub fn copy_selected_columns(&self) -> Result<Option<String>, String> {
        let Some((table_id, _)) = self.selected_column else { return Ok(None) };
        let table = self.diagram.tables.iter().find(|table| table.id == table_id)
            .ok_or("The selected table no longer exists.")?;
        let columns: Vec<_> = canvas::ordered_columns(table)
            .filter(|column| self.is_column_selected(table_id, column.id))
            .map(|column| {
                let identity = table.column_is_identity(column);
                let mut metadata = table.imported_column_metadata(column).cloned();
                if !identity {
                    if let Some(metadata) = &mut metadata {
                        metadata.identity = None;
                    }
                }
                let imported_identity = metadata.as_ref().is_some_and(|metadata| metadata.identity.is_some());
                CopiedColumn {
                    column: column.clone(),
                    identity_override: (identity && !imported_identity).then_some(true),
                    metadata,
                    row_version: table.row_version_columns.contains(&column.id),
                }
            }).collect();
        if columns.is_empty() {
            return Err("The selected columns no longer exist.".into());
        }
        let copied = ColumnClipboard { native_types: self.native_types, dbms: self.physical_dbms, columns };
        serde_json::to_string(&copied)
            .map(|json| Some(format!("{COLUMN_PREFIX}{json}")))
            .map_err(|error| error.to_string())
    }

    pub fn paste_columns(&mut self, text: &str) -> Result<(), String> {
        let json = text.strip_prefix(COLUMN_PREFIX)
            .ok_or("The clipboard does not contain diagram columns.")?;
        let mut copied: ColumnClipboard = serde_json::from_str(json)
            .map_err(|error| format!("Invalid column clipboard: {error}"))?;
        if copied.columns.is_empty() {
            return Err("The clipboard contains no columns.".into());
        }
        for item in &mut copied.columns {
            if item.identity_override == Some(false) {
                if let Some(metadata) = &mut item.metadata {
                    metadata.identity = None;
                }
                item.identity_override = None;
            } else if item.identity_override == Some(true)
                && item.metadata.as_ref().is_some_and(|metadata| metadata.identity.is_some())
            {
                item.identity_override = None;
            }
        }
        let table_id = self.selected.filter(|id|
            self.selected_tables.len() == 1 && self.selected_tables.contains(id))
            .ok_or("Select one destination table before pasting columns.")?;
        let target = self.diagram.tables.iter().find(|table| table.id == table_id)
            .ok_or("The destination table no longer exists.")?;
        if target.lookup_rows.iter().any(|row| row.len() != target.columns.len()) {
            return Err("Lookup rows do not match the destination table's columns.".into());
        }
        if copied.native_types && self.native_types
            && (copied.dbms.is_none() || copied.dbms != self.physical_dbms)
        {
            return Err("Native columns can only be pasted into a physical model for the same DBMS.".into());
        }
        if copied.columns.iter().any(|item| item.metadata.as_ref()
            .is_some_and(|metadata| metadata.computed.is_some() || metadata.default.is_some()))
        {
            return Err("Columns with imported computed expressions or defaults cannot be copied safely.".into());
        }
        if copied.native_types && !self.native_types && copied.columns.iter().any(|item|
            item.metadata.as_ref().is_some_and(|metadata| *metadata != Default::default()))
        {
            return Err("Native column metadata cannot be converted safely to a logical model.".into());
        }
        if copied.native_types && !self.native_types && copied.columns.iter().any(|item| item.row_version) {
            return Err("Physical row version columns cannot be pasted into a logical model without conversion.".into());
        }
        if !copied.native_types && copied.columns.iter().any(|item| item.metadata.is_some()) {
            return Err("Logical columns cannot contain native metadata.".into());
        }
        if !copied.native_types && self.native_types {
            let dbms = self.physical_dbms.ok_or("The destination physical model has no DBMS.")?;
            let mut source = Diagram::new();
            source.add_table();
            source.tables[0].columns = copied.columns.iter().map(|item| item.column.clone()).collect();
            let schema = Schema {
                tables: source.tables, relationships: Vec::new(), views: Vec::new(),
                sequences: Vec::new(), procedures: Vec::new(), functions: Vec::new(), synonyms: Vec::new(),
                catalog: Default::default(), refresh_baseline: None, island_names: Vec::new(),
            };
            let converted = crate::physical_generation::generate_with_mappings(&schema, self.registry.get(dbms), &self.dbms_type_mappings)?;
            for (item, column) in copied.columns.iter_mut().zip(converted.tables[0].columns.iter()) {
                item.column.data_type = column.data_type.clone();
                item.column.length = column.length;
                item.column.nullable = column.nullable;
                item.row_version = converted.tables[0].row_version_columns.contains(&column.id);
            }
        }
        for item in &copied.columns {
            if item.row_version && (!self.native_types || !matches!(self.physical_dbms,
                    Some(Dbms::PostgreSql | Dbms::MySql | Dbms::MariaDb))
                || !item.column.data_type.trim().eq_ignore_ascii_case("bigint")
                || item.column.length.is_some() || item.column.nullable)
            {
                return Err("The copied row version column is not valid for this physical model.".into());
            }
            if self.native_types {
                let dbms = self.physical_dbms.ok_or("The destination physical model has no DBMS.")?;
                self.registry.get(dbms).type_declaration(&item.column)
                    .map_err(|error| format!("{}: {error}", item.column.name))?;
            } else {
                crate::logical_types::validate_definition(&item.column.data_type, item.column.length)
                    .map_err(|error| format!("{}: {error}", item.column.name))?;
            }
            let identity = item.identity_override.unwrap_or_else(||
                item.metadata.as_ref().is_some_and(|metadata| metadata.identity.is_some()));
            if identity && (!Table::identity_type_supported(&item.column.data_type) || item.column.nullable) {
                return Err(format!("Identity column '{}' must have an integer type and cannot allow NULL.", item.column.name));
            }
            if identity && self.native_types && matches!(self.physical_dbms,
                Some(Dbms::Sqlite | Dbms::Turso | Dbms::LibSql | Dbms::TursoRemote))
            {
                return Err("SQLite identity columns must be primary keys and cannot be pasted as non-key columns.".into());
            }
        }
        let copied_identities = copied.columns.iter().filter(|item|
            item.identity_override.unwrap_or_else(|| item.metadata.as_ref().is_some_and(|metadata| metadata.identity.is_some()))).count();
        if self.native_types && self.physical_dbms == Some(Dbms::SqlServer)
            && copied_identities + target.columns.iter().filter(|column| target.column_is_identity(column)).count() > 1
        {
            return Err("SQL Server tables cannot contain more than one identity column.".into());
        }
        if self.native_types && self.physical_dbms == Some(Dbms::SqlServer)
            && copied.columns.iter().map(|item| &item.column).chain(&target.columns)
                .filter(|column| matches!(column.data_type.trim().to_ascii_lowercase().as_str(), "rowversion" | "timestamp")).count() > 1
        {
            return Err("SQL Server tables cannot contain more than one rowversion column.".into());
        }
        let count = u64::try_from(copied.columns.len()).map_err(|_| "Too many clipboard columns.")?;
        if self.diagram.next_id.checked_add(count).is_none_or(|next| next == u64::MAX) {
            return Err("The destination diagram has no remaining IDs.".into());
        }
        let mut diagram = self.diagram.clone();
        let index = diagram.tables.iter().position(|table| table.id == table_id).unwrap();
        let mut selected = HashSet::new();
        let mut last = None;
        for item in copied.columns {
            let mut column = item.column;
            let original_name = column.name.clone();
            let table = &diagram.tables[index];
            let conflicts = |name: &str| {
                let name = name.to_lowercase();
                table.columns.iter().any(|item| item.name.to_lowercase() == name)
                    || table.native.as_ref().is_some_and(|native|
                        native.original_columns.iter().any(|item| item.name.to_lowercase() == name)
                            || native.columns.keys().any(|item| item.to_lowercase() == name))
            };
            if conflicts(&column.name) {
                let mut suffix = 1u64;
                loop {
                    let name = format!("{original_name}_{suffix}");
                    if !conflicts(&name) {
                        column.name = name;
                        break;
                    }
                    suffix = suffix.checked_add(1).ok_or("No available column name.")?;
                }
            }
            column.id = diagram.id();
            column.primary_key = false;
            let id = column.id;
            let table = &mut diagram.tables[index];
            if let Some(metadata) = item.metadata.filter(|metadata| *metadata != Default::default()) {
                let native = table.native.get_or_insert_with(|| crate::ddl::metadata::TableDefinition {
                    original_name: table.name.clone(),
                    original_schema: table.schema_name.clone(),
                    ..Default::default()
                });
                native.original_columns.push(column.clone());
                native.columns.insert(column.name.clone(), metadata);
            }
            if let Some(identity) = item.identity_override {
                table.identity_overrides.insert(id, identity);
            }
            if item.row_version {
                table.row_version_columns.insert(id);
            }
            table.columns.push(column);
            for row in &mut table.lookup_rows {
                row.push(None);
            }
            selected.insert((table_id, id));
            last = Some((table_id, id));
        }
        self.diagram = diagram;
        self.selected_columns = selected;
        self.selected_column = last;
        self.column_selection_anchor = last;
        self.column_drag = None;
        Ok(())
    }

    pub fn copy_selected_tables(&self) -> Result<Option<String>, String> {
        let tables: Vec<_> = self
            .diagram
            .tables
            .iter()
            .filter(|table| self.selected_tables.contains(&table.id))
            .cloned()
            .collect();
        if tables.is_empty() {
            return Ok(None);
        }
        let ids: HashSet<_> = tables.iter().map(|table| table.id).collect();
        let clipboard = TableClipboard {
            native_types: self.native_types,
            dbms: self.physical_dbms,
            relationships: self
                .diagram
                .relationships
                .iter()
                .filter(|link| ids.contains(&link.from_table) && ids.contains(&link.to_table))
                .cloned()
                .collect(),
            columnar_positions: self
                .diagram
                .columnar_positions
                .iter()
                .filter(|(id, _)| ids.contains(id))
                .map(|(&id, &position)| (id, position))
                .collect(),
            tables,
        };
        serde_json::to_string(&clipboard)
            .map(|json| Some(format!("{PREFIX}{json}")))
            .map_err(|error| error.to_string())
    }

    pub fn paste_tables(&mut self, text: &str) -> Result<(), String> {
        let json = text
            .strip_prefix(PREFIX)
            .ok_or("The clipboard does not contain diagram tables.")?;
        let mut copied: TableClipboard = serde_json::from_str(json)
            .map_err(|error| format!("Invalid diagram clipboard: {error}"))?;
        if copied.tables.is_empty() {
            return Err("The clipboard contains no tables.".into());
        }
        let mut source = Diagram::new();
        source.tables = copied.tables.clone();
        source.relationships = copied.relationships.clone();
        source.columnar_positions = copied.columnar_positions.clone();
        source.next_id = source
            .tables
            .iter()
            .flat_map(|table| {
                std::iter::once(table.id).chain(table.columns.iter().map(|column| column.id))
            })
            .chain(source.relationships.iter().map(|link| link.id))
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or("Invalid clipboard IDs.")?;
        source.validate_with_types(copied.native_types)?;
        let mut groups: HashMap<(u64, &str), Vec<&Relationship>> = HashMap::new();
        for link in &copied.relationships {
            if let Some(part) = &link.foreign_key {
                if (
                    part.from_table,
                    part.from_column,
                    part.to_table,
                    part.to_column,
                ) != (
                    link.from_table,
                    link.from_column,
                    link.to_table,
                    link.to_column,
                ) {
                    return Err("A copied foreign key has inconsistent endpoints.".into());
                }
                groups
                    .entry((link.from_table, &part.group))
                    .or_default()
                    .push(link);
            }
        }
        for links in groups.values_mut() {
            links.sort_by_key(|link| link.foreign_key.as_ref().unwrap().ordinal);
            let first = links[0].foreign_key.as_ref().unwrap();
            if links.len() != first.count
                || links.iter().enumerate().any(|(ordinal, link)| {
                    let part = link.foreign_key.as_ref().unwrap();
                    part.ordinal != ordinal
                        || part.count != first.count
                        || link.to_table != links[0].to_table
                })
            {
                return Err(format!(
                    "Copied foreign key '{}' is incomplete or inconsistent.",
                    first.group
                ));
            }
        }

        if copied.native_types && self.native_types {
            if copied.dbms.is_none() || copied.dbms != self.physical_dbms {
                return Err(
                    "Native tables can only be pasted into a physical model for the same DBMS."
                        .into(),
                );
            }
        } else if copied.native_types != self.native_types {
            if copied.tables.iter().any(|table| table.native.is_some()) {
                return Err("Native table metadata cannot be converted safely between logical and physical models.".into());
            }
            if self.native_types {
                let dbms = self
                    .physical_dbms
                    .ok_or("The destination physical model has no DBMS.")?;
                let schema = Schema {
                    tables: copied.tables,
                    relationships: copied.relationships,
                    views: Vec::new(),
                    sequences: Vec::new(),
                    procedures: Vec::new(),
                    functions: Vec::new(),
                    synonyms: Vec::new(),
                    catalog: Default::default(),
                    refresh_baseline: None,
                    island_names: Vec::new(),
                };
                let converted =
                    crate::physical_generation::generate_with_mappings(&schema, self.registry.get(dbms), &self.dbms_type_mappings)?;
                copied.tables = converted.tables;
                copied.relationships = converted.relationships;
            }
        }
        if !self.native_types {
            for table in &copied.tables {
                for column in &table.columns {
                    crate::logical_types::validate_definition(&column.data_type, column.length)
                        .map_err(|error| format!("{}.{}: {error}", table.name, column.name))?;
                }
            }
        }
        if self.native_types {
            let dbms = self
                .physical_dbms
                .ok_or("The destination physical model has no DBMS.")?;
            for table in &copied.tables {
                for column in &table.columns {
                    self.registry
                        .get(dbms)
                        .type_declaration(column)
                        .map_err(|error| format!("{}.{}: {error}", table.name, column.name))?;
                }
            }
        }

        let needed = copied
            .tables
            .iter()
            .map(|table| 1 + table.columns.len())
            .sum::<usize>()
            .checked_add(copied.relationships.len())
            .ok_or("Too many clipboard objects.")?;
        let needed = u64::try_from(needed).map_err(|_| "Too many clipboard objects.")?;
        if self
            .diagram
            .next_id
            .checked_add(needed)
            .is_none_or(|next| next == u64::MAX)
        {
            return Err("The destination diagram has no remaining IDs.".into());
        }
        let mut diagram = self.diagram.clone();
        let mut ids = HashMap::new();
        let mut selected = HashSet::new();
        let mut placement_step = 1u64;
        for mut table in copied.tables {
            let old_id = table.id;
            if let Some(metadata) = &mut table.native {
                metadata.foreign_keys.retain(|group, _| {
                    copied.relationships.iter().any(|link| {
                        link.from_table == old_id
                            && link
                                .foreign_key
                                .as_ref()
                                .is_some_and(|part| &part.group == group)
                    })
                });
            }
            let original_name = table.name.clone();
            let conflicts = |name: &str, diagram: &Diagram| {
                diagram.tables.iter().any(|existing| {
                    existing.schema_name.as_deref().map(str::to_lowercase)
                        == table.schema_name.as_deref().map(str::to_lowercase)
                        && existing.name.to_lowercase() == name.to_lowercase()
                })
            };
            if conflicts(&table.name, &diagram) {
                if table
                    .native
                    .as_ref()
                    .is_some_and(|metadata| !can_rename_native(metadata))
                {
                    return Err(format!(
                        "Cannot safely rename '{}' while preserving its native table metadata.",
                        table.qualified_name()
                    ));
                }
                let mut suffix = 1u64;
                loop {
                    let name = format!("{original_name}_{suffix}");
                    if !conflicts(&name, &diagram) {
                        table.name = name;
                        placement_step = placement_step.max(suffix);
                        break;
                    }
                    suffix = suffix.checked_add(1).ok_or("No available table name.")?;
                }
            }
            table.id = diagram.id();
            ids.insert(old_id, table.id);
            selected.insert(table.id);
            let mut column_ids = HashMap::new();
            for column in &mut table.columns {
                let old = column.id;
                column.id = diagram.id();
                ids.insert(old, column.id);
                column_ids.insert(old, column.id);
            }
            table.identity_overrides = table.identity_overrides.into_iter().map(|(old, value)| {
                column_ids.get(&old).copied().map(|id| (id, value))
                    .ok_or("Cannot copy an identity setting for a deleted column.")
            }).collect::<Result<_, _>>()?;
            table.row_version_columns = table.row_version_columns.into_iter().map(|old| {
                column_ids.get(&old).copied().ok_or("Cannot copy a row version setting for a deleted column.")
            }).collect::<Result<_, _>>()?;
            if let Some(metadata) = &mut table.native {
                for column in &mut metadata.original_columns {
                    column.id = *column_ids
                        .get(&column.id)
                        .ok_or("Cannot copy native metadata for a deleted column.")?;
                }
            }
            if let Some(position) = copied.columnar_positions.get(&old_id) {
                diagram.columnar_positions.insert(table.id, *position);
            }
            diagram.tables.push(table);
        }
        let offset = 40.0 * placement_step as f32;
        for table in diagram
            .tables
            .iter_mut()
            .filter(|table| selected.contains(&table.id))
        {
            table.x = (table.x + offset).max(0.0);
            table.y = (table.y + offset).max(0.0);
            if let Some(position) = diagram.columnar_positions.get_mut(&table.id) {
                position[0] += offset;
                position[1] += offset;
            }
        }
        for mut link in copied.relationships {
            link.id = diagram.id();
            link.from_table = ids[&link.from_table];
            link.from_column = ids[&link.from_column];
            link.to_table = ids[&link.to_table];
            link.to_column = ids[&link.to_column];
            if let Some(part) = &mut link.foreign_key {
                part.from_table = link.from_table;
                part.from_column = link.from_column;
                part.to_table = link.to_table;
                part.to_column = link.to_column;
            }
            diagram.relationships.push(link);
        }
        let synchronized: Vec<_> = diagram.tables.iter()
            .filter(|table| selected.contains(&table.id) && table.sync_key)
            .map(|table| (table.id, table.name.clone()))
            .collect();
        for (id, name) in synchronized {
            diagram.sync_lookup_key(id, &name)?;
        }
        self.diagram = diagram;
        self.apply_selection(selected);
        if self.active_tab == DesignTab::Columnar {
            let original = self.begin_columnar();
            columnar::make_room(&mut self.diagram, &self.selected_tables);
            self.end_columnar(original);
        }
        Ok(())
    }

    pub fn diagram_clipboard_shortcuts(&mut self, ctx: &egui::Context) {
        if !self.history_available()
            || ctx.egui_wants_keyboard_input()
            || ctx.input(|input| input.pointer.any_down())
        {
            return;
        }
        if !matches!(
            self.active_tab,
            DesignTab::Logical
                | DesignTab::Columnar
                | DesignTab::Physical(_, _)
                | DesignTab::PhysicalColumnar(_, _)
                | DesignTab::ViewDiagram(_)
        ) {
            return;
        }
        let selected_columns = self.selected_column_clipboard();
        let events = ctx.input_mut(|input| {
            let mut events = Vec::new();
            input.events.retain(|event| match event {
                egui::Event::Copy => {
                    events.push(event.clone());
                    false
                }
                egui::Event::Paste(_) | egui::Event::PasteImage(_) if selected_columns.is_some() => {
                    events.push(egui::Event::Paste(selected_columns.clone().unwrap()));
                    false
                }
                egui::Event::Paste(text) if text.starts_with(PREFIX) || text.starts_with(COLUMN_PREFIX) => {
                    events.push(event.clone());
                    false
                }
                _ => true,
            });
            events
        });
        for event in events {
            if let Some((model, physical, columnar)) = self.active_tab.physical() {
                self.ensure_physical_editor(model, physical, columnar);
            }
            if matches!(event, egui::Event::Paste(_)) {
                self.record_history(None);
            }
            let view_diagram = matches!(self.active_tab, DesignTab::ViewDiagram(_));
            let pasted_text = match &event {
                egui::Event::Paste(text) => Some(text.clone()),
                _ => None,
            };
            let mut copied_text = None;
            let editor = match self.active_tab {
                DesignTab::Physical(model, physical) => {
                    self.physical_editor_mut(model, physical, false)
                }
                DesignTab::PhysicalColumnar(model, physical) => {
                    self.physical_editor_mut(model, physical, true)
                }
                DesignTab::ViewDiagram(id) => self
                    .view_diagrams
                    .get_mut(&id)
                    .map(|view| &mut *view.editor),
                _ => Some(&mut *self),
            };
            let Some(editor) = editor else { continue };
            let result = match event {
                egui::Event::Copy => if editor.selected_column.is_some() && !view_diagram {
                    editor.copy_selected_columns()
                } else {
                    editor.copy_selected_tables()
                }.map(|text| {
                    copied_text = text;
                }),
                egui::Event::Paste(_) if view_diagram => Err(
                    "Tables and columns cannot be pasted into a view designer's SQL-derived diagram.".into(),
                ),
                egui::Event::Paste(text) if text.starts_with(COLUMN_PREFIX) => editor.paste_columns(&text),
                egui::Event::Paste(text) => editor.paste_tables(&text),
                _ => unreachable!(),
            };
            if let Err(error) = result {
                self.error = Some(format!("Clipboard: {error}"));
                continue;
            }
            if let Some(text) = copied_text {
                if let Err(error) = self.remember_diagram_clipboard(text.clone()) {
                    self.error = Some(format!("Clipboard: {error}"));
                    continue;
                }
                ctx.copy_text(text);
            }
            if let Some(text) = pasted_text {
                let existing = self.clipboard_history.lock().expect("clipboard history lock")
                    .entries.iter().position(|entry| entry.text == text);
                if let Some(index) = existing {
                    self.clipboard_history.lock().expect("clipboard history lock").selected = Some(index);
                } else if let Err(error) = self.remember_diagram_clipboard(text) {
                    self.error = Some(format!("Clipboard: {error}"));
                }
            }
            if let Some((model, physical, columnar)) = self.active_tab.physical() {
                self.sync_physical_editor(model, physical, columnar);
            }
            self.record_history(None);
            ctx.request_repaint();
        }
    }
}
