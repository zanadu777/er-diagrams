use super::*;
use crate::diagram::models::{DatabaseSource, Dbms, Schema};
use std::{collections::HashMap, sync::mpsc};

type RefreshResult = (usize, DatabaseSource, Result<Schema, String>);

#[derive(Clone, Copy, PartialEq)]
enum ModelKind {
    Logical,
    Physical,
    Actual,
}

struct IslandSelection {
    model: usize,
    kind: ModelKind,
    members: Vec<u64>,
}

pub(super) struct Explorer {
    island: Option<IslandSelection>,
    open: bool,
    pub(super) pending_source: Option<DatabaseSource>,
    live: HashMap<usize, (DatabaseSource, Schema)>,
    worker: Option<mpsc::Receiver<RefreshResult>>,
    pub(super) connect_model: Option<usize>,
}

impl Default for Explorer {
    fn default() -> Self {
        Self {
            island: None,
            open: true,
            pending_source: None,
            live: HashMap::new(),
            worker: None,
            connect_model: None,
        }
    }
}

pub(super) fn physical_schema(
    preview: &crate::import::sqlite::SqlitePreview,
) -> Result<Schema, String> {
    if preview.native_types.len() != preview.tables.len() {
        return Err("The database schema is missing native column types.".into());
    }
    let mut schema = Schema::from_plan(&preview.plan()?);
    let selected_types = preview
        .native_types
        .iter()
        .zip(&preview.selected)
        .filter_map(|(types, selected)| selected.then_some(types));
    for (table, types) in schema.tables.iter_mut().zip(selected_types) {
        if table.columns.len() != types.len() {
            return Err(format!(
                "Native column types do not match table '{}'.",
                table.name
            ));
        }
        for (column, native) in table.columns.iter_mut().zip(types) {
            column.data_type = native.clone();
            column.length = None;
        }
    }
    Ok(schema)
}

fn table_icon(ui: &mut egui::Ui, color: [u8; 3]) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(13.0, 13.0), egui::Sense::hover());
    let rect = rect.shrink(1.0);
    let painter = ui.painter();
    let tint = egui::Color32::from_rgb(color[0], color[1], color[2]);
    let grid_color = egui::Color32::from_rgb(
        (u16::from(color[0]) * 2 / 3) as u8,
        (u16::from(color[1]) * 2 / 3) as u8,
        (u16::from(color[2]) * 2 / 3) as u8,
    );
    let stroke = egui::Stroke::new(0.65_f32, grid_color);
    painter.rect_filled(rect, 0.0, tint);
    painter.rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Inside);
    for fraction in [1.0 / 3.0, 2.0 / 3.0] {
        let x = egui::lerp(rect.x_range(), fraction);
        let y = egui::lerp(rect.y_range(), fraction);
        painter.line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
            stroke,
        );
        painter.line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            stroke,
        );
    }
}

fn icon_color(table: &Table, diagram_tables: &[Table]) -> [u8; 3] {
    diagram_tables
        .iter()
        .find(|candidate| {
            candidate
                .name
                .trim()
                .eq_ignore_ascii_case(table.name.trim())
        })
        .unwrap_or(table)
        .header_color
}

fn schema_tree(
    ui: &mut egui::Ui,
    schema: &Schema,
    diagram_tables: &[Table],
    selected: &HashSet<u64>,
) -> Option<u64> {
    let mut clicked = None;
    egui::CollapsingHeader::new(format!("Tables ({})", schema.tables.len()))
        .default_open(true)
        .show(ui, |ui| {
            clicked = table_rows(ui, schema.tables.iter().collect(), diagram_tables, selected);
        });
    clicked
}

fn table_rows(
    ui: &mut egui::Ui,
    mut tables: Vec<&Table>,
    diagram_tables: &[Table],
    selected: &HashSet<u64>,
) -> Option<u64> {
    let mut clicked = None;
    tables.sort_by_key(|table| table.name.to_lowercase());
    for table in tables {
        let target = diagram_tables.iter().find(|candidate| {
            candidate
                .name
                .trim()
                .eq_ignore_ascii_case(table.name.trim())
        });
        ui.horizontal(|ui| {
            table_icon(ui, icon_color(table, diagram_tables));
            let response = ui.add_enabled(
                target.is_some(),
                egui::Button::new(&table.name)
                    .selected(target.is_some_and(|table| selected.contains(&table.id))),
            );
            if let Some(target) = target {
                if response.clicked() {
                    clicked = Some(target.id);
                }
            } else {
                response.on_disabled_hover_text("No matching table in the open design.");
            }
        });
    }
    clicked
}

