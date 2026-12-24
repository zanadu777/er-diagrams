use super::*;
use crate::diagram::models::{Dbms, Schema};
use serde::{Deserialize, Serialize};

const PREFIX: &str = "er-diagrams:tables:v1\n";

#[derive(Serialize, Deserialize)]
struct TableClipboard {
    native_types: bool,
    dbms: Option<Dbms>,
    tables: Vec<Table>,
    relationships: Vec<Relationship>,
    columnar_positions: std::collections::BTreeMap<u64, [f32; 2]>,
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
                    crate::physical_generation::generate(&schema, self.registry.get(dbms))?;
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
        let events = ctx.input_mut(|input| {
            let mut events = Vec::new();
            input.events.retain(|event| match event {
                egui::Event::Copy => {
                    events.push(event.clone());
                    false
                }
                egui::Event::Paste(text) if text.starts_with(PREFIX) => {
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
                egui::Event::Copy => editor.copy_selected_tables().map(|text| {
                    if let Some(text) = text {
                        ctx.copy_text(text);
                    }
                }),
                egui::Event::Paste(_) if view_diagram => Err(
                    "Tables cannot be pasted into a view designer's SQL-derived diagram.".into(),
                ),
                egui::Event::Paste(text) => editor.paste_tables(&text),
                _ => unreachable!(),
            };
            if let Err(error) = result {
                self.error = Some(format!("Clipboard: {error}"));
                continue;
            }
            if let Some((model, physical, columnar)) = self.active_tab.physical() {
                self.sync_physical_editor(model, physical, columnar);
            }
            self.record_history(None);
            ctx.request_repaint();
        }
    }
}
