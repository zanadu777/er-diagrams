use super::*;
use crate::import::csv::{self, InferredTable};
use std::path::Path;

impl Editor {
    pub(super) fn choose_csv(&mut self) {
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

    fn preview_csv(&mut self, path: &Path) -> Result<(), String> {
        self.import_preview = Some(csv::infer_file(path)?);
        self.server.cancel_connection();
        self.explorer.pending_source = None;
        self.import_is_json = false;
        self.sqlite_preview = None;
        Ok(())
    }

    pub(super) fn choose_json(&mut self) {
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

    fn preview_json(&mut self, path: &Path) -> Result<(), String> {
        self.import_preview = Some(crate::import::json::infer_file(path)?);
        self.server.cancel_connection();
        self.explorer.pending_source = None;
        self.import_is_json = true;
        self.sqlite_preview = None;
        Ok(())
    }

    pub(super) fn choose_sqlite(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("SQLite databases", &["sqlite", "sqlite3", "db", "db3"])
            .pick_file()
        else {
            return;
        };
        if let Err(error) = self.preview_sqlite(&path) {
            self.error = Some(format!("Could not import SQLite: {error}"));
        }
    }

    fn preview_sqlite(&mut self, path: &Path) -> Result<(), String> {
        self.sqlite_preview = Some(crate::import::sqlite::infer_file(path)?);
        self.server.cancel_connection();
        self.explorer.pending_source = Some(crate::diagram::models::DatabaseSource::Sqlite {
            path: std::fs::canonicalize(path).map_err(|error| error.to_string())?,
        });
        self.database_preview_is_server = false;
        self.import_preview = None;
        Ok(())
    }

    fn add_imported_table(&mut self, table: InferredTable) -> Result<u64, String> {
        let plan = table.plan()?;
        self.add_imported_plan(plan, table.layout)
    }

    fn add_imported_plan(
        &mut self,
        plan: crate::import::plan::ImportPlan,
        layout: crate::import::layout::Layout,
    ) -> Result<u64, String> {
        for table in &plan.tables {
            if self
                .diagram
                .tables
                .iter()
                .any(|existing| existing.name.trim().eq_ignore_ascii_case(table.name.trim()))
            {
                return Err(format!(
                    "A table named '{}' already exists. Choose another import table name.",
                    table.name
                ));
            }
        }
        let logical = crate::diagram::models::Schema::from_plan(&plan);
        let physical = match &self.sqlite_preview {
            Some(preview) => explorer::physical_schema(preview)?,
            None => logical.clone(),
        };
        let model = crate::diagram::models::ImportedModels {
            name: if plan.tables.len() == 1 {
                plan.tables[0].name.clone()
            } else {
                match &self.explorer.pending_source {
                    Some(crate::diagram::models::DatabaseSource::SqlServer { database, .. }) => database.clone(),
                    Some(crate::diagram::models::DatabaseSource::Sqlite { path }) => path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                    None => plan.tables[0].name.clone(),
                }
            },
            logical,
            physical,
            physical_dbms: self.explorer.pending_source.as_ref().map(|source| source.dbms()),
            source: self.explorer.pending_source.clone(),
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
            });
        }
        let id = table_ids[0];
        self.set_tool(Tool::Select);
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

    pub(super) fn show_sqlite_preview(&mut self, ctx: &egui::Context) {
        let Some(preview) = &mut self.sqlite_preview else {
            return;
        };
        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;
        let open_columns_by_default = preview.tables.len() <= 20;
        let title = if self.database_preview_is_server {
            "Import SQL Server"
        } else {
            "Import SQLite"
        };
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .default_size([800.0, 550.0])
            .min_size([420.0, 240.0])
            .resizable(true)
            .show(ctx, |ui| {
                ui.label("Select tables and review their definitions before adding them.");
                ui.horizontal(|ui| {
                    use crate::import::layout::Layout;
                    ui.label("Layout:");
                    egui::ComboBox::from_id_salt("sqlite_import_layout")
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
                            ui.push_id(("sqlite_table", index), |ui| {
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut preview.selected[index], "Import");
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
                let plan = preview.plan();
                match &plan {
                    Ok(plan) => {
                        ui.label(format!(
                            "Result: {} tables, {} foreign-key column links",
                            plan.tables.len(),
                            plan.links.len()
                        ));
                    }
                    Err(error) => {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                }
                ui.horizontal(|ui| {
                    confirm = ui
                        .add_enabled(plan.is_ok(), egui::Button::new("Add tables"))
                        .clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
        if !open || cancel {
            self.sqlite_preview = None;
            self.explorer.pending_source = None;
        } else if confirm {
            let preview = self.sqlite_preview.as_ref().expect("SQLite preview exists");
            let layout = preview.layout;
            let result = preview.plan().and_then(|plan| self.add_imported_plan(plan, layout));
            if let Err(error) = result {
                self.error = Some(format!("Could not add imported tables: {error}"));
            } else {
                self.sqlite_preview = None;
            }
        }
    }

    pub(super) fn show_import_preview(&mut self, ctx: &egui::Context) {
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
                let footer_height = ui.spacing().interact_size.y
                    + ui.spacing().item_spacing.y * 3.0
                    + if preview.plan().is_err() {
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
                        if preview.columns.iter().any(|c| c.json.expand) {
                            if let Ok(plan) = preview.plan() {
                                ui.separator();
                                ui.label(format!(
                                    "Result: {} tables, {} foreign keys",
                                    plan.tables.len(),
                                    plan.links.len()
                                ));
                            }
                        }
                    });
                if let Err(error) = preview.plan() {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                ui.horizontal(|ui| {
                    let label = if preview.columns.iter().any(|c| c.json.expand) {
                        "Add tables"
                    } else {
                        "Add table"
                    };
                    confirm = ui
                        .add_enabled(preview.plan().is_ok(), egui::Button::new(label))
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

fn import_positions(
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

fn import_columns(ui: &mut egui::Ui, table: &mut InferredTable) {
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

fn child_tables(ui: &mut egui::Ui, parent: &mut InferredTable) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirming_database_review_builds_both_explorer_models() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("schema.db");
        let connection = rusqlite::Connection::open(&source).unwrap();
        connection.execute_batch("CREATE TABLE example (id INTEGER PRIMARY KEY, title VARCHAR(40));").unwrap();
        drop(connection);
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.preview_sqlite(&source).unwrap();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| {
            crate::editor::test_frame(&ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
                    events,
                    ..Default::default()
                },
                |root| editor.show_sqlite_preview(root.ctx()),
            )
        };
        frame(&mut editor, vec![]);
        let output = frame(&mut editor, vec![]);
        let pos = text_position(&output, "Add tables").unwrap();
        let button = |pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(&mut editor, vec![button(false)]);
        assert!(editor.error.is_none(), "{:?}", editor.error);
        assert!(editor.sqlite_preview.is_none());
        assert_eq!(editor.diagram.models.len(), 1);
        assert_eq!(editor.diagram.models[0].physical_dbms, Some(crate::diagram::models::Dbms::Sqlite));
        assert_eq!(editor.diagram.models[0].physical.tables[0].columns[1].data_type, "VARCHAR(40)");
        assert!(editor.diagram.models[0].source.is_some());
        assert!(editor.explorer.pending_source.is_none());
    }

    #[test]
    fn database_import_creates_independent_saved_snapshots_and_source_reference() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("schema.db");
        let connection = rusqlite::Connection::open(&source).unwrap();
        connection.execute_batch(
            "CREATE TABLE a_skip (id INTEGER PRIMARY KEY, title TEXT);
             CREATE TABLE b_keep (id INTEGER PRIMARY KEY, value VARCHAR(73));
             CREATE TABLE c_child (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES b_keep(id));"
        ).unwrap();
        drop(connection);
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.preview_sqlite(&source).unwrap();
        let preview = editor.sqlite_preview.as_mut().unwrap();
        preview.selected[0] = false;
        preview.tables[1].columns[1].data_type = "TEXT".into();
        preview.tables[1].columns[1].length = Some(42);
        let plan = preview.plan().unwrap();
        let layout = preview.layout;
        editor.add_imported_plan(plan, layout).unwrap();
        let models = &editor.diagram.models[0];
        assert_eq!(models.logical.tables.len(), 2);
        assert_eq!(models.logical.tables[0].columns[1].data_type, "TEXT");
        assert_eq!(models.logical.tables[0].columns[1].length, Some(42));
        assert_eq!(models.physical.tables[0].columns[1].data_type, "VARCHAR(73)");
        assert_eq!(models.physical.tables[0].columns[1].length, None);
        assert_eq!(models.logical.relationships.len(), 1);
        assert_eq!(models.physical.relationships.len(), 1);
        assert_eq!(models.source, Some(crate::diagram::models::DatabaseSource::Sqlite {
            path: std::fs::canonicalize(&source).unwrap(),
        }));
        editor.diagram.tables[0].name = "canvas_only".into();
        assert_eq!(editor.diagram.models[0].logical.tables[0].name, "b_keep");
        editor.diagram.models[0].logical.tables[0].name = "logical_only".into();
        assert_eq!(editor.diagram.models[0].physical.tables[0].name, "b_keep");
        let path = dir.path().join("diagram.json");
        editor.save_diagram(&path).unwrap();
        let restored = crate::storage::load_diagram(&path).unwrap();
        assert!(restored.models == editor.diagram.models);
    }

    #[test]
    fn csv_import_creates_model_pair_without_database_source() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("example.csv");
        std::fs::write(&source, "id,name\n1,example\n").unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.preview_csv(&source).unwrap();
        let preview = editor.import_preview.take().unwrap();
        editor.add_imported_table(preview).unwrap();
        assert_eq!(editor.diagram.models.len(), 1);
        let models = &editor.diagram.models[0];
        assert!(models.logical == models.physical);
        assert!(models.source.is_none());
    }

    #[test]
    fn large_database_review_starts_with_column_editors_collapsed() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("many.db");
        let connection = rusqlite::Connection::open(&source).unwrap();
        for i in 0..21 {
            connection
                .execute_batch(&format!("CREATE TABLE t{i} (distinct_column INTEGER);"))
                .unwrap();
        }
        drop(connection);
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.preview_sqlite(&source).unwrap();
        let ctx = egui::Context::default();
        let mut output = None;
        for _ in 0..3 {
            output = Some(crate::editor::test_frame(&ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
                    ..Default::default()
                },
                |root| editor.show_sqlite_preview(root.ctx()),
            ));
        }
        let output = output.unwrap();
        assert!(text_position(&output, "Edit columns").is_some());
        assert!(text_position(&output, "distinct_column").is_none());
    }

    #[test]
    fn sqlite_review_imports_selected_tables_without_overlaps_and_saves_links() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("schema.db");
        let connection = rusqlite::Connection::open(&source).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE parent (id INTEGER PRIMARY KEY, title TEXT); \
                 INSERT INTO parent (title) VALUES ('longer title'); \
                 CREATE TABLE child (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES parent(id));",
            )
            .unwrap();
        drop(connection);
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        let existing = editor.diagram.add_table();
        editor.diagram.tables[0].name = "existing".into();
        let original = serde_json::to_string(&editor.diagram).unwrap();
        editor.preview_sqlite(&source).unwrap();
        assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), original);
        let mut preview = editor.sqlite_preview.take().unwrap();
        let title = preview
            .tables
            .iter_mut()
            .find(|table| table.name == "parent")
            .unwrap()
            .columns
            .iter_mut()
            .find(|column| column.name == "title")
            .unwrap();
        assert_eq!(title.length, Some(12));
        title.length = Some(25);
        let plan = preview.plan().unwrap();
        editor.add_imported_plan(plan, preview.layout).unwrap();
        assert_eq!(editor.selected_tables.len(), 2);
        assert!(!editor.selected_tables.contains(&existing));
        assert_eq!(editor.diagram.relationships.len(), 1);
        let rects: Vec<_> = editor
            .diagram
            .tables
            .iter()
            .map(canvas::table_rect)
            .collect();
        for (index, rect) in rects.iter().enumerate() {
            for other in rects.iter().skip(index + 1) {
                assert!(!rect.intersects(*other));
            }
        }
        let saved = dir.path().join("diagram.json");
        editor.save_diagram(&saved).unwrap();
        let restored = crate::storage::load_diagram(&saved).unwrap();
        assert_eq!(restored.relationships.len(), 1);
        assert_eq!(
            restored
                .tables
                .iter()
                .find(|table| table.name == "parent")
                .unwrap()
                .columns
                .iter()
                .find(|column| column.name == "title")
                .unwrap()
                .length,
            Some(25)
        );
        restored.validate().unwrap();
        let before = serde_json::to_string(&editor.diagram).unwrap();
        assert!(
            editor
                .add_imported_plan(preview.plan().unwrap(), preview.layout)
                .is_err()
        );
        assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
    }

    #[test]
    fn sqlite_review_can_be_cancelled_without_changing_the_diagram() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("schema.db");
        let connection = rusqlite::Connection::open(&source).unwrap();
        connection
            .execute_batch("CREATE TABLE example (id INTEGER PRIMARY KEY);")
            .unwrap();
        drop(connection);
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.preview_sqlite(&source).unwrap();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| {
            crate::editor::test_frame(&ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
                    events,
                    ..Default::default()
                },
                |root| editor.show_sqlite_preview(root.ctx()),
            )
        };
        for _ in 0..3 {
            let _ = frame(&mut editor, vec![]);
        }
        let output = frame(&mut editor, vec![]);
        assert!(text_position(&output, "Result: 1 tables, 0 foreign-key column links").is_some());
        let position = text_position(&output, "Cancel").unwrap() + Vec2::new(5.0, 5.0);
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
        assert!(editor.sqlite_preview.is_none());
        assert!(editor.diagram.tables.is_empty());
    }

    #[test]
    fn json_preview_edits_import_related_tables_and_preserve_existing_diagram() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("report.json");
        std::fs::write(
            &source,
            r#"{
            "edition":"Q3 2026",
            "rows":[{"rank":1,"vehicle":"Ford"},{"rank":2,"vehicle":"Hyundai"}]
        }"#,
        )
        .unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        let existing = editor.diagram.add_table();
        editor.diagram.tables[0].name = "existing".into();
        editor.click_table(existing);
        let before = serde_json::to_string(&editor.diagram).unwrap();
        editor.preview_json(&source).unwrap();
        assert!(editor.import_is_json);
        assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
        let preview = editor.import_preview.as_mut().unwrap();
        preview.name = "reports".into();
        preview.json_table_prefix = Some(String::new());
        let rows = preview
            .columns
            .iter_mut()
            .find(|c| c.name == "rows")
            .unwrap();
        let child = rows.json.table.as_deref_mut().unwrap();
        child.name = "vehicles".into();
        child
            .columns
            .iter_mut()
            .find(|c| c.name == "vehicle")
            .unwrap()
            .name = "description".into();
        let preview = editor.import_preview.take().unwrap();
        let root = editor.add_imported_table(preview).unwrap();
        assert_eq!(editor.diagram.tables.len(), 3);
        assert_eq!(editor.diagram.tables[1].name, "reports");
        assert_eq!(editor.diagram.tables[2].name, "vehicles");
        assert!(
            editor.diagram.tables[2]
                .columns
                .iter()
                .any(|c| c.name == "description" && c.length == Some(7))
        );
        assert_eq!(editor.diagram.relationships.len(), 1);
        assert_eq!(editor.diagram.relationships[0].to_table, root);
        assert_eq!(editor.selected_tables.len(), 2);
        assert!(!editor.selected_tables.contains(&existing));
        let path = dir.path().join("diagram.json");
        editor.save_diagram(&path).unwrap();
        let restored = crate::storage::load_diagram(&path).unwrap();
        assert_eq!(restored.tables[2].name, "vehicles");
        assert_eq!(restored.relationships.len(), 1);
        restored.validate().unwrap();
    }