fn decomposition_tree(
    ui: &mut egui::Ui,
    schema: &Schema,
    diagram_tables: &[Table],
    selected: &HashSet<u64>,
    active: Option<&[u64]>,
) -> (Option<u64>, Option<Vec<u64>>) {
    let mut table_click = None;
    let mut island_click = None;
    egui::CollapsingHeader::new("Decomposition").show(ui, |ui| {
        let (islands, disconnected) = schema.decomposition();
        for (index, members) in islands.iter().enumerate() {
            let title = format!("{} ({})", schema.island_name(members, index), members.len());
            egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                ui.make_persistent_id(("island", members)),
                false,
            )
            .show_header(ui, |ui| {
                if ui
                    .selectable_label(active == Some(members.as_slice()), title)
                    .clicked()
                {
                    island_click = Some(members.clone());
                }
            })
            .body(|ui| {
                let (cycles, non_cyclic) = schema.cycle_groups(members);
                egui::CollapsingHeader::new(format!("Cycle groups ({})", cycles.len()))
                    .default_open(true)
                    .show(ui, |ui| {
                        for (index, group) in cycles.iter().enumerate() {
                            egui::CollapsingHeader::new(format!(
                                "Cycle group {} ({})",
                                index + 1,
                                group.len()
                            ))
                            .id_salt(("cycle", group))
                            .show(ui, |ui| {
                                let tables = schema
                                    .tables
                                    .iter()
                                    .filter(|table| group.contains(&table.id))
                                    .collect();
                                table_click = table_rows(ui, tables, diagram_tables, selected)
                                    .or(table_click);
                            });
                        }
                    });
                egui::CollapsingHeader::new(format!("Non-cyclic tables ({})", non_cyclic.len()))
                    .default_open(true)
                    .show(ui, |ui| {
                        let tables = schema
                            .tables
                            .iter()
                            .filter(|table| non_cyclic.contains(&table.id))
                            .collect();
                        table_click =
                            table_rows(ui, tables, diagram_tables, selected).or(table_click);
                    });
            });
        }
        egui::CollapsingHeader::new(format!("Disconnected tables ({})", disconnected.len())).show(
            ui,
            |ui| {
                let tables = schema
                    .tables
                    .iter()
                    .filter(|table| disconnected.contains(&table.id))
                    .collect();
                table_click = table_rows(ui, tables, diagram_tables, selected).or(table_click);
            },
        );
    });
    (table_click, island_click)
}

impl Editor {
    fn attach_database_source(
        &mut self,
        index: usize,
        source: DatabaseSource,
    ) -> Result<(), String> {
        let model = self
            .diagram
            .models
            .get_mut(index)
            .ok_or("The model no longer exists.")?;
        if model.source.is_some() {
            return Err("This model already has a database source.".into());
        }
        model.source = Some(source);
        self.explorer.live.remove(&index);
        self.explorer.connect_model = None;
        Ok(())
    }

