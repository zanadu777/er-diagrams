use super::*;
use crate::import::csv::{self, InferredTable};
use std::path::Path;

pub(super) fn requires_access_password(error: &str) -> bool {
    error.contains("this database is password-protected") || error.contains("invalid password")
}

pub(super) fn confirm_firebird_file() -> bool {
    rfd::MessageDialog::new()
        .set_title("Open Firebird file")
        .set_description("The embedded Firebird engine uses operating-system file permissions, not a database password, and opens with SYSDBA privileges. Opening may modify the database even when reading; query tabs can change data. Avoid opening a file used by a running server. Make a backup first. Continue?")
        .set_buttons(rfd::MessageButtons::YesNo)
        .show() == rfd::MessageDialogResult::Yes
}

impl Editor {
    pub fn choose_csv(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("CSV files", &["csv"])
            .pick_file()
        else {
            return;
        };
        if let Err(error) = self.preview_csv(&path) {
            self.error = Some(format!("Could not import CSV: {error}"));
        }
    }

    pub fn preview_csv(&mut self, path: &Path) -> Result<(), String> {
        self.import_preview = Some(csv::infer_file(path)?);
        self.server.cancel_connection();
        self.explorer.pending_source = None;
        self.import_is_json = false;
        self.database_preview = None;
        Ok(())
    }

    pub fn choose_json(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("JSON files", &["json"])
            .pick_file()
        else {
            return;
        };
        if let Err(error) = self.preview_json(&path) {
            self.error = Some(format!("Could not import JSON: {error}"));
        }
    }

    pub fn preview_json(&mut self, path: &Path) -> Result<(), String> {
        self.import_preview = Some(crate::import::json::infer_file(path)?);
        self.server.cancel_connection();
        self.explorer.pending_source = None;
        self.import_is_json = true;
        self.database_preview = None;
        Ok(())
    }

    /// Picks a database file of a file-based system and previews it.
    pub fn choose_database_file(&mut self, dbms: crate::diagram::models::Dbms) {
        let system = self.registry.get(dbms);
        let Some(path) = rfd::FileDialog::new()
            .add_filter(format!("{} databases", system.label()), system.capabilities().file_extensions)
            .pick_file()
        else {
            return;
        };
        if dbms == crate::diagram::models::Dbms::Firebird && !confirm_firebird_file() {
            return;
        }
        if let Err(error) = self.preview_database_file(dbms, &path) {
            if dbms == crate::diagram::models::Dbms::Access
                && requires_access_password(&error)
                && let Ok(path) = std::fs::canonicalize(&path)
                && let Some(source) = self.registry.get(dbms).file_source(path)
            {
                self.request_access_password(source);
            } else {
                self.error = Some(format!("Could not import {}: {error}", dbms.label()));
            }
        }
    }

    pub(super) fn request_access_password(&mut self, source: crate::diagram::models::DatabaseSource) {
        self.request_access_password_with_purpose(source, AccessPasswordPurpose::Import);
    }

    pub(super) fn request_access_password_for_query(&mut self, source: crate::diagram::models::DatabaseSource) {
        self.request_access_password_with_purpose(source, AccessPasswordPurpose::Query);
    }

    fn request_access_password_with_purpose(&mut self, source: crate::diagram::models::DatabaseSource, purpose: AccessPasswordPurpose) {
        self.access_password_prompt = Some(AccessPasswordPrompt {
            source,
            password: zeroize::Zeroizing::default(),
            purpose,
        });
    }