    #[test]
    fn json_preview_can_be_cancelled_and_bad_input_does_not_change_diagram() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("report.json");
        std::fs::write(&source, r#"{"rows":[{"rank":1}]}"#).unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.preview_json(&source).unwrap();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| {
            crate::editor::test_frame(&ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
                    events,
                    ..Default::default()
                },
                |root| editor.show_import_preview(root.ctx()),
            )
        };
        for _ in 0..3 {
            let _ = frame(&mut editor, vec![]);
        }
        let output = frame(&mut editor, vec![]);
        assert!(
            text_position(
                &output,
                "1 root records examined. Review the inferred structure before adding it."
            )
            .is_some()
        );
        let position = text_position(&output, "Cancel").unwrap() + Vec2::new(5.0, 5.0);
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
        assert!(editor.import_preview.is_none());
        assert!(editor.diagram.tables.is_empty());
        let csv = dir.path().join("input.csv");
        std::fs::write(&csv, "name\nFord\n").unwrap();
        editor.preview_csv(&csv).unwrap();
        assert!(!editor.import_is_json);
        assert_eq!(editor.import_preview.as_ref().unwrap().name, "input");
        editor.import_preview = None;
        std::fs::write(&source, "{oops").unwrap();
        assert!(editor.preview_json(&source).is_err());
        assert!(editor.import_preview.is_none());
        assert!(editor.diagram.tables.is_empty());
    }

    #[test]
    fn imports_avoid_existing_and_each_other_without_moving_existing_tables() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("movies.csv");
        std::fs::write(&source, "id,genres\n1,\"[{\"\"name\"\":\"\"Drama\"\"}]\"\n").unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.diagram.add_table();
        editor.diagram.tables[0].x = 40.0;
        editor.diagram.tables[0].y = 40.0;
        let original = serde_json::to_string(&editor.diagram.tables[0]).unwrap();
        for name in ["movies", "films", "shows"] {
            let mut preview = csv::infer_file(&source).unwrap();
            preview.name = name.into();
            preview.select_all_json(true);
            editor.add_imported_table(preview).unwrap();
        }
        assert_eq!(
            serde_json::to_string(&editor.diagram.tables[0]).unwrap(),
            original
        );
        let rects: Vec<_> = editor
            .diagram
            .tables
            .iter()
            .map(canvas::table_rect)
            .collect();
        for (i, rect) in rects.iter().enumerate() {
            assert!(Rect::from_min_size(Pos2::ZERO, CANVAS_SIZE).contains_rect(*rect));
            for other in rects.iter().skip(i + 1) {
                assert!(!rect.expand(19.0).intersects(other.expand(19.0)));
            }
        }
        assert_eq!(editor.selected_tables.len(), 2);
        editor.diagram.validate().unwrap();
    }

    #[test]
    fn imports_larger_than_initial_canvas_expand_instead_of_failing() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("movies.csv");
        std::fs::write(&source, "id,title\n1,Film\n").unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        let id = editor.diagram.add_table();
        editor.click_table(id);
        let mut preview = csv::infer_file(&source).unwrap();
        let template = preview.columns[1].clone();
        for i in 0..100 {
            let mut column = template.clone();
            column.name = format!("column_{i}");
            preview.columns.push(column);
        }
        let before = serde_json::to_string(&editor.diagram.tables[0]).unwrap();
        let imported = editor.add_imported_table(preview).unwrap();
        assert_eq!(
            serde_json::to_string(&editor.diagram.tables[0]).unwrap(),
            before
        );
        assert_eq!(editor.diagram.tables[0].id, id);
        assert_eq!(editor.selected_tables, HashSet::from([imported]));
        editor
            .zoom
            .expand_canvas(&editor.diagram, &editor.route_cache);
        let bounds = canvas::table_rect(&editor.diagram.tables[1]);
        assert!(bounds.height() > CANVAS_SIZE.y);
        assert!(bounds.bottom() < editor.zoom.canvas_size.y);
        assert!(!bounds.intersects(canvas::table_rect(&editor.diagram.tables[0])));
    }

    #[test]
    fn child_grid_edits_are_used_by_import_and_saved() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("movies.csv");
        std::fs::write(&source, "id,genres\n1,\"[{\"\"name\"\":\"\"Drama\"\"}]\"\n").unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.preview_csv(&source).unwrap();
        editor
            .import_preview
            .as_mut()
            .unwrap()
            .select_all_json(true);
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| {
            crate::editor::test_frame(&ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
                    events,
                    ..Default::default()
                },
                |root| editor.show_import_preview(root.ctx()),
            )
        };
        for _ in 0..3 {
            let _ = frame(&mut editor, vec![]);
        }
        let output = frame(&mut editor, vec![]);
        assert!(text_position(&output, "Edit child table: genres").is_some());
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        let position = text_position(&output, "_row_id").unwrap() + Vec2::splat(5.0);
        let _ = frame(
            &mut editor,
            vec![egui::Event::PointerMoved(position), button(position, true)],
        );
        let _ = frame(&mut editor, vec![button(position, false)]);
        let modifiers = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let _ = frame(
            &mut editor,
            vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                },
                egui::Event::Text("genre_key".into()),
            ],
        );
        let preview = editor.import_preview.take().unwrap();
        let child = preview.columns[1].json.table.as_deref().unwrap();
        assert_eq!(child.columns[0].name, "genre_key");
        editor.add_imported_table(preview).unwrap();
        assert_eq!(editor.diagram.tables[1].columns[0].name, "genre_key");
        assert!(editor.diagram.tables[1].columns[0].primary_key);
        let path = dir.path().join("diagram.json");
        editor.save_diagram(&path).unwrap();
        let restored = crate::storage::load_diagram(&path).unwrap();
        assert_eq!(restored.tables[1].columns[0].name, "genre_key");
        restored.validate().unwrap();
    }

    fn text_position(output: &egui::FullOutput, value: &str) -> Option<Pos2> {
        fn find(shape: &egui::Shape, value: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(text) if text.galley.job.text == value => Some(text.pos),
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, value)),
                _ => None,
            }
        }
        output
            .shapes
            .iter()
            .find_map(|shape| find(&shape.shape, value))
    }

    #[test]
    fn grid_headers_align_with_rows_and_window_resizes() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("movies.csv");
        let mut contents = "id,title\n".to_owned();
        for i in 0..50 {
            contents.push_str(&format!("{i},Movie{i}\n"));
        }
        std::fs::write(&source, contents).unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.preview_csv(&source).unwrap();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| {
            crate::editor::test_frame(&ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
                    events,
                    ..Default::default()
                },
                |root| editor.show_import_preview(root.ctx()),
            )
        };
        let _ = frame(&mut editor, vec![]);
        let _ = frame(&mut editor, vec![]);
        let output = frame(&mut editor, vec![]);
        let name_header = text_position(&output, "Column name").unwrap();
        let title = text_position(&output, "title").unwrap();
        let type_header = text_position(&output, "Logical type").unwrap();
        let integer = text_position(&output, "INTEGER").unwrap();
        let null_header = text_position(&output, "Allow nulls").unwrap();
        assert!(
            (name_header.x - title.x).abs() < 12.0,
            "name header {name_header:?}, row {title:?}"
        );
        assert!(
            (type_header.x - integer.x).abs() < 12.0,
            "type header {type_header:?}, row {integer:?}"
        );
        assert!(null_header.x > integer.x);
        let window_id = egui::Id::unique(Some("Import CSV"));
        let before = egui::containers::AreaState::load(&ctx, window_id)
            .unwrap()
            .rect();
        let corner = before.right_bottom() - Vec2::splat(2.0);
        let destination = corner + Vec2::new(90.0, 100.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(
            &mut editor,
            vec![egui::Event::PointerMoved(corner), button(corner, true)],
        );
        let _ = frame(&mut editor, vec![egui::Event::PointerMoved(destination)]);
        let _ = frame(&mut editor, vec![button(destination, false)]);
        let _ = frame(&mut editor, vec![]);
        let after = egui::containers::AreaState::load(&ctx, window_id)
            .unwrap()
            .rect();
        assert!(
            after.width() > before.width() + 50.0,
            "before {before:?}, after {after:?}"
        );
        assert!(
            after.height() > before.height() + 50.0,
            "before {before:?}, after {after:?}"
        );
    }

    #[test]
    fn preview_can_be_cancelled_without_changing_the_diagram() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("movies.csv");
        std::fs::write(&source, "id,title\n1,Film\n").unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.preview_csv(&source).unwrap();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| {
            crate::editor::test_frame(&ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                    events,
                    ..Default::default()
                },
                |root| editor.show_import_preview(root.ctx()),
            )
        };
        let _ = frame(&mut editor, vec![]);
        let output = frame(&mut editor, vec![]);
        let position = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == "Cancel" => {
                    Some(text.pos + text.galley.size() / 2.0)
                }
                _ => None,
            })
            .expect("cancel button is visible");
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
        assert!(editor.import_preview.is_none());
        assert!(editor.diagram.tables.is_empty());
    }

    #[test]
    fn import_is_reviewed_before_mutation_and_saved_with_diagram() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("movies.csv");
        std::fs::write(&source, "id,title,score\n1,Film,4.2\n2,Other,\n").unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.preview_csv(&source).unwrap();
        assert!(editor.diagram.tables.is_empty());
        let mut preview = editor.import_preview.take().unwrap();
        preview.name = "films".into();
        preview.columns[1].name = "name".into();
        let id = editor.add_imported_table(preview.clone()).unwrap();
        assert_eq!(editor.selected, Some(id));
        let table = &editor.diagram.tables[0];
        assert_eq!(table.name, "films");
        assert_eq!(table.columns.len(), 3);
        assert_eq!(table.columns[1].name, "name");
        assert!(table.columns[0].primary_key);
        assert!(table.columns[2].nullable);
        let before = serde_json::to_string(&editor.diagram).unwrap();
        assert!(editor.add_imported_table(preview).is_err());
        assert_eq!(before, serde_json::to_string(&editor.diagram).unwrap());
        let path = dir.path().join("diagram.json");
        editor.save_diagram(&path).unwrap();
        let restored = crate::storage::load_diagram(&path).unwrap();
        assert_eq!(restored.tables[0].columns[2].data_type, "DECIMAL");
    }

    #[test]
    fn json_choices_and_select_all_work_through_review_buttons() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("movies.csv");
        let mut writer = ::csv::Writer::from_path(&source).unwrap();
        writer.write_record(["id", "genres", "company"]).unwrap();
        writer
            .write_record(["1", r#"[{"name":"Drama"}]"#, r#"{"name":"Studio"}"#])
            .unwrap();
        writer.flush().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.preview_csv(&source).unwrap();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| {
            crate::editor::test_frame(&ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
                    events,
                    ..Default::default()
                },
                |root| {
                    let ctx_owned = root.ctx().clone();
                    let ctx = &ctx_owned;
                    egui::CentralPanel::default().show(root, |ui| editor.canvas(ui));
                    editor.show_import_preview(ctx);
                },
            )
        };
        for _ in 0..3 {
            let _ = frame(&mut editor, vec![]);
        }
        for (label, expected_tables) in [
            ("Expand", 2),
            ("Select all JSON", 3),
            ("Keep all as text", 1),
            ("Select all JSON", 3),
            ("Add tables", 3),
        ] {
            let output = frame(&mut editor, vec![]);
            let position = text_position(&output, label).expect("review control is visible")
                + Vec2::new(5.0, 5.0);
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
            if label != "Add tables" {
                assert!(editor.diagram.tables.is_empty());
                assert_eq!(
                    editor
                        .import_preview
                        .as_ref()
                        .unwrap()
                        .plan()
                        .unwrap()
                        .tables
                        .len(),
                    expected_tables
                );
            }
        }
        assert!(editor.import_preview.is_none());
        for _ in 0..3 {
            let _ = frame(&mut editor, vec![]);
        }
        assert_eq!(editor.diagram.tables.len(), 3);
        assert_eq!(editor.diagram.relationships.len(), 2);
        assert_eq!(editor.selected, None);
        assert_eq!(
            editor.selected_tables,
            editor.diagram.tables.iter().map(|t| t.id).collect()
        );
        let positions: Vec<_> = editor.diagram.tables.iter().map(|t| (t.x, t.y)).collect();
        canvas::move_selection(
            &mut editor.diagram,
            &editor.selected_tables,
            Vec2::new(20.0, 30.0),
        );
        for (table, (x, y)) in editor.diagram.tables.iter().zip(positions) {
            assert_eq!((table.x, table.y), (x + 20.0, y + 30.0));
        }
        editor.diagram.validate().unwrap();
        let path = dir.path().join("diagram.json");
        editor.save_diagram(&path).unwrap();
        let restored = crate::storage::load_diagram(&path).unwrap();
        assert_eq!(restored.tables.len(), 3);
        assert_eq!(restored.relationships.len(), 2);
        for link in &restored.relationships {
            let parent = restored
                .tables
                .iter()
                .find(|t| t.id == link.to_table)
                .unwrap();
            assert!(
                parent
                    .columns
                    .iter()
                    .find(|c| c.id == link.to_column)
                    .unwrap()
                    .primary_key
            );
        }
    }

    #[test]
    fn child_table_name_conflicts_fail_without_partial_import() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("movies.csv");
        std::fs::write(&source, "id,genres\n1,\"[{\"\"name\"\":\"\"Drama\"\"}]\"\n").unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.diagram.add_table();
        editor.diagram.tables[0].name = "movies_genres".into();
        editor.preview_csv(&source).unwrap();
        let mut preview = editor.import_preview.take().unwrap();
        preview.select_all_json(true);
        let before = serde_json::to_string(&editor.diagram).unwrap();
        assert!(
            editor
                .add_imported_table(preview.clone())
                .unwrap_err()
                .contains("movies_genres")
        );
        assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
        preview.name = "films".into();
        editor.add_imported_table(preview).unwrap();
        assert_eq!(editor.diagram.tables.len(), 3);
        editor.diagram.validate().unwrap();
    }
}
