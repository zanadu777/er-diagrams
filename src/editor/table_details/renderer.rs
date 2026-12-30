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
        self.show_inner(ui, None)
    }

    pub fn show_with_column_colors(
        &self, ui: &mut egui::Ui, header: egui::Color32, alternate: egui::Color32,
    ) -> Vec<TableEdit> {
        self.show_inner(ui, Some((header, alternate)))
    }

    fn show_inner(&self, ui: &mut egui::Ui, colors: Option<(egui::Color32, egui::Color32)>) -> Vec<TableEdit> {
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
                    let mut kind = self.table.kind();
                    ui.horizontal(|ui| {
                        ui.label("Table type");
                        egui::ComboBox::from_id_salt("table_kind")
                            .selected_text(kind.label())
                            .show_ui(ui, |ui| {
                                for option in [TableKind::Standard, TableKind::Lookup, TableKind::Subtype, TableKind::Join] {
                                    ui.selectable_value(&mut kind, option, option.label());
                                }
                            });
                    });
                    if kind != self.table.kind() {
                        edits.push(TableEdit::SetKind(kind));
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
            let mut column_errors = Vec::new();
            ui.scope(|ui| {
                ui.spacing_mut().scroll.floating = false;
                egui::ScrollArea::horizontal()
                    .id_salt("columns_scroll")
                    .show(ui, |ui| {
                        self.columns_with_colors(ui, &mut edits, colors, &mut column_errors);
                    });
            });
            Self::show_column_errors(ui, &column_errors);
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
                                    } else if self.table.column_is_identity(column) || self.table.column_is_row_version(column) {
                                        ui.add_sized([WIDTH, HEIGHT], egui::Label::new(egui::RichText::new("Generated").weak()))
                                            .on_hover_text("Values are generated by the database.");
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
        self.columns_with_colors(ui, edits, None, &mut Vec::new())
    }

    pub(crate) fn columns_and_errors(
        &self,
        ui: &mut egui::Ui,
        edits: &mut Vec<TableEdit>,
        errors: &mut Vec<String>,
    ) -> f32 {
        self.columns_with_colors(ui, edits, None, errors)
    }

    pub(crate) fn show_column_errors(ui: &mut egui::Ui, errors: &[String]) {
        for error in errors {
            ui.add(
                egui::Label::new(egui::RichText::new(error).color(ui.visuals().error_fg_color))
                    .wrap(),
            );
        }
    }

    fn columns_with_colors(
        &self, ui: &mut egui::Ui, edits: &mut Vec<TableEdit>, colors: Option<(egui::Color32, egui::Color32)>,
        errors: &mut Vec<String>,
    ) -> f32 {
        let logical = matches!(self.config.types, TypeRules::Logical(_));
        let validation = match self.config.types {
            TypeRules::Native(Some(dialect)) => Some(super::super::table_type_cache::TableTypeCache::get(
                ui.ctx(), self.config.id.with(("details_types", self.table.id)), &self.table.columns, dialect)),
            _ => None,
        };
        let name_width = self.table.columns.iter()
            .map(|column| text_width(ui, &column.name, 120.0))
            .fold(120.0_f32, f32::max);
        let native_lengths: Vec<_> = self.table.columns.iter().map(|column| match self.config.types {
            TypeRules::Native(Some(dialect)) => dialect.native_length_parts(&column.data_type, column.length),
            _ => None,
        }).collect();
        let type_texts = self.table.columns.iter().zip(&native_lengths).map(|(column, native_length)| match self.config.types {
            TypeRules::Logical(_) => Ok(column.data_type.clone()),
            TypeRules::Native(Some(dialect)) => self.config.identifier_quoting.format_type(
                native_length.as_ref().map_or(&column.data_type, |(base, _)| base),
                dialect,
            ),
            TypeRules::Native(None) => Ok(column.data_type.clone()),
        }).collect::<Vec<_>>();
        let type_width = self.table.columns.iter().zip(&type_texts)
            .map(|(column, text)| text_width(ui, text.as_deref().unwrap_or(&column.data_type), 90.0)
                + if logical { 24.0 } else { 0.0 })
            .fold(90.0_f32, f32::max);
        let selected_rows: Vec<_> = self.table.columns.iter().map(|column|
            self.config.selected_column == Some(column.id)
                || self.config.selected_columns.is_some_and(|selected|
                    selected.contains(&(self.table.id, column.id)))).collect();
        let selected_fill = if ui.visuals().dark_mode {
            egui::Color32::from_rgb(39, 70, 94)
        } else {
            egui::Color32::from_rgb(212, 233, 251)
        };
        egui::Grid::new(("columns", self.config.id, self.table.id))
            .with_row_color(move |row, style| {
                if row == 0 && colors.is_some() {
                    colors.map(|(header, _)| header)
                } else if row > 0 && selected_rows.get(row - 1) == Some(&true) {
                    Some(selected_fill)
                } else if row % 2 == 1 {
                    Some(colors.map_or(style.visuals.faint_bg_color, |(_, alternate)| alternate))
                } else {
                    None
                }
            })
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
                    let mut native_length = native_lengths[index].clone();
                    let mut length_draft_error = None;
                    let identity = self.table.column_is_identity(original);
                    let row_version = self.table.row_version_columns.contains(&original.id);
                    let identity_available = match self.config.types {
                        TypeRules::Logical(_) => original.data_type.trim().eq_ignore_ascii_case("INTEGER"),
                        TypeRules::Native(Some(dialect)) if dialect.dbms() == crate::diagram::models::Dbms::PostgreSql =>
                            Table::identity_type_supported(&original.data_type),
                        _ => false,
                    } && !row_version || identity;
                    let display_type = type_text.as_deref().unwrap_or(&original.data_type);
                    let initial_error = match self.config.types {
                        TypeRules::Native(Some(_)) =>
                            validation.as_ref().and_then(|cache| cache.errors[index].clone()),
                        TypeRules::Logical(_) =>
                            crate::logical_types::validate_definition(&original.data_type, original.length).err(),
                        TypeRules::Native(None) => None,
                    };
                    let error_fill = if ui.visuals().dark_mode {
                        egui::Color32::from_rgb(92, 40, 42)
                    } else {
                        egui::Color32::from_rgb(255, 220, 220)
                    };
                    let alias = if logical { None } else {
                        crate::ddl::metadata::alias_column_metadata(self.table, original)
                    };
                    let tooltip = alias.and_then(|metadata| metadata.alias_base_type.as_ref()).map(|base|
                        format!("Alias type: {}\nUnderlying type: {base}\nThe length is inherited from the alias definition, not set on this column.",
                            display_type));
                    if self.config.editable {
                        ui.push_id(("pk", column.id), |ui| {
                            ui.add_enabled(!self.table.sync_key && !row_version, egui::Checkbox::new(&mut column.primary_key, ""))
                                .on_disabled_hover_text(if row_version { "Row version columns cannot be primary keys." } else { "Turn off Sync key to change primary-key membership." })
                        });
                        let name_edit = egui::TextEdit::singleline(&mut column.name)
                            .id_salt(("name", column.id))
                            .desired_width(name_width)
                            .min_size(egui::vec2(name_width, 0.0));
                        let selected = self.config.selected_column == Some(column.id)
                            || self.config.selected_columns.is_some_and(|selected|
                                selected.contains(&(self.table.id, column.id)));
                        let name_edit = if initial_error.is_some() {
                            name_edit.background_color(error_fill)
                                .text_color(ui.visuals().error_fg_color)
                        } else if selected {
                            name_edit.background_color(selected_fill)
                        } else {
                            name_edit
                        };
                        let name_response = ui.add_enabled(
                            !(self.table.sync_key && column.primary_key),
                            name_edit,
                        ).on_disabled_hover_text("Turn off Sync key to rename the synchronized primary key.");
                        if let Some(error) = initial_error.as_deref() {
                            name_response.on_hover_text(error);
                        }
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
                            TypeRules::Native(dialect) => {
                                let mut text = display_type.to_owned();
                                let logical_type = self.config.logical_table
                                    .and_then(|table| table.columns.iter().find(|logical|
                                        logical.name == original.name))
                                    .map(|column| column.data_type.as_str());
                                let mut picked = false;
                                let response = ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    let type_edit = egui::TextEdit::singleline(&mut text)
                                        .id_salt(("type", column.id))
                                        .desired_width(type_width)
                                        .min_size(egui::vec2(type_width, 0.0));
                                    let type_edit = if initial_error.is_some() {
                                        type_edit.background_color(error_fill)
                                            .text_color(ui.visuals().error_fg_color)
                                    } else if selected {
                                        type_edit.background_color(selected_fill)
                                    } else {
                                        type_edit
                                    };
                                    let response = ui.add_enabled(!row_version, type_edit)
                                        .on_disabled_hover_text("This BIGINT is maintained by row version triggers.");
                                    if let Some(dialect) = dialect {
                                        ui.add_enabled_ui(!row_version, |ui| {
                                            if let Some(name) = super::native_types::dropdown(
                                                ui, ("native_type_choices", column.id), dialect, logical_type, &text, false,
                                            ) {
                                                text = name.to_owned();
                                                picked = true;
                                            }
                                        });
                                    }
                                    response
                                }).inner;
                                if let Some(error) = initial_error.as_deref() {
                                    response.clone().on_hover_text(error);
                                }
                                if (response.changed() || picked) && text != display_type {
                                    if text.contains('(')
                                        && let Some(parts) = dialect
                                        .and_then(|dialect| dialect.native_length_parts(&text, None))
                                    {
                                        column.data_type = text;
                                        column.length = None;
                                        native_length = Some(parts);
                                    } else if let Some((_, length)) = &native_length
                                        && let Some(base) = dialect.and_then(|dialect| dialect.native_length_base(&text))
                                    {
                                        column.data_type = if length.is_empty() {
                                            base.to_owned()
                                        } else {
                                            format!("{base}({length})")
                                        };
                                        column.length = None;
                                        native_length = Some((base.to_owned(), length.clone()));
                                    } else {
                                        column.data_type = text;
                                        native_length = None;
                                    }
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
                        } else if let Some((base, current_length)) = &native_length {
                            let mut value = current_length.clone();
                            let response = ui.push_id(("length", column.id), |ui| {
                                super::controls::length_text_edit(ui, &mut value, initial_error.as_deref())
                            }).inner;
                            if let Some(error) = initial_error.as_deref() {
                                response.clone().on_hover_text(error);
                            } else if let TypeRules::Native(Some(dialect)) = self.config.types
                                && let Some(hint) = dialect.native_length_hint()
                            {
                                response.clone().on_hover_text(hint);
                            }
                            if response.changed() {
                                let value = value.trim();
                                column.length = None;
                                if value.is_empty() {
                                    column.data_type = base.clone();
                                } else {
                                    column.data_type = format!("{base}({value})");
                                }
                            }
                        } else if logical
                            && crate::logical_types::supports_length(&column.data_type)
                        {
                            length_draft_error = ui.push_id(("length", column.id), |ui| {
                                super::controls::numeric_length_editor(
                                    ui,
                                    &mut column.length,
                                    initial_error.as_deref(),
                                    if column.data_type.trim().eq_ignore_ascii_case("TEXT") {
                                        "Maximum characters. Blank (or 0) means unspecified."
                                    } else {
                                        "Maximum bytes. Blank (or 0) means unspecified."
                                    },
                                )
                            }).inner;
                        } else if logical {
                            ui.label("-");
                        } else {
                            length_draft_error = ui.push_id(("length", column.id), |ui| {
                                super::controls::numeric_length_editor(
                                    ui,
                                    &mut column.length,
                                    initial_error.as_deref(),
                                    "Blank means no separate length. Native type parameters may contain the size.",
                                )
                            }).inner;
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
                            ui.add_enabled(!identity && !row_version, egui::Checkbox::new(&mut column.nullable, ""))
                                .on_disabled_hover_text("Identity and row version columns cannot allow NULL.")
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
                        if let Some((_, length)) = &native_length {
                            ui.label(length);
                        } else {
                            ui.label(
                                alias
                                    .and_then(|metadata| metadata.alias_length)
                                    .or(column.length)
                                    .map_or_else(|| "-".into(), |value| value.to_string()),
                            );
                        }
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
                    if let Some(error) = length_draft_error.as_ref().or(error.as_ref()).or_else(|| type_text.as_ref().err()) {
                        errors.push(format!("{}: {error}", column.name));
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
        let groups = crate::diagram::composite_relationship_groups(self.tables, self.relationships);
        let mut group_by_link = std::collections::HashMap::new();
        for (index, group) in groups.iter().enumerate() {
            for link in group {
                group_by_link.insert(link.id, index);
            }
        }
        let mut shown = std::collections::HashSet::new();
        for link in self
            .relationships
            .iter()
            .filter(|link| link.from_table == self.table.id || link.to_table == self.table.id)
        {
            let group = group_by_link.get(&link.id).map(|index| &groups[*index]);
            if let Some(group) = group {
                if !shown.insert(group[0].id) {
                    continue;
                }
                ui.push_id(group[0].id, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong("Composite relationship");
                        if self.config.editable && super::trash_button::trash_button(ui, "Remove composite foreign key").clicked() {
                            edits.push(TableEdit::RemoveRelationship(group[0].id));
                        }
                    });
                    for member in group {
                        ui.label(format!("{} -> {}",
                            self.column_label(member.from_table, member.from_column),
                            self.column_label(member.to_table, member.to_column)));
                    }
                    let mut multiple = group.iter().any(|member|
                        member.foreign_key.as_ref().is_some_and(|part| part.show_multiple_connectors));
                    if ui.add_enabled(self.config.editable, egui::Checkbox::new(&mut multiple, "Show multiple connectors")).changed() {
                        edits.push(TableEdit::SetMultipleConnectors { relationship: group[0].id, enabled: multiple });
                    }
                });
                continue;
            }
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