    pub(super) fn show_access_password_prompt(&mut self, ctx: &egui::Context) {
        let Some(prompt) = &mut self.access_password_prompt else { return };
        let path = prompt.source.file_path().map(|path| path.display().to_string()).unwrap_or_default();
        let mut open = true;
        let mut submit = false;
        let mut cancel = false;
        egui::Window::new("Access database password").open(&mut open).collapsible(false).show(ctx, |ui| {
            ui.label(format!("Enter the password for '{path}'."));
            ui.add(egui::TextEdit::singleline(&mut *prompt.password).password(true));
            ui.horizontal(|ui| {
                submit = ui.button("Open").clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        if !open || cancel {
            self.access_password_prompt = None;
        } else if submit {
            let prompt = self.access_password_prompt.take().unwrap();
            let result = match prompt.purpose {
                AccessPasswordPurpose::Import => self.preview_access_source_with_password(prompt.source, prompt.password),
                AccessPasswordPurpose::Query => self.remember_access_password(prompt.source, prompt.password),
            };
            if let Err(error) = result {
                self.error = Some(format!("Could not open Access database: {error}"));
            }
        }
    }

    fn preview_access_source_with_password(&mut self, source: crate::diagram::models::DatabaseSource, mut password: zeroize::Zeroizing<String>) -> Result<(), String> {
        let path = source.file_path().ok_or("The source is not an Access database file.")?.to_path_buf();
        let mut profile = crate::vault::Profile::default();
        profile.dbms = crate::diagram::models::Dbms::Access;
        profile.password = std::mem::take(&mut *password);
        let preview = self.registry.read_source(&source, Some(&profile))?;
        self.access_profiles.insert(path, profile);
        self.install_database_preview(source, preview);
        Ok(())
    }

    fn remember_access_password(&mut self, source: crate::diagram::models::DatabaseSource, mut password: zeroize::Zeroizing<String>) -> Result<(), String> {
        let path = source.file_path().ok_or("The source is not an Access database file.")?.to_path_buf();
        let mut profile = crate::vault::Profile::default();
        profile.dbms = crate::diagram::models::Dbms::Access;
        profile.password = std::mem::take(&mut *password);
        jetdb::PageReader::open_with_password(&path, Some(&profile.password)).map_err(|error| error.to_string())?;
        self.access_profiles.insert(path, profile);
        Ok(())
    }

    fn install_database_preview(&mut self, source: crate::diagram::models::DatabaseSource, preview: crate::import::ImportPreview) {
        self.server.cancel_connection();
        self.explorer.pending_source = Some(source);
        self.database_preview = Some(preview);
        self.database_preview_is_server = false;
        self.import_preview = None;
    }

    pub fn preview_database_file(&mut self, dbms: crate::diagram::models::Dbms, path: &Path) -> Result<(), String> {
        let path = std::fs::canonicalize(path).map_err(|error| error.to_string())?;
        let source = self.registry.get(dbms).file_source(path)
            .ok_or_else(|| format!("{} is not a file-based database.", dbms.label()))?;
        let preview = self.registry.read_source(&source, None)?;
        self.install_database_preview(source, preview);
        Ok(())
    }

    pub fn add_imported_table(&mut self, table: InferredTable) -> Result<u64, String> {
        let plan = table.plan()?;
        self.add_imported_plan(plan, table.layout)
    }

    pub fn add_imported_plan(
        &mut self,
        plan: crate::import::plan::ImportPlan,
        layout: crate::import::layout::Layout,
    ) -> Result<u64, String> {
        let case_sensitive = self.database_preview.as_ref().is_some_and(|preview| preview.case_sensitive_names);
        for table in &plan.tables {
            if self
                .diagram
                .tables
                .iter()
                .any(|existing| {
                    let same = |a: &str, b: &str| if case_sensitive { a == b } else { a.to_lowercase() == b.to_lowercase() };
                    match (&existing.schema_name, &table.schema_name) {
                        (Some(a), Some(b)) => same(a, b) && same(&existing.name, &table.name),
                        (None, None) => same(&existing.name, &table.name),
                        _ => false,
                    }
                })
            {
                return Err(format!(
                    "A table named '{}' already exists. Choose another import table name.",
                    table.name
                ));
            }
        }
        let mut logical = crate::diagram::models::Schema::from_plan(&plan);
        if let Some(preview) = &self.database_preview {
            logical.views = preview.views.clone();
            logical.sequences = preview.sequences.clone();
            logical.synonyms = preview.synonyms.clone();
            logical.catalog = preview.catalog.clone();
            logical.functions = preview.functions.clone();
            logical.procedures = preview.procedures.clone();
            logical.remember_database_state();
        }
        let physical = match &self.database_preview {
            Some(preview) => explorer::physical_schema(preview)?,
            None if self.explorer.pending_source.is_some() => {
                return Err("The database import is missing its native schema preview.".into());
            }
            None => logical.clone(),
        };
        let model = crate::diagram::models::ImportedModels {
            name: match &self.explorer.pending_source {
                Some(source) => source.database_name().map_or_else(|| source.default_name(), str::to_owned),
                None => plan.tables[0].name.clone(),
            },
            logical,
            physical_models: self.explorer.pending_source.as_ref().map(|source| vec![
                crate::diagram::models::PhysicalModel {
                    database_properties: self.database_preview.as_ref().and_then(|preview| preview.database_properties.clone()),
                    database_creation: None, presentation: Default::default(),
                    schema: physical,
                    dbms: Some(source.dbms()),
                    actuals: vec![crate::diagram::models::ActualDatabase {
                        name: source.default_name(),
                        source: source.clone(),
                    }],
                }
            ]).unwrap_or_default(),
        };
        let positions = import_positions(&self.diagram, &plan, layout);
        let mut table_ids = Vec::new();
        let mut column_ids = Vec::new();
        for (index, table) in plan.tables.into_iter().enumerate() {
            let id = self.diagram.add_table();
            let columns: Vec<_> = table
                .columns
                .into_iter()
                .map(|column| Column {
                    id: self.diagram.id(),
                    name: column.name,
                    data_type: column.data_type,
                    length: column.length,
                    nullable: column.nullable,
                    primary_key: column.primary_key,
                })
                .collect();
            table_ids.push(id);
            column_ids.push(columns.iter().map(|c| c.id).collect::<Vec<_>>());
            let added = self
                .diagram
                .tables
                .last_mut()
                .expect("newly created table exists");
            added.name = table.name;
            added.schema_name = table.schema_name;
            added.columns = columns;
            added.x = positions[index].x;
            added.y = positions[index].y;
        }
        for link in plan.links {
            let relationship_id = self.diagram.id();
            self.diagram.relationships.push(Relationship {
                id: relationship_id,
                from_table: table_ids[link.child],
                from_column: column_ids[link.child][link.foreign_key],
                to_table: table_ids[link.parent],
                to_column: column_ids[link.parent][link.primary_key],
                foreign_key: link.foreign_key_group.as_ref().map(|group| crate::diagram::ForeignKeyPart {
                    group: group.group.clone(),
                    ordinal: group.ordinal,
                    count: group.count,
                    from_table: table_ids[link.child],
                    from_column: column_ids[link.child][link.foreign_key],
                    to_table: table_ids[link.parent],
                    to_column: column_ids[link.parent][link.primary_key],
                    show_multiple_connectors: false,
                }),
            });
        }
        let id = table_ids[0];
        self.set_tool(Tool::Select);
        self.selected_relationship = None;
        self.selected_tables = table_ids.into_iter().collect();
        self.selected = if self.selected_tables.len() == 1 {
            Some(id)
        } else {
            None
        };
        self.relationship_source = None;
        self.relationship_target_table = None;
        self.relationship_target_column = None;
        self.selection_start = None;
        self.diagram.models.push(model);
        self.explorer.pending_source = None;
        Ok(id)
    }

    pub fn show_database_preview(&mut self, ctx: &egui::Context) {
        let Some(preview) = &mut self.database_preview else {
            return;
        };
        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;
        let open_columns_by_default = preview.tables.len() <= 20;
        let title = match &self.explorer.pending_source {
            Some(source) => format!("Import {}", source.dbms().label()),
            None => "Import database".to_owned(),
        };
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .default_size([800.0, 550.0])
            .min_size([420.0, 240.0])
            .resizable(true)
            .show(ctx, |ui| {
                ui.label("Select tables and review their definitions before adding them.");
                if !preview.warnings.is_empty() {
                    ui.colored_label(ui.visuals().warn_fg_color, "The database schema is incomplete:");
                    for warning in &preview.warnings {
                        ui.colored_label(ui.visuals().warn_fg_color, warning);
                    }
                    ui.label("The affected objects are not included. Refresh is disabled until the omissions can be resolved.");
                }
                ui.horizontal(|ui| {
                    use crate::import::layout::Layout;
                    ui.label("Layout:");
                    egui::ComboBox::from_id_salt("database_import_layout")
                        .selected_text(match preview.layout {
                            Layout::Vertical => "Vertical",
                            Layout::Horizontal => "Horizontal",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut preview.layout, Layout::Vertical, "Vertical");
                            ui.selectable_value(
                                &mut preview.layout,
                                Layout::Horizontal,
                                "Horizontal",
                            );
                        });
                    if ui.button("Select all").clicked() {
                        preview.selected.fill(true);
                    }
                    if ui.button("Select none").clicked() {
                        preview.selected.fill(false);
                    }
                });
                let footer = ui.spacing().interact_size.y
                    + ui.spacing().item_spacing.y * 4.0
                    + ui.text_style_height(&egui::TextStyle::Body) * 2.0;
                let height = (ui.available_height() - footer).max(60.0);
                egui::ScrollArea::both()
                    .max_height(height)
                    .min_scrolled_height(height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (index, table) in preview.tables.iter_mut().enumerate() {
                            ui.push_id(("database_table", index), |ui| {
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut preview.selected[index], "Import");
                                    if let Some(schema) = &mut table.schema_name {
                                        ui.label("Schema:");
                                        ui.text_edit_singleline(schema);
                                    }
                                    ui.label("Table name:");
                                    ui.text_edit_singleline(&mut table.name);
                                });
                                egui::CollapsingHeader::new("Edit columns")
                                    .default_open(open_columns_by_default)
                                    .show(ui, |ui| import_columns(ui, table));
                                ui.separator();
                            });
                        }
                    });
                let summary = super::import_preview_cache::ImportPreviewCache::database(ctx, preview);
                match &summary.summary {
                    Ok((tables, links)) => {
                        ui.label(format!(
                            "Result: {} tables, {} foreign-key column links",
                            tables, links
                        ));
                    }
                    Err(error) => {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                }
                ui.horizontal(|ui| {
                    confirm = ui
                        .add_enabled(summary.summary.is_ok(), egui::Button::new("Add tables"))
                        .clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
        if !open || cancel {
            if let Some(source) = self.explorer.pending_source.take()
                && let Some(path) = source.file_path()
            {
                self.access_profiles.remove(path);
            }
            self.database_preview = None;
        } else if confirm {
            let preview = self.database_preview.as_ref().expect("database preview exists");
            let layout = preview.layout;
            let result = preview.plan().and_then(|plan| self.add_imported_plan(plan, layout));
            if let Err(error) = result {
                self.error = Some(format!("Could not add imported tables: {error}"));
            } else {
                self.database_preview = None;
            }
        }
    }

    pub fn show_import_preview(&mut self, ctx: &egui::Context) {
        let Some(preview) = &mut self.import_preview else {
            return;
        };
        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;
        let title = if self.import_is_json {
            "Import JSON"
        } else {
            "Import CSV"
        };
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .default_size([800.0, 550.0])
            .min_size([420.0, 240.0])
            .resizable(true)
            .show(ctx, |ui| {
                ui.label(if self.import_is_json {
                    format!(
                        "{} root records examined. Review the inferred structure before adding it.",
                        preview.rows
                    )
                } else {
                    format!(
                        "{} data rows examined. Review the inferred structure before adding it.",
                        preview.rows
                    )
                });
                ui.horizontal(|ui| {
                    ui.label("Table name:");
                    ui.text_edit_singleline(&mut preview.name);
                });
                ui.horizontal(|ui| {
                    use crate::import::layout::Layout;
                    ui.label("Layout:");
                    egui::ComboBox::from_id_salt("import_layout")
                        .selected_text(match preview.layout {
                            Layout::Vertical => "Vertical",
                            Layout::Horizontal => "Horizontal",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut preview.layout, Layout::Vertical, "Vertical");
                            ui.selectable_value(
                                &mut preview.layout,
                                Layout::Horizontal,
                                "Horizontal",
                            );
                        });
                });
                if preview.columns.iter().any(|c| c.json.detected) {
                    ui.horizontal(|ui| {
                        ui.label("JSON table prefix:");
                        let mut prefix = preview
                            .json_table_prefix
                            .clone()
                            .unwrap_or_else(|| preview.name.clone());
                        if ui.text_edit_singleline(&mut prefix).changed() {
                            preview.json_table_prefix = Some(prefix);
                        }
                        if ui.button("Use table name").clicked() {
                            preview.json_table_prefix = None;
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Select all JSON").clicked() {
                            preview.select_all_json(true);
                        }
                        if ui.button("Keep all as text").clicked() {
                            preview.select_all_json(false);
                        }
                    });
                }
                let mut summary = super::import_preview_cache::ImportPreviewCache::table(ctx, preview);
                let footer_height = ui.spacing().interact_size.y
                    + ui.spacing().item_spacing.y * 3.0
                    + if summary.summary.is_err() {
                        ui.text_style_height(&egui::TextStyle::Body) * 2.0
                    } else {
                        0.0
                    };
                let grid_height = (ui.available_height() - footer_height).max(60.0);
                egui::ScrollArea::both()
                    .max_height(grid_height)
                    .min_scrolled_height(grid_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        import_columns(ui, preview);
                        child_tables(ui, preview);
                        summary = super::import_preview_cache::ImportPreviewCache::table(ctx, preview);
                        if preview.columns.iter().any(|c| c.json.expand) {
                            if let Ok((tables, links)) = &summary.summary {
                                ui.separator();
                                ui.label(format!(
                                    "Result: {} tables, {} foreign keys",
                                    tables, links
                                ));
                            }
                        }
                    });
                if let Err(error) = &summary.summary {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                ui.horizontal(|ui| {
                    let label = if preview.columns.iter().any(|c| c.json.expand) {
                        "Add tables"
                    } else {
                        "Add table"
                    };
                    confirm = ui
                        .add_enabled(summary.summary.is_ok(), egui::Button::new(label))
                        .clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
        if !open || cancel {
            self.import_preview = None;
        } else if confirm {
            let table = self.import_preview.take().expect("import preview exists");
            if let Err(error) = self.add_imported_table(table.clone()) {
                self.import_preview = Some(table);
                self.error = Some(format!("Could not add imported table: {error}"));
            }
        }
    }
}

pub fn import_positions(
    diagram: &Diagram,
    plan: &crate::import::plan::ImportPlan,
    layout: crate::import::layout::Layout,
) -> Vec<Pos2> {
    const GAP: f32 = 40.0;
    let occupied: Vec<_> = diagram.tables.iter().map(canvas::table_rect).collect();
    let sizes: Vec<_> = plan
        .tables
        .iter()
        .map(|table| {
            [
                TABLE_WIDTH,
                HEADER_HEIGHT + table.columns.len() as f32 * ROW_HEIGHT + KEY_DIVIDER_HEIGHT + 8.0,
            ]
        })
        .collect();
    let positions = crate::import::layout::positions(plan, &sizes, layout);
    let group = positions
        .iter()
        .zip(&sizes)
        .map(|(position, size)| Rect::from_min_size(Pos2::from(*position), Vec2::from(*size)))
        .reduce(|a, b| a.union(b))
        .expect("import contains a root table");
    let mut xs = vec![GAP];
    let mut ys = vec![GAP];
    for rect in &occupied {
        xs.push(rect.right() + GAP);
        ys.push(rect.bottom() + GAP);
    }
    xs.sort_by(f32::total_cmp);
    ys.sort_by(f32::total_cmp);
    xs.dedup();
    ys.dedup();
    let position = ys
        .iter()
        .find_map(|&y| {
            xs.iter().find_map(|&x| {
                let rect = group.translate(Vec2::new(x, y));
                (occupied.iter().all(|other| {
                    rect.left() >= other.right() + GAP
                        || rect.right() + GAP <= other.left()
                        || rect.top() >= other.bottom() + GAP
                        || rect.bottom() + GAP <= other.top()
                }))
                .then_some(rect.min)
            })
        })
        .expect("a candidate to the right of all occupied tables is always available");
    positions
        .into_iter()
        .map(|p| Pos2::from(p) + position.to_vec2())
        .collect()
}

pub fn import_columns(ui: &mut egui::Ui, table: &mut InferredTable) {
    egui::Frame::NONE
        .stroke(Stroke::new(
            1.0_f32,
            ui.visuals().widgets.noninteractive.bg_stroke.color,
        ))
        .inner_margin(4.0)
        .show(ui, |ui| {
            egui::Grid::new("csv_import_columns")
                .striped(true)
                .spacing([10.0, 4.0])
                .show(ui, |ui| {
                    for header in [
                        "Primary key",
                        "Column name",
                        "Logical type",
                        "Length",
                        "Allow nulls",
                        "JSON to table",
                    ] {
                        ui.label(header);
                    }
                    ui.end_row();
                    for (index, column) in table.columns.iter_mut().enumerate() {
                        ui.push_id(("primary", index), |ui| {
                            if ui
                                .add_enabled(
                                    !column.json.expand,
                                    egui::Checkbox::new(&mut column.primary_key, ""),
                                )
                                .changed()
                                && column.primary_key
                            {
                                column.nullable = false;
                            }
                        });
                        ui.add(
                            egui::TextEdit::singleline(&mut column.name)
                                .id_salt(("import_name", index))
                                .desired_width(160.0),
                        );
                        ui.add_enabled_ui(!column.json.expand, |ui| {
                            let old_type = column.data_type.clone();
                            inspector::logical_type_selector(
                                ui,
                                ("import", index),
                                &mut column.data_type,
                            );
                            if old_type != column.data_type {
                                column.length = None;
                            }
                        });
                        ui.push_id(("length", index), |ui| {
                            ui.add_enabled_ui(!column.json.expand, |ui| {
                                inspector::length_editor(ui, &column.data_type, &mut column.length);
                            });
                        });
                        ui.push_id(("nullable", index), |ui| {
                            if ui
                                .add_enabled(
                                    !column.json.expand,
                                    egui::Checkbox::new(&mut column.nullable, ""),
                                )
                                .changed()
                                && column.nullable
                            {
                                column.primary_key = false;
                            }
                        });
                        ui.push_id(("json", index), |ui| {
                            if column.json.can_expand() {
                                if ui.checkbox(&mut column.json.expand, "Expand").changed()
                                    && column.json.expand
                                {
                                    column.primary_key = false;
                                }
                            } else if column.json.detected {
                                ui.label("Keep as text").on_hover_text(
                                    column
                                        .json
                                        .error()
                                        .unwrap_or("Cannot infer a JSON structure."),
                                );
                            } else {
                                ui.label("-");
                            }
                        });
                        ui.end_row();
                    }
                });
        });
}

pub fn child_tables(ui: &mut egui::Ui, parent: &mut InferredTable) {
    for (index, column) in parent.columns.iter_mut().enumerate() {
        if !column.json.expand {
            continue;
        }
        let Some(table) = column.json.table.as_deref_mut() else {
            continue;
        };
        ui.push_id(("child_table", index), |ui| {
            egui::CollapsingHeader::new(format!("Edit child table: {}", table.name))
                .id_salt("child_editor")
                .default_open(true)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Table name:");
                        ui.text_edit_singleline(&mut table.name);
                    });
                    if table.columns.iter().any(|c| c.json.detected) {
                        ui.horizontal(|ui| {
                            ui.label("JSON table prefix:");
                            let mut prefix = table.json_table_prefix.clone().unwrap_or_default();
                            let response = ui.text_edit_singleline(&mut prefix).on_hover_text(
                                "Blank removes the prefix; Use table name keeps the parent path.",
                            );
                            if response.changed() {
                                table.json_table_prefix = Some(prefix);
                            }
                            if ui.button("Use table name").clicked() {
                                table.json_table_prefix = None;
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Select all JSON").clicked() {
                                table.select_all_json(true);
                            }
                            if ui.button("Keep all as text").clicked() {
                                table.select_all_json(false);
                            }
                        });
                    }
                    import_columns(ui, table);
                    child_tables(ui, table);
                });
        });
    }
}
