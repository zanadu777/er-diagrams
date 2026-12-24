use super::{TableDetailsConfig, TableEdit, TypeRules};
use crate::diagram::{Relationship, Table, TableKind};
use eframe::egui;

pub struct TableDetails<'a> {
    pub table: &'a Table,
    pub tables: &'a [Table],
    pub relationships: &'a [Relationship],
    pub config: TableDetailsConfig<'a>,
}

impl TableDetails<'_> {
    pub fn show(&self, ui: &mut egui::Ui) -> Vec<TableEdit> {
        ui.push_id(self.config.id, |ui| {
            let mut edits = Vec::new();
            if self.config.show_header {
                ui.heading("Table");
                if self.config.editable {
                    if let Some(schema_name) = &self.table.schema_name {
                        let mut schema_name = schema_name.clone();
                        ui.horizontal(|ui| {
                            ui.label("Schema");
                            if ui.text_edit_singleline(&mut schema_name).changed() {
                                edits.push(TableEdit::RenameSchema(schema_name));
                            }
                        });
                    }
                    let mut name = self.table.name.clone();
                    ui.horizontal(|ui| {
                        ui.label(if self.table.schema_name.is_some() {
                            "Table name"
                        } else {
                            "Name"
                        });
                        if ui.text_edit_singleline(&mut name).changed() {
                            edits.push(TableEdit::Rename(name.clone()));
                        }
                        if super::trash_button::trash_button(ui, "Delete table").clicked() {
                            edits.push(TableEdit::DeleteTable);
                        }
                    });
                    for (kind, label) in [
                        (TableKind::Lookup, "Lookup table"),
                        (TableKind::Subtype, "Subtype table"),
                        (TableKind::Join, "Join table"),
                    ] {
                        let mut selected = self.table.kind() == kind;
                        if ui.checkbox(&mut selected, label).changed() {
                            edits.push(TableEdit::SetKind(if selected {
                                kind
                            } else {
                                TableKind::Standard
                            }));
                        }
                    }
                    if self.table.is_lookup {
                        let mut specified_values = self.table.specified_values;
                        if ui.checkbox(&mut specified_values, "Specified values")
                            .on_hover_text("Enter rows to include when scripting this lookup table.")
                            .changed()
                        {
                            edits.push(TableEdit::SetSpecifiedValues(specified_values));
                        }
                        let mut sync_key = self.table.sync_key;
                        if ui.checkbox(&mut sync_key, "Sync key")
                            .on_hover_text("Keep the single primary key named <table>_Id.")
                            .changed()
                        {
                            edits.push(TableEdit::SetSyncKey(sync_key));
                        }
                    }
                } else {
                    let name = self.table.qualified_name();
                    ui.strong(format!("{}{}", name, self.config.name_suffix.unwrap_or("")));
                    ui.label("Read-only table details");
                    if self.table.kind() != TableKind::Standard {
                        ui.label(format!("{} table", self.table.kind().label()));
                    }
                    if self.table.is_lookup {
                        if self.table.sync_key {
                            ui.label("Sync key");
                        }
                    }
                }
                if let Some(depth) = self.config.depth {
                    let value = match depth {
                        crate::diagram::DependencyDepth::Level(level) => level.to_string(),
                        crate::diagram::DependencyDepth::Cyclic => "Cyclic".into(),
                    };
                    ui.label(format!("Dependency depth: {value}"));
                }
                ui.separator();
                ui.heading("Columns");
            }
            ui.scope(|ui| {
                ui.spacing_mut().scroll.floating = false;
                egui::ScrollArea::horizontal()
                    .id_salt("columns_scroll")
                    .show(ui, |ui| {
                        self.columns(ui, &mut edits);
                    });
            });
            if self.config.show_header
                && self.config.editable
                && ui.button("+ Add column").clicked()
            {
                edits.push(TableEdit::AddColumn);
            }
            if self.config.show_header && self.table.is_lookup && self.table.specified_values {
                ui.separator();
                ui.heading("Specified values");
                ui.label(if self.config.editable {
                    "Right-click a cell to set NULL; a blank cell is an empty string."
                } else {
                    "NULL is distinct from an empty string."
                });
                self.lookup_values(ui, &mut edits);
                if self.config.editable && ui.button("+ Add row").clicked() {
                    edits.push(TableEdit::AddLookupRow);
                }
            }
            if self.config.show_relationships {
                ui.separator();
                ui.heading("Relationships");
                self.links(ui, &mut edits);
            }
            if self.config.show_header && matches!(self.config.types, TypeRules::Native(_)) {
                super::indexes::show(ui, self.table);
            }
            edits
        })
        .inner
    }

    fn lookup_values(&self, ui: &mut egui::Ui, edits: &mut Vec<TableEdit>) {
        const WIDTH: f32 = 140.0;
        const HEIGHT: f32 = 22.0;
        let border = ui.visuals().widgets.noninteractive.bg_stroke;
        let header_fill = ui.visuals().widgets.noninteractive.bg_fill;
        egui::ScrollArea::horizontal().id_salt("lookup_values_scroll").show(ui, |ui| {
            egui::Grid::new(("lookup_values", self.config.id, self.table.id))
                .spacing([0.0, 0.0]).show(ui, |ui| {
                    egui::Frame::new().stroke(border).fill(header_fill).show(ui, |ui| {
                        ui.add_sized([32.0, HEIGHT], egui::Label::new("#"));
                    });
                    for column in &self.table.columns {
                        egui::Frame::new().stroke(border).fill(header_fill).show(ui, |ui| {
                            ui.add_sized([WIDTH, HEIGHT], egui::Label::new(egui::RichText::new(&column.name).strong()).truncate())
                                .on_hover_text(&column.name);
                        });
                    }
                    ui.end_row();
                    let row_count = self.table.lookup_rows.len()
                        + usize::from(self.config.editable || self.table.lookup_rows.is_empty());
                    for row_index in 0..row_count {
                        let new_row = row_index == self.table.lookup_rows.len();
                        egui::Frame::new().stroke(border).fill(header_fill).show(ui, |ui| {
                            let number = if new_row {
                                if self.config.editable { "*" } else { "" }.to_owned()
                            } else {
                                (row_index + 1).to_string()
                            };
                            ui.add_sized([32.0, HEIGHT], egui::Label::new(number));
                        });
                        for (column_index, column) in self.table.columns.iter().enumerate() {
                            ui.push_id((row_index, column.id), |ui| {
                                egui::Frame::new().stroke(border).show(ui, |ui| {
                                    if new_row && !self.config.editable {
                                        ui.allocate_space(egui::vec2(WIDTH, HEIGHT));
                                    } else if self.table.column_is_identity(column) {
                                        ui.add_sized([WIDTH, HEIGHT], egui::Label::new(egui::RichText::new("Generated").weak()))
                                            .on_hover_text("Identity values are generated by the database.");
                                    } else {
                                        let value = self.table.lookup_rows.get(row_index)
                                            .and_then(|row| row.get(column_index))
                                            .cloned().unwrap_or_else(|| Some(String::new()));
                                        let mut text = value.clone().unwrap_or_default();
                                        let hint = if new_row { "Type here" } else if value.is_none() { "NULL" } else { "" };
                                        let response = ui.add_enabled(
                                            self.config.editable,
                                            egui::TextEdit::singleline(&mut text).frame(egui::Frame::new())
                                                .desired_width(WIDTH).min_size(egui::vec2(WIDTH, HEIGHT))
                                                .hint_text(egui::RichText::new(hint).italics()),
                                        );
                                        let mut change = if response.changed() { Some(Some(text)) } else { None };
                                        if self.config.editable {
                                            response.context_menu(|ui| {
                                                if ui.button("Set NULL").clicked() {
                                                    change = Some(None);
                                                    ui.close();
                                                }
                                                if ui.button("Set empty string").clicked() {
                                                    change = Some(Some(String::new()));
                                                    ui.close();
                                                }
                                            });
                                        }
                                        if let Some(value) = change {
                                            edits.push(if new_row {
                                                TableEdit::AppendLookupValue { row: row_index, column: column.id, value }
                                            } else {
                                                TableEdit::SetLookupValue { row: row_index, column: column.id, value }
                                            });
                                        }
                                    }
                                });
                            });
                        }
                        if self.config.editable && !new_row && super::trash_button::trash_button(ui, "Delete row").clicked() {
                            edits.push(TableEdit::RemoveLookupRow(row_index));
                        }
                        ui.end_row();
                    }
                });
        });
    }

    pub fn columns(&self, ui: &mut egui::Ui, edits: &mut Vec<TableEdit>) -> f32 {
        let logical = matches!(self.config.types, TypeRules::Logical(_));
        let validation = match self.config.types {
            TypeRules::Native(Some(dialect)) => Some(super::super::table_type_cache::TableTypeCache::get(
                ui.ctx(), self.config.id.with(("details_types", self.table.id)), &self.table.columns, dialect)),
            _ => None,
        };
        let name_width = self.table.columns.iter()
            .map(|column| text_width(ui, &column.name, 120.0))
            .fold(120.0_f32, f32::max);
        let type_texts = self.table.columns.iter().map(|column| match self.config.types {
            TypeRules::Logical(_) => Ok(column.data_type.clone()),
            TypeRules::Native(Some(dialect)) => self.config.identifier_quoting.format_type(&column.data_type, dialect),
            TypeRules::Native(None) => Ok(column.data_type.clone()),
        }).collect::<Vec<_>>();
        let type_width = self.table.columns.iter().zip(&type_texts)
            .map(|(column, text)| text_width(ui, text.as_deref().unwrap_or(&column.data_type), 90.0)
                + if logical { 24.0 } else { 0.0 })
            .fold(90.0_f32, f32::max);
        egui::Grid::new(("columns", self.config.id, self.table.id))
            .striped(true)
            .spacing([8.0, 3.0])
            .show(ui, |ui| {
                for label in [
                    "PK",
                    "Column name",
                    if logical {
                        "Logical type"
                    } else {
                        "Native type"
                    },
                    "Length",
                    "Identity",
                    "Allow nulls",
                    "Keys",
                ] {
                    ui.label(label);
                }
                if self.config.editable {
                    ui.label("");
                }
                ui.end_row();
                for (index, (original, type_text)) in self.table.columns.iter().zip(&type_texts).enumerate() {
                    let mut column = original.clone();
                    let identity = self.table.column_is_identity(original);
                    let identity_available = match self.config.types {
                        TypeRules::Logical(_) => original.data_type.trim().eq_ignore_ascii_case("INTEGER"),
                        TypeRules::Native(Some(dialect)) if dialect.dbms() == crate::diagram::models::Dbms::PostgreSql =>
                            Table::identity_type_supported(&original.data_type),
                        _ => false,
                    } || self.table.identity_overrides.get(&column.id) == Some(&true);
                    let display_type = type_text.as_deref().unwrap_or(&original.data_type);
                    let alias = if logical { None } else {
                        crate::ddl::metadata::alias_column_metadata(self.table, original)
                    };
                    let tooltip = alias.and_then(|metadata| metadata.alias_base_type.as_ref()).map(|base|
                        format!("Alias type: {}\nUnderlying type: {base}\nThe length is inherited from the alias definition, not set on this column.",
                            display_type));
                    if self.config.editable {
                        ui.push_id(("pk", column.id), |ui| {
                            ui.add_enabled(!self.table.sync_key, egui::Checkbox::new(&mut column.primary_key, ""))
                                .on_disabled_hover_text("Turn off Sync key to change primary-key membership.")
                        });
                        ui.add_enabled(
                            !(self.table.sync_key && column.primary_key),
                            egui::TextEdit::singleline(&mut column.name)
                                .id_salt(("name", column.id))
                                .desired_width(name_width)
                                .min_size(egui::vec2(name_width, 0.0)),
                        ).on_disabled_hover_text("Turn off Sync key to rename the synchronized primary key.");
                        match self.config.types {
                            TypeRules::Logical(types) => {
                                super::controls::type_selector_with_width(
                                    ui,
                                    column.id,
                                    &mut column.data_type,
                                    types,
                                    type_width,
                                );
                                if column.data_type != original.data_type {
                                    column.length = None;
                                }
                            }
                            TypeRules::Native(_) => {
                                let mut text = display_type.to_owned();
                                let response = ui.add(
                                    egui::TextEdit::singleline(&mut text)
                                        .id_salt(("type", column.id))
                                        .desired_width(type_width)
                                        .min_size(egui::vec2(type_width, 0.0)),
                                );
                                if response.changed() && text != display_type {
                                    column.data_type = text;
                                }
                                if let Some(tooltip) = &tooltip {
                                    response.on_hover_text(tooltip);
                                }
                            }
                        }
                        if let Some(metadata) = alias {
                            ui.label(
                                metadata
                                    .alias_length
                                    .map_or_else(|| "-".into(), |value| value.to_string()),
                            )
                            .on_hover_text(tooltip.as_deref().unwrap_or(""));
                        } else if logical
                            && crate::logical_types::supports_length(&column.data_type)
                        {
                            ui.push_id(("length", column.id), |ui| {
                                super::controls::length_editor(
                                    ui,
                                    &column.data_type,
                                    &mut column.length,
                                )
                            });
                        } else if logical {
                            ui.label("-");
                        } else {
                            ui.push_id(("length", column.id), |ui| length(ui, &mut column.length));
                        }
                        if identity_available {
                            let mut checked = identity;
                            let blocked = !identity && self.table.imported_column_metadata(original)
                                .is_some_and(|metadata| metadata.computed.is_some() || metadata.default.is_some());
                            if ui.push_id(("identity", column.id), |ui| {
                                ui.add_enabled(!blocked, egui::Checkbox::new(&mut checked, ""))
                                    .on_hover_text("Generate values automatically for this integer column.")
                                    .on_disabled_hover_text("The imported column already has a default or generated expression.")
                            }).inner.changed() {
                                edits.push(TableEdit::SetIdentity { column: column.id, enabled: checked });
                            }
                        } else {
                            ui.label("");
                        }
                        ui.push_id(("nullable", column.id), |ui| {
                            ui.add_enabled(!identity, egui::Checkbox::new(&mut column.nullable, ""))
                                .on_disabled_hover_text("Identity columns cannot allow NULL.")
                        });
                    } else {
                        ui.label(if column.primary_key { "Yes" } else { "No" });
                        let name = if self.config.linked_column == Some(column.id) {
                            format!("{} <-", column.name)
                        } else {
                            column.name.clone()
                        };
                        if self.config.linked_column == Some(column.id) {
                            let size = egui::TextStyle::Body.resolve(ui.style()).size;
                            ui.label(
                                egui::RichText::new(name).font(egui::FontId::new(
                                    size,
                                    ::logical_grid::bold_font_family(),
                                )),
                            );
                        } else {
                            ui.label(name);
                        }
                        let response = ui.label(display_type);
                        if let Some(tooltip) = &tooltip {
                            response.on_hover_text(tooltip);
                        } else if logical {
                            response.on_hover_text(crate::logical_types::description(&column.data_type));
                        }
                        ui.label(
                            alias
                                .and_then(|metadata| metadata.alias_length)
                                .or(column.length)
                                .map_or_else(|| "-".into(), |value| value.to_string()),
                        );
                        ui.label(if identity_available { if identity { "Yes" } else { "No" } } else { "-" });
                        ui.label(if column.nullable { "Yes" } else { "No" });
                    }
                    let foreign = self.relationships.iter().any(|link| {
                        link.from_table == self.table.id && link.from_column == column.id
                    });
                    ui.label(match (column.primary_key, foreign) {
                        (true, true) => "PK, FK",
                        (true, false) => "PK",
                        (false, true) => "FK",
                        _ => "",
                    });
                    if column != *original {
                        edits.push(TableEdit::UpdateColumn(column.clone()));
                    }
                    if self.config.editable
                        && ui
                            .push_id(("remove", column.id), |ui| {
                                ui.add_enabled_ui(!(self.table.sync_key && column.primary_key), |ui| {
                                    super::trash_button::trash_button(ui, &format!("Remove column {}", column.name))
                                }).inner.on_disabled_hover_text("Turn off Sync key to remove the primary key.")
                            })
                            .inner
                            .clicked()
                    {
                        edits.push(TableEdit::RemoveColumn(column.id));
                    }
                    let error = match self.config.types {
                        TypeRules::Native(Some(dialect)) => if column == *original {
                            validation.as_ref().and_then(|cache| cache.errors[index].clone())
                        } else {
                            crate::ddl::column_type_error(&column, dialect)
                        },
                        TypeRules::Logical(_) => crate::logical_types::validate_definition(
                            &column.data_type, column.length).err(),
                        TypeRules::Native(None) => None,
                    };
                    if let Some(error) = error {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    } else if let Err(error) = type_text {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                    ui.end_row();
                }
            })
            .response
            .rect
            .width()
    }

    fn links(&self, ui: &mut egui::Ui, edits: &mut Vec<TableEdit>) {
        if self.config.editable {
            let id = ui.scope_id().with("relationship_selection");
            let mut selection = ui.ctx().data_mut(|data| {
                data.get_temp::<(Option<u64>, Option<u64>, Option<u64>)>(id)
                    .unwrap_or_default()
            });
            super::controls::select_column(ui, "Source", &mut selection.0, &self.table.columns);
            let old_target = selection.1;
            egui::ComboBox::from_id_salt("target_table")
                .selected_text(
                    self.tables
                        .iter()
                        .find(|table| Some(table.id) == selection.1)
                        .map_or("Select table", |table| &table.name),
                )
                .show_ui(ui, |ui| {
                    for table in self.tables {
                        ui.selectable_value(&mut selection.1, Some(table.id), &table.name);
                    }
                });
            if old_target != selection.1 {
                selection.2 = None;
            }
            if let Some(table) = self
                .tables
                .iter()
                .find(|table| Some(table.id) == selection.1)
            {
                super::controls::select_column(ui, "Target", &mut selection.2, &table.columns);
            }
            let link = selection.0.zip(selection.1).zip(selection.2);
            let valid = link.is_some_and(|((source, target), column)| {
                self.table.columns.iter().any(|c| c.id == source)
                    && self
                        .tables
                        .iter()
                        .any(|t| t.id == target && t.columns.iter().any(|c| c.id == column))
                    && (self.table.id != target || source != column)
                    && !self.relationships.iter().any(|r| {
                        r.from_table == self.table.id
                            && r.from_column == source
                            && r.to_table == target
                            && r.to_column == column
                    })
            });
            if ui
                .add_enabled(valid, egui::Button::new("+ Add relationship"))
                .clicked()
            {
                if let Some(((from_column, to_table), to_column)) = link {
                    edits.push(TableEdit::AddRelationship {
                        from_column,
                        to_table,
                        to_column,
                    });
                }
            }
            ui.ctx().data_mut(|data| data.insert_temp(id, selection));
        }
        for link in self
            .relationships
            .iter()
            .filter(|link| link.from_table == self.table.id || link.to_table == self.table.id)
        {
            ui.push_id(link.id, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "{} -> {}",
                        self.column_label(link.from_table, link.from_column),
                        self.column_label(link.to_table, link.to_column)
                    ));
                    let remove_label = if link.foreign_key.as_ref().is_some_and(|part| part.count > 1) {
                        "Remove composite foreign key"
                    } else {
                        "Remove relationship"
                    };
                    if self.config.editable && super::trash_button::trash_button(ui, remove_label).clicked() {
                        edits.push(TableEdit::RemoveRelationship(link.id));
                    }
                })
            });
        }
    }

    fn column_label(&self, table: u64, column: u64) -> String {
        self.tables
            .iter()
            .find(|candidate| candidate.id == table)
            .and_then(|table| {
                table
                    .columns
                    .iter()
                    .find(|candidate| candidate.id == column)
                    .map(|column| format!("{}.{}", table.name, column.name))
            })
            .unwrap_or_else(|| "Invalid column".into())
    }
}

fn text_width(ui: &egui::Ui, text: &str, minimum: f32) -> f32 {
    (ui.painter()
        .layout_no_wrap(
            text.into(),
            egui::TextStyle::Body.resolve(ui.style()),
            ui.visuals().text_color(),
        )
        .size()
        .x
        + 20.0)
        .clamp(minimum, 360.0)
}

fn length(ui: &mut egui::Ui, value: &mut Option<u32>) {
    let mut number = value.unwrap_or(0);
    if ui
        .add(
            egui::DragValue::new(&mut number)
                .range(0..=u32::MAX)
                .custom_formatter(|value, _| {
                    if value == 0.0 {
                        String::new()
                    } else {
                        format!("{value:.0}")
                    }
                }),
        )
        .on_hover_text(
            "Blank means no separate length. Native type parameters may contain the size.",
        )
        .changed()
    {
        *value = (number != 0).then_some(number);
    }
}