    fn show_connect_database(&mut self, ctx: &egui::Context) {
        let Some(index) = self.explorer.connect_model else {
            return;
        };
        let Some(model) = self.diagram.models.get(index) else {
            self.explorer.connect_model = None;
            return;
        };
        if model.source.is_some() {
            self.explorer.connect_model = None;
            return;
        }
        let title = format!("Connect to database — {}", model.name);
        let sources = self.saved_database_sources();
        let mut open = true;
        let mut cancel = false;
        let mut selected = None;
        egui::Window::new(title)
            .id(egui::Id::unique("attach_database"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .show(ctx, |ui| {
                ui.label("Attach a source to this model without changing its tables or snapshots.");
                ui.label("Use Refresh / Connect afterwards to read the current database schema.");
                ui.label("Save the diagram to retain this connection.");
                ui.separator();
                if ui.button("Choose SQLite database...").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("SQLite database", &["db", "sqlite", "sqlite3"])
                        .pick_file()
                    {
                        match std::fs::canonicalize(&path) {
                            Ok(path) if path.is_file() => {
                                selected = Some(DatabaseSource::Sqlite { path })
                            }
                            Ok(_) => self.error = Some("Select a SQLite database file.".into()),
                            Err(error) => {
                                self.error =
                                    Some(format!("Could not access {}: {error}", path.display()))
                            }
                        }
                    }
                }
                ui.separator();
                ui.label("Saved SQL Server connections:");
                match &sources {
                    Ok(sources) if sources.is_empty() => {
                        ui.label("No saved connections. Create one in Import > SQL Server.");
                    }
                    Ok(sources) => {
                        egui::ScrollArea::vertical()
                            .max_height(240.0)
                            .show(ui, |ui| {
                                for source in sources {
                                    if let DatabaseSource::SqlServer {
                                        profile_name,
                                        host,
                                        port,
                                        database,
                                        ..
                                    } = source
                                    {
                                        if ui
                                            .button(format!(
                                                "{profile_name} — {host}:{port} / {database}"
                                            ))
                                            .clicked()
                                        {
                                            selected = Some(source.clone());
                                        }
                                    }
                                }
                            });
                    }
                    Err(error) => {
                        ui.label(error);
                        if ui.button("Open credential settings").clicked() {
                            self.server.settings_open = true;
                        }
                    }
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        if let Some(source) = selected {
            if let Err(error) = self.attach_database_source(index, source) {
                self.error = Some(format!("Could not attach database: {error}"));
            }
        } else if !open || cancel {
            self.explorer.connect_model = None;
        }
    }

    pub(super) fn clear_explorer_selection(&mut self) {
        self.explorer.island = None;
    }

    pub(super) fn island_inspector(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(selection) = &self.explorer.island else {
            return false;
        };
        let Some(model) = self.diagram.models.get_mut(selection.model) else {
            self.explorer.island = None;
            return false;
        };
        let schema = match selection.kind {
            ModelKind::Logical => &mut model.logical,
            ModelKind::Physical => &mut model.physical,
            ModelKind::Actual => {
                let Some((source, schema)) = self.explorer.live.get_mut(&selection.model) else {
                    self.explorer.island = None;
                    return false;
                };
                if model.source.as_ref() != Some(source) {
                    self.explorer.island = None;
                    return false;
                }
                schema
            }
        };
        let (islands, _) = schema.decomposition();
        let Some(index) = islands
            .iter()
            .position(|members| *members == selection.members)
        else {
            self.explorer.island = None;
            return false;
        };
        ui.heading("Island");
        let mut name = schema.island_name(&selection.members, index);
        ui.horizontal(|ui| {
            ui.label("Name");
            if ui.text_edit_singleline(&mut name).changed() {
                if let Some(entry) = schema
                    .island_names
                    .iter_mut()
                    .find(|entry| entry.tables == selection.members)
                {
                    entry.name = name;
                } else {
                    schema
                        .island_names
                        .push(crate::diagram::models::IslandName {
                            tables: selection.members.clone(),
                            name,
                        });
                }
            }
        });
        ui.label(format!("{} tables", selection.members.len()));
        if selection.kind == ModelKind::Actual {
            ui.label("Actual database island names are session-only.");
        }
        true
    }

    fn refresh_explorer(&mut self, index: usize, ctx: &egui::Context) -> Result<(), String> {
        let source = self.diagram.models[index]
            .source
            .clone()
            .ok_or("No database source.")?;
        let profile = match &source {
            DatabaseSource::SqlServer { .. } => Some(self.explorer_connection(&source)?),
            _ => None,
        };
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = match &source {
                DatabaseSource::Sqlite { path } => crate::import::sqlite::infer_file(path),
                DatabaseSource::SqlServer { .. } => {
                    crate::import::sql_server::import(profile.as_ref().expect("SQL Server profile"))
                }
            }
            .and_then(|preview| physical_schema(&preview));
            let _ = sender.send((index, source, result));
            ctx.request_repaint();
        });
        self.explorer.worker = Some(receiver);
        Ok(())
    }

    pub(super) fn show_explorer(&mut self, root: &mut egui::Ui) {
        if let Some(worker) = &self.explorer.worker {
            match worker.try_recv() {
                Ok((index, source, result)) => {
                    self.explorer.worker = None;
                    if self
                        .diagram
                        .models
                        .get(index)
                        .and_then(|model| model.source.as_ref())
                        == Some(&source)
                    {
                        match result {
                            Ok(schema) => {
                                self.explorer.live.insert(index, (source, schema));
                            }
                            Err(error) => {
                                self.error =
                                    Some(format!("Could not refresh actual database: {error}"));
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.explorer.worker = None;
                    self.error = Some("Database refresh worker stopped unexpectedly.".to_owned());
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if !self.explorer.open {
            egui::Panel::left("explorer_collapsed")
                .exact_size(28.0)
                .show(root, |ui| {
                    if ui
                        .button(">")
                        .on_hover_text("Expand model explorer")
                        .clicked()
                    {
                        self.explorer.open = true;
                    }
                });
            return;
        }
        let mut refresh = None;
        let mut connect = None;
        let mut query = None;
        let mut select_table = None;
        let mut select_island = None;
        egui::Panel::left("model_explorer")
            .default_size(260.0)
            .min_size(160.0)
            .show(root, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Model explorer");
                    if ui
                        .button("<")
                        .on_hover_text("Collapse model explorer")
                        .clicked()
                    {
                        self.explorer.open = false;
                    }
                });
                if self.explorer.worker.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Refreshing database...");
                    });
                }
                egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                    if self.diagram.models.is_empty() {
                        ui.label("Import a schema to create model snapshots.");
                    }
                    for (index, model) in self.diagram.models.iter_mut().enumerate() {
                        ui.push_id(index, |ui| {
                            egui::CollapsingHeader::new(&model.name)
                                .default_open(true)
                                .show(ui, |ui| {
                                    for (name, schema) in [
                                        ("Logical model", &model.logical),
                                        ("Physical model", &model.physical),
                                    ] {
                                        ui.push_id(name, |ui| {
                                            egui::CollapsingHeader::new(name)
                                                .show(ui, |ui| {
                                                    if name == "Physical model" {
                                                        let source_dbms = model.source.as_ref().map(DatabaseSource::dbms);
                                                        let effective = model.physical_dbms.or(source_dbms);
                                                        egui::ComboBox::from_label("DBMS")
                                                            .selected_text(effective.map(Dbms::label).unwrap_or("Not specified"))
                                                            .show_ui(ui, |ui| {
                                                                ui.selectable_value(
                                                                    &mut model.physical_dbms,
                                                                    None,
                                                                    source_dbms.map(|dbms| format!("Source DBMS ({})", dbms.label())).unwrap_or_else(|| "Not specified".into()),
                                                                );
                                                                for dbms in [Dbms::Sqlite, Dbms::SqlServer] {
                                                                    ui.selectable_value(&mut model.physical_dbms, Some(dbms), dbms.label());
                                                                }
                                                            })
                                                            .response
                                                            .on_hover_text("Identifies the physical model's DBMS; does not convert column types or change the actual database connection.");
                                                    }
                                                    select_table = schema_tree(ui, schema, &self.diagram.tables, &self.selected_tables).or(select_table);
                                                    let kind = if name == "Logical model" { ModelKind::Logical } else { ModelKind::Physical };
                                                    let active = self.explorer.island.as_ref().filter(|selection| selection.model == index && selection.kind == kind).map(|selection| selection.members.as_slice());
                                                    let (table, island) = decomposition_tree(ui, schema, &self.diagram.tables, &self.selected_tables, active);
                                                    select_table = table.or(select_table);
                                                    if let Some(members) = island {
                                                        select_island = Some(IslandSelection { model: index, kind, members });
                                                    }
                                                });
                                        });
                                    }
                                    if let Some(source) = &model.source {
                                        egui::CollapsingHeader::new("Actual database").default_open(true).show(
                                            ui,
                                            |ui| {
                                                match source {
                                                    DatabaseSource::Sqlite { path } => {
                                                        ui.label(path.display().to_string());
                                                    }
                                                    DatabaseSource::SqlServer {
                                                        host,
                                                        port,
                                                        database,
                                                        ..
                                                    } => {
                                                        ui.add(egui::Label::new(format!(
                                                            "{host}:{port} / {database}"
                                                        )).sense(egui::Sense::click())).context_menu(|ui| {
                                                            if ui.button("Query").clicked() {
                                                                query = Some(source.clone());
                                                                ui.close();
                                                            }
                                                        });
                                                    }
                                                }
                                                if ui
                                                    .add_enabled(
                                                        self.explorer.worker.is_none(),
                                                        egui::Button::new("Refresh / Connect"),
                                                    )
                                                    .clicked()
                                                {
                                                    refresh = Some(index);
                                                }
                                                if let Some((_, schema)) =
                                                    self.explorer.live.get(&index).filter(
                                                        |(cached_source, _)| {
                                                            cached_source == source
                                                        },
                                                    )
                                                {
                                                    ui.label("Last successful refresh (not saved)");
                                                    select_table = schema_tree(ui, schema, &self.diagram.tables, &self.selected_tables).or(select_table);
                                                    let active = self.explorer.island.as_ref().filter(|selection| selection.model == index && selection.kind == ModelKind::Actual).map(|selection| selection.members.as_slice());
                                                    let (table, island) = decomposition_tree(ui, schema, &self.diagram.tables, &self.selected_tables, active);
                                                    select_table = table.or(select_table);
                                                    if let Some(members) = island {
                                                        select_island = Some(IslandSelection { model: index, kind: ModelKind::Actual, members });
                                                    }
                                                } else {
                                                    ui.label(
                                                        "Not loaded. Refresh to read the database.",
                                                    );
                                                }
                                            },
                                        );
                                    } else if ui.button("Connect to database...").clicked() {
                                        connect = Some(index);
                                    }
                                });
                        });
                    }
                });
            });
        if let Some(index) = connect {
            self.explorer.connect_model = Some(index);
        }
        if let Some(source) = query {
            let id = self.queries.open(source);
            self.active_tab = DesignTab::Query(id);
        }
        self.show_connect_database(root.ctx());
        if let Some(id) = select_table {
            self.apply_selection(HashSet::from([id]));
        }
        if let Some(selection) = select_island {
            self.explorer.island = Some(selection);
        }
        if let Some(index) = refresh {
            if let Err(error) = self.refresh_explorer(index, root.ctx()) {
                self.error = Some(error);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagram::models::ImportedModels;

    #[test]
    fn sql_server_context_menu_opens_query_tab() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        let schema = Schema { tables: vec![], relationships: vec![], island_names: vec![] };
        editor.diagram.models.push(ImportedModels {
            name: "Example".into(),
            logical: schema.clone(),
            physical: schema,
            physical_dbms: None,
            source: Some(DatabaseSource::SqlServer {
                profile_name: "test".into(), host: "localhost".into(), port: "1433".into(),
                database: "example".into(), windows_auth: true, ca_file: String::new(),
                trust_server_certificate: false,
            }),
        });
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| {
            crate::editor::test_frame(&ctx, egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                events, ..Default::default()
            }, |root| editor.show_explorer(root))
        };
        fn label(shape: &egui::Shape, text: &str) -> Option<Rect> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == text => Some(Rect::from_min_size(t.pos, t.galley.size())),
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| label(s, text)),
                _ => None,
            }
        }
        let output = frame(&mut editor, vec![]);
        let pos = output.shapes.iter().find_map(|s| label(&s.shape, "localhost:1433 / example")).unwrap().center();
        let pointer = |pos, button, pressed| egui::Event::PointerButton {
            pos, button, pressed, modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(&mut editor, vec![egui::Event::PointerMoved(pos), pointer(pos, egui::PointerButton::Secondary, true)]);
        let _ = frame(&mut editor, vec![pointer(pos, egui::PointerButton::Secondary, false)]);
        let output = frame(&mut editor, vec![]);
        let menu = output.shapes.iter().find_map(|s| label(&s.shape, "Query")).unwrap().center();
        let _ = frame(&mut editor, vec![egui::Event::PointerMoved(menu), pointer(menu, egui::PointerButton::Primary, true)]);
        let _ = frame(&mut editor, vec![pointer(menu, egui::PointerButton::Primary, false)]);
        assert!(matches!(editor.active_tab, DesignTab::Query(_)));
        assert_eq!(editor.queries.tabs().count(), 1);
    }

    #[test]
    fn attach_sqlite_source_to_legacy_model_and_refresh_after_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("source.db");
        let connection = rusqlite::Connection::open(&database).unwrap();
        connection
            .execute_batch("CREATE TABLE live_table (id INTEGER PRIMARY KEY);")
            .unwrap();
        let path = dir.path().join("legacy.json");
        let mut original = Diagram::new();
        original.add_table();
        crate::storage::save_diagram(&path, &original).unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.open_diagram(&path).unwrap();
        let before_tables = editor.diagram.tables.clone();
        let logical = editor.diagram.models[0].logical.clone();
        let physical = editor.diagram.models[0].physical.clone();
        assert!(editor.diagram.models[0].source.is_none());
        editor
            .attach_database_source(
                0,
                DatabaseSource::Sqlite {
                    path: database.clone(),
                },
            )
            .unwrap();
        assert!(
            editor
                .attach_database_source(
                    0,
                    DatabaseSource::Sqlite {
                        path: database.clone()
                    }
                )
                .is_err()
        );
        assert!(
            editor
                .attach_database_source(
                    99,
                    DatabaseSource::Sqlite {
                        path: database.clone()
                    }
                )
                .is_err()
        );
        assert!(editor.diagram.tables == before_tables);
        assert!(editor.diagram.models[0].logical == logical);
        assert!(editor.diagram.models[0].physical == physical);
        assert!(editor.explorer.live.is_empty());
        editor.save_diagram(&path).unwrap();
        let mut reopened = Editor::new(Ok(dir.path().join("settings.json")));
        assert_eq!(
            reopened.diagram.models[0].source,
            Some(DatabaseSource::Sqlite { path: database })
        );
        let ctx = egui::Context::default();
        reopened.refresh_explorer(0, &ctx).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while reopened.explorer.worker.is_some() {
            assert!(std::time::Instant::now() < deadline);
            let _ = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
                reopened.show_explorer(root)
            });
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(reopened.error.is_none(), "{:?}", reopened.error);
        assert_eq!(reopened.explorer.live[&0].1.tables[0].name, "live_table");
        assert!(reopened.diagram.models[0].logical == logical);
        assert!(reopened.diagram.models[0].physical == physical);
    }

    #[test]
    fn island_name_is_editable_in_inspector_independently() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        let parent = editor.diagram.add_table();
        let child = editor.diagram.add_table();
        editor.diagram.link_tables(child, parent).unwrap();
        let schema = Schema {
            tables: editor.diagram.tables.clone(),
            relationships: editor.diagram.relationships.clone(),
            island_names: vec![],
        };
        let members = schema.decomposition().0[0].clone();
        editor.diagram.models.push(ImportedModels {
            name: "Example".into(),
            logical: schema.clone(),
            physical: schema,
            physical_dbms: None,
            source: None,
        });
        editor.explorer.island = Some(IslandSelection {
            model: 0,
            kind: ModelKind::Physical,
            members: members.clone(),
        });
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| {
            crate::editor::test_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| editor.inspector(ui));
                },
            )
        };
        let output = frame(&mut editor, vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    (text.galley.text() == "Island 1").then(|| text.pos + text.galley.size() / 2.0)
                } else {
                    None
                }
            })
            .expect("island name input");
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
        frame(
            &mut editor,
            vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers {
                        ctrl: true,
                        command: true,
                        ..Default::default()
                    },
                },
                egui::Event::Text("Sales".into()),
            ],
        );
        assert_eq!(
            editor.diagram.models[0].physical.island_name(&members, 0),
            "Sales"
        );
        assert_eq!(
            editor.diagram.models[0].logical.island_name(&members, 0),
            "Island 1"
        );
    }

    #[test]
    fn tree_click_selects_matching_design_table_without_column_rows() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        let id = editor.diagram.add_table();
        editor.diagram.tables[0].name = "dbo.Example".into();
        editor.diagram.tables[0].columns[0].name = "HiddenColumn".into();
        let mut table = editor.diagram.tables[0].clone();
        table.id += 100;
        let schema = Schema {
            island_names: vec![],
            tables: vec![table],
            relationships: vec![],
        };
        let ctx = egui::Context::default();
        let mut frame = |events| {
            crate::editor::test_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        if let Some(id) = schema_tree(
                            ui,
                            &schema,
                            &editor.diagram.tables,
                            &editor.selected_tables,
                        ) {
                            editor.apply_selection(HashSet::from([id]));
                        }
                    });
                },
            )
        };
        let output = frame(vec![]);
        let mut position = None;
        for shape in &output.shapes {
            if let egui::Shape::Text(text) = &shape.shape {
                assert!(!text.galley.text().contains("HiddenColumn"));
                if text.galley.text() == "dbo.Example" {
                    position = Some(text.pos + text.galley.size() / 2.0);
                }
            }
        }
        let pos = position.expect("table row");
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(pos), button(true)]);
        frame(vec![button(false)]);
        assert_eq!(editor.selected, Some(id));
        assert_eq!(editor.selected_tables, HashSet::from([id]));
    }

    #[test]
    fn icons_follow_canvas_colors_by_name_not_snapshot_id() {
        let mut diagram = Diagram::new();
        diagram.add_table();
        diagram.tables[0].name = "dbo.Example".into();
        diagram.tables[0].header_color = [20, 100, 180];
        let mut snapshot = diagram.tables[0].clone();
        snapshot.id += 100;
        snapshot.name = "DBO.example".into();
        snapshot.header_color = [180, 90, 20];
        assert_eq!(icon_color(&snapshot, &diagram.tables), [20, 100, 180]);
        diagram.tables[0].header_color = [80, 160, 40];
        assert_eq!(icon_color(&snapshot, &diagram.tables), [80, 160, 40]);
        snapshot.name = "Different".into();
        assert_eq!(icon_color(&snapshot, &diagram.tables), [180, 90, 20]);
    }

    #[test]
    fn actual_refresh_is_explicit_transient_and_does_not_change_models_or_canvas() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source.db");
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection
            .execute_batch("CREATE TABLE first_table (id INTEGER PRIMARY KEY);")
            .unwrap();
        let preview = crate::import::sqlite::infer_file(&path).unwrap();
        let schema = physical_schema(&preview).unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.diagram.models.push(ImportedModels {
            name: "source".into(),
            logical: schema.clone(),
            physical: schema,
            physical_dbms: Some(Dbms::Sqlite),
            source: Some(DatabaseSource::Sqlite { path: path.clone() }),
        });
        editor.diagram.add_table();
        let selected = editor.diagram.tables[0].id;
        editor.click_table(selected);
        let before = serde_json::to_string(&editor.diagram).unwrap();
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor| {
            let _ = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
                editor.show_explorer(root)
            });
        };
        frame(&mut editor);
        assert!(editor.explorer.worker.is_none());
        assert!(editor.explorer.live.is_empty());
        connection
            .execute_batch("CREATE TABLE live_only_table (id INTEGER);")
            .unwrap();
        drop(connection);
        let wait = |editor: &mut Editor| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while editor.explorer.worker.is_some() {
                assert!(std::time::Instant::now() < deadline);
                frame(editor);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        };
        editor.refresh_explorer(0, &ctx).unwrap();
        wait(&mut editor);
        assert!(editor.error.is_none(), "{:?}", editor.error);
        assert_eq!(editor.explorer.live[&0].1.tables.len(), 2);
        assert_eq!(serde_json::to_string(&editor.diagram).unwrap(), before);
        assert_eq!(editor.selected, Some(selected));
        let saved = dir.path().join("diagram.json");
        editor.save_diagram(&saved).unwrap();
        assert!(
            !std::fs::read_to_string(&saved)
                .unwrap()
                .contains("live_only_table")
        );
        let restored = Editor::new(Ok(dir.path().join("settings.json")));
        assert!(restored.explorer.live.is_empty());
        assert!(restored.explorer.worker.is_none());
        assert_eq!(restored.diagram.models[0].physical.tables.len(), 1);
        std::fs::remove_file(path).unwrap();
        editor.refresh_explorer(0, &ctx).unwrap();
        wait(&mut editor);
        assert!(
            editor
                .error
                .as_ref()
                .unwrap()
                .contains("Could not refresh actual database")
        );
        assert_eq!(editor.explorer.live[&0].1.tables.len(), 2);
    }

    #[test]
    fn explorer_can_collapse_and_reopen_without_changing_canvas_selection() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        let id = editor.diagram.add_table();
        editor.click_table(id);
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| {
            crate::editor::test_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                    events,
                    ..Default::default()
                },
                |root| editor.show_explorer(root),
            )
        };
        let click_label = |editor: &mut Editor, label: &str| {
            frame(editor, vec![]);
            let output = frame(editor, vec![]);
            let pos = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == label => {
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
            frame(editor, vec![egui::Event::PointerMoved(pos), button(true)]);
            frame(editor, vec![button(false)]);
        };
        click_label(&mut editor, "<");
        assert!(!editor.explorer.open);
        click_label(&mut editor, ">");
        assert!(editor.explorer.open);
        assert_eq!(editor.selected, Some(id));
    }
}
