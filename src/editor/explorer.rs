use super::*;
use crate::ddl::object_script::ObjectScript;
use crate::diagram::models::{ActualDatabase, DatabaseSource, Dbms, Schema};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::mpsc,
};

pub type RefreshKey = (usize, DatabaseSource);
pub type RefreshResult = (RefreshKey, Result<(Schema, Schema, Option<crate::dbms::DatabaseCreationOptions>), String>);
#[path = "explorer_catalog.rs"]
pub mod catalog;
#[path = "explorer_checks.rs"]
pub mod checks;
#[path = "explorer_defaults.rs"]
pub mod defaults;
#[path = "explorer_foreign_keys.rs"]
pub mod foreign_keys;
#[path = "explorer_functions.rs"]
pub mod functions;
#[path = "explorer_indexes.rs"]
pub mod indexes;
#[path = "explorer_keys.rs"]
pub mod keys;
#[path = "explorer_refresh.rs"]
pub mod model_refresh;
#[path = "explorer_procedures.rs"]
pub mod procedures;
#[path = "explorer_sequences.rs"]
pub mod sequences;
#[path = "explorer_synonyms.rs"]
pub mod synonyms;
#[path = "explorer_triggers.rs"]
pub mod triggers;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum ModelKind {
    Logical,
    Physical(usize),
    Actual(DatabaseSource),
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum Node {
    Design,
    DesignTables,
    DesignTable(u64),
    Model(usize),
    Logical(usize),
    Physicals(usize),
    Physical(usize, usize),
    Actuals(usize, usize),
    Actual(usize, usize, DatabaseSource),
    Schema(usize, ModelKind, SchemaNode),
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum SchemaNode {
    Tables,
    Views,
    Indexes(Option<u64>),
    Index(u64, Option<String>),
    Checks(Option<u64>),
    Check(u64, String),
    Defaults(Option<u64>),
    Default(u64, String),
    ForeignKeys(Option<u64>),
    ForeignKey(u64, String),
    Keys(Option<u64>),
    Key(u64, String),
    Triggers(Option<u64>),
    Trigger(u64, String),
    Sequences,
    Sequence(String),
    Synonyms,
    Synonym(String),
    Catalog(crate::ddl::metadata::CatalogKind, Option<String>),
    Procedures,
    Procedure(String),
    Function(String),
    Functions,
    View(String),
    StructuredView(String, String),
    Decomposition,
    Island(Vec<u64>),
    Cycles(Vec<u64>),
    Cycle(Vec<u64>, Vec<u64>),
    NonCyclic(Vec<u64>),
    Disconnected,
    Table(TableLocation, u64),
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum TableLocation {
    Tables,
    Cycle(Vec<u64>, Vec<u64>),
    NonCyclic(Vec<u64>),
    Disconnected,
}

pub struct Rename {
    pub node: Node,
    pub text: String,
    pub focus: bool,
}

#[derive(Clone)]
pub struct IslandSelection {
    pub model: usize,
    pub kind: ModelKind,
    pub members: Vec<u64>,
}

pub struct CreationRecovery {
    pub model: usize,
    pub physical: usize,
    pub schema: Schema,
    pub receiver: mpsc::Receiver<Result<String, String>>,
}

pub struct TableScriptWorker {
    pub model: usize,
    pub kind: ModelKind,
    pub receiver: mpsc::Receiver<Result<(Schema, String), String>>,
}

pub struct DuckDbCreationWorker {
    pub path: PathBuf,
    pub receiver: mpsc::Receiver<Result<(), String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowCountKey {
    pub node: Node,
    pub source: DatabaseSource,
    pub schema: Option<String>,
    pub table: String,
}

pub struct RowCountWorker {
    pub key: RowCountKey,
    pub receiver: mpsc::Receiver<Result<u64, String>>,
}

#[derive(Default)]
pub struct RowCountState {
    pub selected: Option<RowCountKey>,
    pub result: Option<Result<u64, String>>,
    pub worker: Option<RowCountWorker>,
}

pub struct CreatePhysicalModels {
    pub databases: HashSet<Dbms>,
    pub mapping_preset: crate::storage::TypeMappingPreset,
    pub use_size: bool,
    pub error: Option<String>,
}

pub struct Explorer {
    pub island: Option<IslandSelection>,
    pub selection: Option<Node>,
    pub rename: Option<Rename>,
    pub open: bool,
    pub width: f32,
    pub sidebar_tab: SidebarTab,
    pub server_database_selection: Option<DatabaseSource>,
    pub show_system_databases: bool,
    pub server_discovery: super::explorer_servers::ServerDiscovery,
    pub folders: super::explorer_folders::FolderExplorer,
    pub server_removal: Option<(usize, crate::vault::Profile)>,
    pub connection_export_confirmation: bool,
    pub connection_import_worker: Option<mpsc::Receiver<super::connection_file::ImportResult>>,
    pub connection_import_report: Option<Vec<String>>,
    pub close_model_confirmation: Option<usize>,
    pub pending_source: Option<DatabaseSource>,
    pub new_model_name: String,
    pub create_physical_models: Option<CreatePhysicalModels>,
    pub live: HashMap<RefreshKey, Schema>,
    pub refresh_errors: HashMap<RefreshKey, String>,
    pub worker: Option<mpsc::Receiver<RefreshResult>>,
    pub pending_refresh: VecDeque<RefreshKey>,
    pub worker_key: Option<RefreshKey>,
    pub remembered_connections: HashSet<RefreshKey>,
    pub connect_model: Option<(usize, usize)>,
    pub logical_update_confirmation: Option<usize>,
    pub creation_recovery: Option<CreationRecovery>,
    pub table_script: Option<TableScriptWorker>,
    pub duckdb_creation: Option<DuckDbCreationWorker>,
    pub duckdb_created: Option<PathBuf>,
    pub row_count: RowCountState,
    pub key_script: Option<keys::ScriptWorker>,
    pub model_refresh_requested: Option<RefreshKey>,
    pub model_refresh_result: Option<(RefreshKey, Schema, Schema, Option<crate::dbms::DatabaseCreationOptions>)>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum SidebarTab {
    #[default]
    Models,
    Servers,
    Folders,
}

pub(super) fn sidebar_tabs(ui: &mut egui::Ui, selected: &mut SidebarTab) {
    bottom_tabs(ui, "explorer_bottom_tabs", &[
        (SidebarTab::Models, "Models"),
        (SidebarTab::Servers, "Servers"),
        (SidebarTab::Folders, "Folders"),
    ], selected);
}

pub(super) fn bottom_tabs<T: Copy + PartialEq>(
    ui: &mut egui::Ui, id: &'static str, labels: &[(T, &str)], selected: &mut T,
) {
    egui::Panel::bottom(id)
        .frame(egui::Frame::NONE)
        .show_separator_line(false)
        .show(ui, |ui| {
            let font = egui::TextStyle::Button.resolve(ui.style());
            let text: Vec<_> = labels
                .iter()
                .map(|(_, label)| {
                    ui.painter().layout_no_wrap(
                        (*label).to_owned(),
                        font.clone(),
                        egui::Color32::PLACEHOLDER,
                    )
                })
                .collect();
            let height = text
                .iter()
                .map(|galley| galley.size().y)
                .fold(0.0, f32::max)
                + 10.0;
            let (strip, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), height),
                egui::Sense::hover(),
            );
            let desired_widths: Vec<_> = text.iter().map(|galley| galley.size().x + 24.0).collect();
            let scale = (strip.width() / desired_widths.iter().sum::<f32>()).min(1.0);
            let mut left = strip.left();
            let mut rects = Vec::new();
            for (index, (tab, _)) in labels.iter().enumerate() {
                let rect = egui::Rect::from_min_size(
                    egui::pos2(left, strip.top()),
                    egui::vec2(desired_widths[index] * scale, height),
                );
                if ui
                    .interact(
                        rect,
                        ui.scope_id().with(("sidebar_tab", index)),
                        egui::Sense::click(),
                    )
                    .clicked()
                {
                    *selected = *tab;
                }
                rects.push(rect);
                left = rect.right();
            }
            let painter = ui.painter();
            let border =
                egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color);
            painter.rect_filled(strip, 0.0, super::tabs::strip_color(ui.visuals().dark_mode));
            let active = rects[labels
                .iter()
                .position(|(tab, _)| tab == selected)
                .unwrap_or(0)];
            painter.line_segment([strip.left_top(), active.left_top()], border);
            painter.line_segment([active.right_top(), strip.right_top()], border);
            for (index, (tab, _)) in labels.iter().enumerate() {
                let rect = rects[index];
                if *selected == *tab {
                    let outline = vec![
                        rect.left_top(),
                        egui::pos2(rect.left(), rect.bottom() - 4.0),
                        egui::pos2(rect.left() + 4.0, rect.bottom() - 0.5),
                        egui::pos2(rect.right() - 4.0, rect.bottom() - 0.5),
                        egui::pos2(rect.right(), rect.bottom() - 4.0),
                        rect.right_top(),
                    ];
                    painter.add(egui::Shape::convex_polygon(
                        outline.clone(),
                        ui.visuals().panel_fill,
                        egui::Stroke::NONE,
                    ));
                    painter.add(egui::Shape::line(outline, border));
                } else if ui.rect_contains_pointer(rect) {
                    painter.rect_filled(
                        rect.shrink(1.0),
                        0.0,
                        ui.visuals().widgets.hovered.weak_bg_fill,
                    );
                }
                painter.with_clip_rect(rect.intersect(strip)).galley(
                    egui::pos2(
                        rect.center().x - text[index].size().x / 2.0,
                        rect.center().y - text[index].size().y / 2.0,
                    ),
                    text[index].clone(),
                    if *selected == *tab {
                        ui.visuals().strong_text_color()
                    } else {
                        ui.visuals().text_color()
                    },
                );
            }
        });
}

impl Default for Explorer {
    fn default() -> Self {
        Self {
            island: None,
            selection: None,
            rename: None,
            open: true,
            width: 260.0,
            sidebar_tab: SidebarTab::Models,
            server_database_selection: None,
            show_system_databases: false,
            server_discovery: Default::default(),
            folders: Default::default(),
            server_removal: None,
            connection_export_confirmation: false,
            connection_import_worker: None,
            connection_import_report: None,
            close_model_confirmation: None,
            pending_source: None,
            new_model_name: "New model".into(),
            create_physical_models: None,
            live: HashMap::new(),
            refresh_errors: HashMap::new(),
            worker: None,
            pending_refresh: VecDeque::new(),
            worker_key: None,
            remembered_connections: HashSet::new(),
            connect_model: None,
            logical_update_confirmation: None,
            creation_recovery: None,
            table_script: None,
            duckdb_creation: None,
            duckdb_created: None,
            row_count: RowCountState::default(),
            key_script: None,
            model_refresh_requested: None,
            model_refresh_result: None,
        }
    }
}

impl Explorer {
    pub fn has_pending_dialog(&self) -> bool {
        self.close_model_confirmation.is_some()
            || self.server_removal.is_some()
            || self.connection_export_confirmation
            || self.connection_import_report.is_some()
            || self.connect_model.is_some()
            || self.logical_update_confirmation.is_some()
            || self.create_physical_models.is_some()
            || self.model_refresh_result.is_some()
    }

    pub fn saved_connections(&self) -> Vec<crate::storage::SavedConnection> {
        let mut connections: Vec<_> = self
            .remembered_connections
            .iter()
            .map(|(model, source)| crate::storage::SavedConnection {
                model: *model,
                source: source.clone(),
            })
            .collect();
        connections.sort_by(|left, right| {
            left.model
                .cmp(&right.model)
                .then_with(|| format!("{:?}", left.source).cmp(&format!("{:?}", right.source)))
        });
        connections
    }

    pub fn restore_connection(&mut self, model: usize, source: DatabaseSource) {
        self.queue_refresh(model, source);
    }

    pub fn queue_refresh(&mut self, model: usize, source: DatabaseSource) {
        let key = (model, source);
        self.remembered_connections.insert(key.clone());
        if self.worker_key.as_ref() == Some(&key) || self.pending_refresh.contains(&key) {
            return;
        }
        self.pending_refresh.push_back(key);
    }

    pub fn schema_for_source(&self, model: usize, source: &DatabaseSource) -> Option<&Schema> {
        self.live.get(&(model, source.clone()))
    }
}

pub fn physical_schema(preview: &crate::import::ImportPreview) -> Result<Schema, String> {
    if preview.native_types.len() != preview.tables.len() {
        return Err("The database schema is missing native column types.".into());
    }
    let plan = preview.database_plan()?;
    let mut schema = Schema::from_plan(&plan);
    schema.views = preview.views.clone();
    schema.sequences = preview.sequences.clone();
    schema.synonyms = preview.synonyms.clone();
    schema.catalog = preview.catalog.clone();
    schema.functions = preview.functions.clone();
    schema.procedures = preview.procedures.clone();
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
    if !preview.table_definitions.is_empty() {
        if preview.table_definitions.len() != preview.tables.len() {
            return Err("The database schema has incomplete table scripting metadata.".into());
        }
        let definitions = preview
            .table_definitions
            .iter()
            .zip(&preview.selected)
            .filter_map(|(definition, selected)| selected.then_some(definition));
        for (table, definition) in schema.tables.iter_mut().zip(definitions) {
            let mut definition = definition.clone();
            if definition.original_columns.is_empty() {
                definition.original_columns = table.columns.clone();
            } else {
                if definition.original_columns.len() != table.columns.len() {
                    return Err(format!(
                        "Imported table definitions do not match '{}'.",
                        table.name
                    ));
                }
                for (saved, column) in definition.original_columns.iter_mut().zip(&table.columns) {
                    saved.id = column.id;
                }
            }
            table.native = Some(definition);
        }
    }
    schema.remember_database_state();
    Ok(schema)
}

pub fn recover_foreign_keys(model: &Schema, source: &Schema) -> Result<Schema, String> {
    fn edge<'a>(
        schema: &'a Schema,
        link: &Relationship,
    ) -> Option<(
        Option<&'a str>,
        &'a str,
        &'a str,
        Option<&'a str>,
        &'a str,
        &'a str,
    )> {
        let from = schema
            .tables
            .iter()
            .find(|table| table.id == link.from_table)?;
        let to = schema
            .tables
            .iter()
            .find(|table| table.id == link.to_table)?;
        Some((
            from.schema_name.as_deref(),
            from.name.as_str(),
            from.columns
                .iter()
                .find(|column| column.id == link.from_column)?
                .name
                .as_str(),
            to.schema_name.as_deref(),
            to.name.as_str(),
            to.columns
                .iter()
                .find(|column| column.id == link.to_column)?
                .name
                .as_str(),
        ))
    }

    let mut groups: HashMap<(u64, &str), Vec<&Relationship>> = HashMap::new();
    for link in &source.relationships {
        if let Some(part) = &link.foreign_key {
            groups
                .entry((link.from_table, &part.group))
                .or_default()
                .push(link);
        }
    }
    let mut recovered = model.clone();
    let mut claimed = HashSet::new();
    for ((_, group), links) in groups {
        let mut matched = Vec::new();
        for link in &links {
            let source_edge =
                edge(source, link).ok_or("The database returned an invalid foreign key.")?;
            let candidates: Vec<_> = model
                .relationships
                .iter()
                .enumerate()
                .filter(|(_, candidate)| {
                    candidate.foreign_key.is_none() && edge(model, candidate) == Some(source_edge)
                })
                .map(|(index, _)| index)
                .collect();
            if candidates.len() > 1 {
                return Err("The physical model contains ambiguous matching relationships; foreign-key metadata cannot be recovered safely.".into());
            }
            matched.push(candidates.first().copied());
        }
        if matched.iter().all(Option::is_none) {
            continue;
        }
        if matched.iter().any(Option::is_none)
            || links.len() != links[0].foreign_key.as_ref().expect("grouped link").count
        {
            return Err("A database foreign key only partially matches the physical model; its columns cannot be grouped safely.".into());
        }
        let mut name = format!("recovered:{group}");
        let mut suffix = 2;
        while recovered.relationships.iter().any(|link| {
            link.from_table == model.relationships[matched[0].unwrap()].from_table
                && link
                    .foreign_key
                    .as_ref()
                    .is_some_and(|part| part.group == name)
        }) {
            name = format!("recovered:{group}:{suffix}");
            suffix += 1;
        }
        for (link, index) in links.iter().zip(matched.into_iter()) {
            let index = index.expect("complete match");
            if !claimed.insert(index) {
                return Err("Multiple database foreign keys match the same physical relationship; metadata cannot be recovered safely.".into());
            }
            let target = &mut recovered.relationships[index];
            let part = link.foreign_key.as_ref().expect("grouped link");
            target.foreign_key = Some(crate::diagram::ForeignKeyPart {
                group: name.clone(),
                ordinal: part.ordinal,
                count: part.count,
                from_table: target.from_table,
                from_column: target.from_column,
                to_table: target.to_table,
                to_column: target.to_column,
                show_multiple_connectors: part.show_multiple_connectors,
            });
        }
    }
    if crate::ddl::needs_foreign_key_metadata(&recovered) {
        return Err("The connected database does not contain matching foreign-key metadata for every relationship in this physical model.".into());
    }
    Ok(recovered)
}

#[derive(Clone, Copy)]
pub enum Icon {
    Model,
    Logical,
    Physical,
    InvalidPhysical,
    Database,
    Folder,
    Island,
    Cycle,
    Table([u8; 3]),
}

pub fn paint_icon(ui: &egui::Ui, rect: egui::Rect, icon: Icon) {
    let painter = ui.painter();
    let stroke = egui::Stroke::new(
        1.0,
        if matches!(icon, Icon::InvalidPhysical) {
            ui.visuals().error_fg_color
        } else {
            ui.visuals().text_color()
        },
    );
    let line = |a, b| {
        painter.line_segment([a, b], stroke);
    };
    match icon {
        Icon::Table(color) => {
            painter.rect_filled(
                rect,
                0.0,
                egui::Color32::from_rgb(color[0], color[1], color[2]),
            );
            painter.rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Inside);
            for f in [1.0 / 3.0, 2.0 / 3.0] {
                let x = egui::lerp(rect.x_range(), f);
                let y = egui::lerp(rect.y_range(), f);
                line(egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom()));
                line(egui::pos2(rect.left(), y), egui::pos2(rect.right(), y));
            }
        }
        Icon::Folder => {
            let points = vec![
                rect.left_bottom(),
                rect.left_top() + egui::vec2(0.0, 2.0),
                rect.left_top() + egui::vec2(5.0, 2.0),
                rect.left_top() + egui::vec2(7.0, 4.0),
                rect.right_top() + egui::vec2(0.0, 4.0),
                rect.right_bottom(),
                rect.left_bottom(),
            ];
            painter.add(egui::Shape::line(points, stroke));
        }
        Icon::Database | Icon::Model => {
            painter.add(egui::Shape::closed_line(
                (0..20)
                    .map(|i| {
                        let angle = i as f32 * std::f32::consts::TAU / 20.0;
                        rect.center_top()
                            + egui::vec2(angle.cos() * rect.width() / 2.0, 3.0 + angle.sin() * 2.5)
                    })
                    .collect(),
                stroke,
            ));
            line(
                rect.left_top() + egui::vec2(0.0, 3.0),
                rect.left_bottom() - egui::vec2(0.0, 2.0),
            );
            line(
                rect.right_top() + egui::vec2(0.0, 3.0),
                rect.right_bottom() - egui::vec2(0.0, 2.0),
            );
            painter.add(egui::Shape::line(
                vec![
                    rect.left_bottom() - egui::vec2(0.0, 2.0),
                    rect.center_bottom(),
                    rect.right_bottom() - egui::vec2(0.0, 2.0),
                ],
                stroke,
            ));
        }
        Icon::Logical | Icon::Physical | Icon::InvalidPhysical => {
            painter.rect_stroke(rect.shrink(1.0), 0.0, stroke, egui::StrokeKind::Inside);
            line(
                rect.left_top() + egui::vec2(3.0, 4.0),
                rect.right_top() + egui::vec2(-3.0, 4.0),
            );
            line(
                rect.left_top() + egui::vec2(3.0, 7.0),
                rect.right_top() + egui::vec2(-3.0, 7.0),
            );
            if matches!(icon, Icon::Physical | Icon::InvalidPhysical) {
                line(
                    rect.left_top() + egui::vec2(3.0, 10.0),
                    rect.right_top() + egui::vec2(-3.0, 10.0),
                );
            }
        }
        Icon::Island | Icon::Cycle => {
            painter.circle_stroke(rect.center(), 5.0, stroke);
            painter.circle_filled(rect.center_top() + egui::vec2(0.0, 2.0), 1.6, stroke.color);
            painter.circle_filled(
                rect.left_bottom() + egui::vec2(2.0, -3.0),
                1.6,
                stroke.color,
            );
            if matches!(icon, Icon::Cycle) {
                painter.circle_filled(
                    rect.right_bottom() + egui::vec2(-2.0, -3.0),
                    1.6,
                    stroke.color,
                );
            }
        }
    }
}

pub fn icon_color(table: &Table, diagram_tables: &[Table]) -> [u8; 3] {
    diagram_tables
        .iter()
        .find(|candidate| {
            let same_schema = match (&candidate.schema_name, &table.schema_name) {
                (Some(left), Some(right)) => left.trim().eq_ignore_ascii_case(right.trim()),
                (None, None) => true,
                _ => false,
            };
            same_schema
                && candidate
                    .name
                    .trim()
                    .eq_ignore_ascii_case(table.name.trim())
        })
        .unwrap_or(table)
        .header_color
}

pub struct TreeState<'a> {
    pub registry: &'a crate::dbms::Registry,
    pub index_folder_placement: crate::storage::IndexFolderPlacement,
    pub selected: &'a Option<Node>,
    pub rename: &'a mut Option<Rename>,
    pub clicked: Option<Node>,
    pub commit: Option<(Node, String)>,
    pub script_tables: Option<(usize, ModelKind)>,
    pub create_duckdb: Option<(usize, usize)>,
    pub script_object: Option<(usize, ModelKind, ObjectScript)>,
    pub open_view: Option<(usize, ModelKind, crate::diagram::models::ViewIdentity)>,
    pub diagram_view: Option<(usize, ModelKind, crate::diagram::models::ViewIdentity)>,
}

pub fn node_row(
    ui: &mut egui::Ui,
    tree: &mut TreeState<'_>,
    node: &Node,
    title: &str,
    icon: Icon,
) -> egui::Response {
    node_row_with_status(ui, tree, node, title, icon, None)
}

fn node_row_with_status(
    ui: &mut egui::Ui,
    tree: &mut TreeState<'_>,
    node: &Node,
    title: &str,
    icon: Icon,
    status: Option<&str>,
) -> egui::Response {
    if let Some(rename) = tree.rename.as_mut().filter(|rename| &rename.node == node) {
        let response = ui
            .horizontal(|ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                paint_icon(ui, rect, icon);
                ui.add(
                    egui::TextEdit::singleline(&mut rename.text)
                        .desired_width(150.0)
                        .id_source(("rename", node)),
                )
            })
            .inner;
        if rename.focus {
            response.request_focus();
            rename.focus = false;
        }
        let cancel = ui.input(|input| input.key_pressed(egui::Key::Escape));
        let commit = ui.input(|input| input.key_pressed(egui::Key::Enter)) || response.lost_focus();
        if cancel {
            *tree.rename = None;
        } else if commit {
            let rename = tree.rename.take().unwrap();
            if !rename.text.trim().is_empty() {
                tree.commit = Some((rename.node, rename.text.trim().to_owned()));
            }
        }
        return response;
    }
    let selected = tree.selected.as_ref() == Some(node);
    let error = status.is_some();
    let label = egui::RichText::new(format!("     {title}")).color(if error {
        ui.visuals().error_fg_color
    } else {
        ui.visuals().text_color()
    });
    let mut button = egui::Button::selectable(selected, label)
        .wrap_mode(egui::TextWrapMode::Truncate);
    let category = match node {
        Node::Design => Some(super::tabs::TabKind::Logical),
        Node::Physical(_, _) => Some(super::tabs::TabKind::Physical),
        _ => None,
    };
    if error {
        let fill = if ui.visuals().dark_mode {
            egui::Color32::from_rgb(92, 40, 42)
        } else {
            egui::Color32::from_rgb(255, 220, 220)
        };
        button = button.fill(fill);
    } else if let Some(category) = category {
        let fill = if selected || ui.visuals().dark_mode {
            category.selected_color(ui.visuals().dark_mode)
        } else {
            category.surface_color(ui.visuals().window_fill())
        };
        button = button.fill(fill);
    } else if selected {
        button = button.fill(ui.visuals().selection.bg_fill);
    }
    let response = ui.add(button);
    let rect = egui::Rect::from_center_size(
        egui::pos2(response.rect.left() + 10.0, response.rect.center().y),
        egui::vec2(12.0, 12.0),
    );
    paint_icon(ui, rect, icon);
    if response.clicked() || response.secondary_clicked() {
        tree.clicked = Some(node.clone());
    }
    response.on_hover_text(status.unwrap_or(title))
}

pub fn tree_header(
    ui: &mut egui::Ui,
    tree: &mut TreeState<'_>,
    node: Node,
    title: &str,
    icon: Icon,
    open: bool,
    menu: impl FnOnce(&mut egui::Ui, &mut TreeState<'_>),
    body: impl FnOnce(&mut egui::Ui, &mut TreeState<'_>),
) {
    tree_header_with_status(ui, tree, node, title, icon, open, menu, body, None);
}

fn tree_header_with_status(
    ui: &mut egui::Ui,
    tree: &mut TreeState<'_>,
    node: Node,
    title: &str,
    icon: Icon,
    open: bool,
    menu: impl FnOnce(&mut egui::Ui, &mut TreeState<'_>),
    body: impl FnOnce(&mut egui::Ui, &mut TreeState<'_>),
    status: Option<&str>,
) {
    egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        ui.make_persistent_id(&node),
        open,
    )
    .show_header(ui, |ui| {
        let icon = if status.is_some() && matches!(icon, Icon::Physical) {
            Icon::InvalidPhysical
        } else {
            icon
        };
        let response = node_row_with_status(ui, tree, &node, title, icon, status);
        response.context_menu(|ui| menu(ui, tree));
    })
    .body(|ui| body(ui, tree));
}

pub fn schema_tree(
    ui: &mut egui::Ui,
    tree: &mut TreeState<'_>,
    model: usize,
    kind: ModelKind,
    schema: &Schema,
    diagram: &[Table],
    dbms: Option<Dbms>,
) {
    let node = |part| Node::Schema(model, kind.clone(), part);
    tree_header(
        ui,
        tree,
        node(SchemaNode::Tables),
        &format!("Tables ({})", schema.tables.len()),
        Icon::Folder,
        schema.tables.len() <= 20,
        |ui, tree| {
            if kind != ModelKind::Logical && ui.button("Script tables").clicked() {
                tree.script_tables = Some((model, kind.clone()));
                ui.close();
            }
            if dbms == Some(Dbms::DuckDb)
                && let ModelKind::Physical(physical) = &kind
                && ui.button("Create and verify DuckDB file...").clicked()
            {
                tree.create_duckdb = Some((model, *physical));
                ui.close();
            }
        },
        |ui, tree| {
            table_rows(
                ui,
                tree,
                model,
                &kind,
                schema.tables.iter().collect(),
                diagram,
                TableLocation::Tables,
                dbms,
            );
        },
    );
    {
        tree_header(
            ui,
            tree,
            node(SchemaNode::Views),
            &format!("Views ({})", schema.views.len()),
            Icon::Folder,
            false,
            |ui, tree| {
                if kind != ModelKind::Logical && ui.button("Script views").clicked() {
                    tree.script_object = Some((model, kind.clone(), ObjectScript::Views));
                    ui.close();
                }
            },
            |ui, tree| {
                let mut views: Vec<_> = schema.views.iter().collect();
                views.sort_by_key(|view| {
                    (
                        view.schema_name.as_deref().unwrap_or("").to_lowercase(),
                        view.name.to_lowercase(),
                    )
                });
                for view in views {
                    let identity = view.identity();
                    let view_node = match &view.schema_name {
                        Some(schema_name) => {
                            SchemaNode::StructuredView(schema_name.clone(), view.name.clone())
                        }
                        None => SchemaNode::View(view.name.clone()),
                    };
                    let response = node_row(
                        ui,
                        tree,
                        &node(view_node),
                        &view.qualified_name(),
                        Icon::Physical,
                    );
                    if response.double_clicked() {
                        tree.open_view = Some((model, kind.clone(), identity.clone()));
                    }
                    response.context_menu(|ui| {
                        if ui.button("Open as diagram").clicked() {
                            tree.diagram_view = Some((model, kind.clone(), identity.clone()));
                            ui.close();
                        }
                        if ui.button("Open definition").clicked() {
                            tree.open_view = Some((model, kind.clone(), identity.clone()));
                            ui.close();
                        }
                        if kind != ModelKind::Logical && ui.button("Script view").clicked() {
                            tree.open_view = Some((model, kind.clone(), identity.clone()));
                            ui.close();
                        }
                    });
                }
            },
        );
    }
    if kind != ModelKind::Logical && tree.index_folder_placement.beside_tables() {
        indexes::folder(ui, tree, model, &kind, &schema.tables, None);
    }
    let capabilities = dbms
        .map(|dbms| tree.registry.get(dbms).capabilities())
        .unwrap_or_default();
    if kind != ModelKind::Logical && capabilities.detailed_metadata {
        checks::folder(ui, tree, model, &kind, &schema.tables, None);
        defaults::folder(ui, tree, model, &kind, &schema.tables, None);
        foreign_keys::folder(ui, tree, model, &kind, &schema.tables, None);
        keys::folder(ui, tree, model, &kind, &schema.tables, None);
        if capabilities.sequences {
            sequences::folder(ui, tree, model, &kind, schema);
        }
        if capabilities.routines {
            functions::folder(ui, tree, model, &kind, schema);
            procedures::folder(ui, tree, model, &kind, schema);
        }
        if capabilities.synonyms {
            synonyms::folder(ui, tree, model, &kind, schema);
        }
        catalog::folders(ui, tree, model, &kind, schema);
    }
    if kind != ModelKind::Logical && (capabilities.detailed_metadata || capabilities.table_triggers)
    {
        triggers::folder(ui, tree, model, &kind, &schema.tables, None);
    }
    if kind != ModelKind::Logical && capabilities.routines && !capabilities.detailed_metadata {
        functions::folder(ui, tree, model, &kind, schema);
        procedures::folder(ui, tree, model, &kind, schema);
    }
    if kind != ModelKind::Logical && capabilities.column_defaults && !capabilities.detailed_metadata
    {
        defaults::folder(ui, tree, model, &kind, &schema.tables, None);
    }
    if kind != ModelKind::Logical
        && capabilities.table_constraints
        && !capabilities.detailed_metadata
    {
        checks::folder(ui, tree, model, &kind, &schema.tables, None);
        foreign_keys::folder(ui, tree, model, &kind, &schema.tables, None);
    }
    if kind != ModelKind::Logical && capabilities.key_constraints && !capabilities.detailed_metadata
    {
        keys::folder(ui, tree, model, &kind, &schema.tables, None);
    }
    if kind != ModelKind::Logical && capabilities.relation_grants && !capabilities.detailed_metadata
    {
        catalog::folder(
            ui,
            tree,
            model,
            &kind,
            schema,
            crate::ddl::metadata::CatalogKind::RelationGrant,
        );
    }
    if kind != ModelKind::Logical && capabilities.routine_grants && !capabilities.detailed_metadata
    {
        catalog::folder(
            ui,
            tree,
            model,
            &kind,
            schema,
            crate::ddl::metadata::CatalogKind::ObjectGrant,
        );
    }
    if kind != ModelKind::Logical && capabilities.database_grants && !capabilities.detailed_metadata
    {
        catalog::folder(
            ui,
            tree,
            model,
            &kind,
            schema,
            crate::ddl::metadata::CatalogKind::DatabaseGrant,
        );
    }
    if kind != ModelKind::Logical
        && capabilities.sequences
        && !capabilities.detailed_metadata
        && dbms != Some(Dbms::DuckDb)
    {
        sequences::folder(ui, tree, model, &kind, schema);
    }
    if kind != ModelKind::Logical && dbms == Some(Dbms::DuckDb) && !capabilities.detailed_metadata {
        sequences::folder(ui, tree, model, &kind, schema);
        if !schema.functions.is_empty() {
            functions::folder(ui, tree, model, &kind, schema);
        }
        catalog::folders(ui, tree, model, &kind, schema);
    }
    tree_header(
        ui,
        tree,
        node(SchemaNode::Decomposition),
        "Decomposition",
        Icon::Folder,
        false,
        |_, _| {},
        |ui, tree| {
            let graph = super::graph_cache::GraphCache::get(
                ui.ctx(),
                ui.scope_id().with(("schema_graph", model, &kind)),
                &schema.tables,
                &schema.relationships,
            );
            let (islands, disconnected) = (&graph.islands, &graph.disconnected);
            for (index, members) in islands.iter().enumerate() {
                let title = format!("{} ({})", schema.island_name(members, index), members.len());
                tree_header(
                    ui,
                    tree,
                    node(SchemaNode::Island(members.clone())),
                    &title,
                    Icon::Island,
                    false,
                    |_, _| {},
                    |ui, tree| {
                        let (cycles, non_cyclic) = graph.cycles[members].as_ref();
                        tree_header(
                            ui,
                            tree,
                            node(SchemaNode::Cycles(members.clone())),
                            &format!("Cycle groups ({})", cycles.len()),
                            Icon::Folder,
                            true,
                            |_, _| {},
                            |ui, tree| {
                                for (i, group) in cycles.iter().enumerate() {
                                    let mut group_key = group.clone();
                                    group_key.sort_unstable();
                                    tree_header(
                                        ui,
                                        tree,
                                        node(SchemaNode::Cycle(members.clone(), group_key.clone())),
                                        &format!("Cycle group {} ({})", i + 1, group.len()),
                                        Icon::Cycle,
                                        false,
                                        |_, _| {},
                                        |ui, tree| {
                                            table_rows(
                                                ui,
                                                tree,
                                                model,
                                                &kind,
                                                schema
                                                    .tables
                                                    .iter()
                                                    .filter(|t| group.contains(&t.id))
                                                    .collect(),
                                                diagram,
                                                TableLocation::Cycle(
                                                    members.clone(),
                                                    group_key.clone(),
                                                ),
                                                dbms,
                                            );
                                        },
                                    );
                                }
                            },
                        );
                        tree_header(
                            ui,
                            tree,
                            node(SchemaNode::NonCyclic(members.clone())),
                            &format!("Non-cyclic tables ({})", non_cyclic.len()),
                            Icon::Folder,
                            true,
                            |_, _| {},
                            |ui, tree| {
                                table_rows(
                                    ui,
                                    tree,
                                    model,
                                    &kind,
                                    schema
                                        .tables
                                        .iter()
                                        .filter(|t| non_cyclic.contains(&t.id))
                                        .collect(),
                                    diagram,
                                    TableLocation::NonCyclic(members.clone()),
                                    dbms,
                                );
                            },
                        );
                    },
                );
            }
            tree_header(
                ui,
                tree,
                node(SchemaNode::Disconnected),
                &format!("Disconnected tables ({})", disconnected.len()),
                Icon::Folder,
                false,
                |_, _| {},
                |ui, tree| {
                    table_rows(
                        ui,
                        tree,
                        model,
                        &kind,
                        schema
                            .tables
                            .iter()
                            .filter(|t| disconnected.contains(&t.id))
                            .collect(),
                        diagram,
                        TableLocation::Disconnected,
                        dbms,
                    );
                },
            );
        },
    );
}

pub fn table_rows(
    ui: &mut egui::Ui,
    tree: &mut TreeState<'_>,
    model: usize,
    kind: &ModelKind,
    mut tables: Vec<&Table>,
    diagram: &[Table],
    location: TableLocation,
    dbms: Option<Dbms>,
) {
    tables.sort_by_key(|table| {
        (
            table.schema_name.as_deref().unwrap_or("").to_lowercase(),
            table.name.to_lowercase(),
        )
    });
    for table in tables {
        let node = Node::Schema(
            model,
            kind.clone(),
            SchemaNode::Table(location.clone(), table.id),
        );
        let validation = dbms.map(|dbms| {
            super::table_type_cache::TableTypeCache::get(
                ui.ctx(),
                ui.scope_id().with(("table_types", model, kind, table.id)),
                &table.columns,
                tree.registry.get(dbms),
            )
        });
        let errors: Vec<_> = validation
            .iter()
            .flat_map(|cache| {
                cache
                    .errors
                    .iter()
                    .zip(&table.columns)
                    .filter_map(|(error, column)| {
                        error
                            .as_ref()
                            .map(|error| format!("{}: {error}", column.name))
                    })
            })
            .collect();
        let icon = if errors.is_empty() {
            icon_color(table, diagram)
        } else {
            [235, 90, 90]
        };
        let error_tooltip = (!errors.is_empty()).then(|| errors.join("\n"));
        let title = if errors.is_empty() {
            table.qualified_name()
        } else {
            format!("{} (invalid type)", table.qualified_name())
        };
        let capabilities = dbms
            .map(|dbms| tree.registry.get(dbms).capabilities())
            .unwrap_or_default();
        let detailed = capabilities.detailed_metadata;
        let table_triggers = detailed || capabilities.table_triggers;
        let column_defaults = detailed || capabilities.column_defaults;
        let table_constraints = detailed || capabilities.table_constraints;
        let key_constraints = detailed || capabilities.key_constraints;
        if *kind != ModelKind::Logical
            && (tree.index_folder_placement.under_tables()
                || detailed
                || table_triggers
                || column_defaults
                || table_constraints
                || key_constraints)
        {
            tree_header_with_status(
                ui,
                tree,
                node,
                &title,
                Icon::Table(icon),
                false,
                |ui, tree| table_script_menu(ui, tree, model, kind, table.id),
                |ui, tree| {
                    if !errors.is_empty() {
                        ui.colored_label(ui.visuals().error_fg_color, errors.join("\n"));
                    }
                    if tree.index_folder_placement.under_tables() {
                        indexes::folder(
                            ui,
                            tree,
                            model,
                            kind,
                            std::slice::from_ref(table),
                            Some(table.id),
                        );
                    }
                    if table_constraints {
                        checks::folder(
                            ui,
                            tree,
                            model,
                            kind,
                            std::slice::from_ref(table),
                            Some(table.id),
                        );
                        foreign_keys::folder(
                            ui,
                            tree,
                            model,
                            kind,
                            std::slice::from_ref(table),
                            Some(table.id),
                        );
                    }
                    if key_constraints {
                        keys::folder(
                            ui,
                            tree,
                            model,
                            kind,
                            std::slice::from_ref(table),
                            Some(table.id),
                        );
                    }
                    if table_triggers {
                        triggers::folder(
                            ui,
                            tree,
                            model,
                            kind,
                            std::slice::from_ref(table),
                            Some(table.id),
                        );
                    }
                    if column_defaults {
                        defaults::folder(
                            ui,
                            tree,
                            model,
                            kind,
                            std::slice::from_ref(table),
                            Some(table.id),
                        );
                    }
                },
                error_tooltip.as_deref(),
            );
        } else {
            let response = node_row_with_status(
                ui,
                tree,
                &node,
                &title,
                Icon::Table(icon),
                error_tooltip.as_deref(),
            );
            response.context_menu(|ui| table_script_menu(ui, tree, model, kind, table.id));
        }
    }
}

fn table_script_menu(
    ui: &mut egui::Ui,
    tree: &mut TreeState<'_>,
    model: usize,
    kind: &ModelKind,
    id: u64,
) {
    if *kind != ModelKind::Logical && ui.button("Script table").clicked() {
        tree.script_object = Some((model, kind.clone(), ObjectScript::Table(id)));
        ui.close();
    }
}

impl Editor {
    fn create_duckdb_from_model(
        &mut self,
        model: usize,
        physical: usize,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        if self.explorer.duckdb_creation.is_some() {
            return Err("A DuckDB model round trip is already running.".into());
        }
        if self.physical_editors.contains_key(&(model, physical)) {
            self.ensure_physical(model, physical);
            self.sync_physical(model, physical, false);
        }
        let physical_model = self
            .diagram
            .models
            .get(model)
            .and_then(|model| model.physical_models.get(physical))
            .ok_or("The physical model no longer exists.")?;
        if physical_model.dbms != Some(Dbms::DuckDb) {
            return Err("Choose a DuckDB physical model.".into());
        }
        let path = rfd::FileDialog::new()
            .add_filter("DuckDB database", &["duckdb"])
            .set_file_name("model.duckdb")
            .save_file();
        let Some(mut path) = path else {
            return Ok(());
        };
        if path.extension().is_none() {
            path.set_extension("duckdb");
        }
        let schema = physical_model.schema.clone();
        let quoting = self.identifier_quoting;
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        let worker_path = path.clone();
        std::thread::Builder::new()
            .name("create-duckdb-round-trip".into())
            .spawn(move || {
                let result = crate::dbms::duckdb::round_trip::create_and_verify(
                    &worker_path,
                    &schema,
                    quoting,
                );
                let _ = sender.send(result);
                ctx.request_repaint();
            })
            .map_err(|error| format!("Could not start DuckDB round trip: {error}"))?;
        self.explorer.duckdb_creation = Some(DuckDbCreationWorker { path, receiver });
        Ok(())
    }

    pub fn select_row_count(&mut self, node: &Node) {
        let key = match node {
            Node::Schema(model, kind @ ModelKind::Actual(source), SchemaNode::Table(_, id)) => self
                .explorer_schema(*model, kind)
                .and_then(|schema| schema.tables.iter().find(|table| table.id == *id))
                .map(|table| RowCountKey {
                    node: node.clone(),
                    source: source.clone(),
                    schema: table.schema_name.clone(),
                    table: table.name.clone(),
                }),
            _ => None,
        };
        self.explorer.row_count.selected = key;
        self.explorer.row_count.result = None;
    }

    pub fn poll_row_count(&mut self, ctx: &egui::Context) {
        if let Some(worker) = &self.explorer.row_count.worker {
            let result = match worker.receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Row count worker stopped unexpectedly.".into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                let worker = self
                    .explorer
                    .row_count
                    .worker
                    .take()
                    .expect("active row count worker");
                if self.explorer.row_count.selected.as_ref() == Some(&worker.key) {
                    self.explorer.row_count.result = Some(result);
                }
            }
        }
        if self.explorer.row_count.worker.is_some() || self.explorer.row_count.result.is_some() {
            return;
        }
        let Some(key) = self.explorer.row_count.selected.clone() else {
            return;
        };
        if self.explorer.selection.as_ref() != Some(&key.node) {
            self.explorer.row_count.selected = None;
            return;
        }
        let backend = self.source_connection(&key.source).and_then(|profile| {
            self.registry
                .get(key.source.dbms())
                .row_count_backend(&key.source, profile)
                .ok_or_else(|| {
                    format!("{} databases cannot be queried.", key.source.dbms().label())
                })
        });
        let mut backend = match backend {
            Ok(backend) => backend,
            Err(error) => {
                self.explorer.row_count.result = Some(Err(error));
                return;
            }
        };
        let registry = self.registry.clone();
        let worker_key = key.clone();
        let ctx = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = crate::dbms::query::count_table_rows(
                backend.as_mut(),
                registry.get(key.source.dbms()),
                key.schema.as_deref(),
                &key.table,
            );
            let _ = sender.send(result);
            ctx.request_repaint();
        });
        self.explorer.row_count.worker = Some(RowCountWorker {
            key: worker_key,
            receiver,
        });
    }

    pub fn request_close_model(&mut self, index: usize) -> Result<(), String> {
        if index >= self.diagram.models.len() {
            return Err("The model no longer exists.".into());
        }
        if self.explorer.worker.is_some()
            || self.explorer.table_script.is_some()
            || self.explorer.key_script.is_some()
            || self.explorer.creation_recovery.is_some()
            || self.explorer.has_pending_dialog()
            || self.pending_delete.is_some()
        {
            return Err("Finish the current model operation before closing a model.".into());
        }
        self.sync_all_physical_routes();
        if self.path.is_none()
            || !super::history::same_diagram_content(&self.diagram, &self.saved_diagram)
        {
            self.explorer.close_model_confirmation = Some(index);
        } else {
            self.close_model(index)?;
        }
        Ok(())
    }

    pub fn close_model(&mut self, index: usize) -> Result<(), String> {
        if index >= self.diagram.models.len() {
            return Err("The model no longer exists.".into());
        }
        self.record_history(None);
        self.diagram.models.remove(index);
        self.diagram.design_model = self.diagram.design_model.and_then(|design| {
            if design == index { None } else if design > index { Some(design - 1) } else { Some(design) }
        });
        let shift = |model: usize| {
            if model == index {
                None
            } else if model > index {
                Some(model - 1)
            } else {
                Some(model)
            }
        };
        self.physical_editors = std::mem::take(&mut self.physical_editors)
            .into_iter()
            .filter_map(|((model, physical), editor)| {
                shift(model).map(|model| ((model, physical), editor))
            })
            .collect();
        self.physical_columnar_editors = std::mem::take(&mut self.physical_columnar_editors)
            .into_iter()
            .filter_map(|((model, physical), editor)| {
                shift(model).map(|model| ((model, physical), editor))
            })
            .collect();
        let remap_tab = |tab| match tab {
            DesignTab::Physical(model, physical) => {
                shift(model).map(|model| DesignTab::Physical(model, physical))
            }
            DesignTab::PhysicalColumnar(model, physical) => {
                shift(model).map(|model| DesignTab::PhysicalColumnar(model, physical))
            }
            other => Some(other),
        };
        let active = remap_tab(self.active_tab);
        self.pinned_tabs = self
            .pinned_tabs
            .iter()
            .filter_map(|tab| remap_tab(*tab))
            .collect();
        if let Some(tab) = active {
            self.active_tab = tab;
        } else {
            self.select_open_tab();
        }
        for tab in &mut self.queries.tabs {
            tab.model = tab.model.and_then(shift);
        }
        for view in self.view_diagrams.values_mut() {
            if let Some(target) = &mut view.target {
                if let Some(model) = shift(target.model) {
                    target.model = model;
                } else {
                    view.target = None;
                    view.target_definition = None;
                }
            }
        }
        self.clear_explorer_selection();
        self.explorer.rename = None;
        self.explorer.live.clear();
        self.explorer.refresh_errors.clear();
        self.explorer.pending_refresh.clear();
        self.explorer.remembered_connections.clear();
        self.explorer.model_refresh_requested = None;
        self.explorer.close_model_confirmation = None;
        self.record_history(None);
        Ok(())
    }

    pub fn request_remove_physical_model(
        &mut self,
        model_index: usize,
        physical_index: usize,
    ) -> Result<(), String> {
        let Some(model) = self.diagram.models.get(model_index) else {
            return Err("The model no longer exists.".into());
        };
        let Some(_) = model.physical_models.get(physical_index) else {
            return Err("The physical model no longer exists.".into());
        };
        let child_has_pending_delete = self
            .physical_editors
            .get(&(model_index, physical_index))
            .is_some_and(|child| child.pending_delete.is_some())
            || self
                .physical_columnar_editors
                .get(&(model_index, physical_index))
                .is_some_and(|child| child.pending_delete.is_some());
        if self.explorer.worker.is_some()
            || self.explorer.table_script.is_some()
            || self.explorer.key_script.is_some()
            || self.explorer.creation_recovery.is_some()
            || self.explorer.has_pending_dialog()
            || self.pending_delete.is_some()
            || child_has_pending_delete
        {
            return Err("Finish the current model operation before removing a physical model.".into());
        }
        let columnar_editors: Vec<_> = self
            .physical_columnar_editors
            .keys()
            .filter(|(model, _)| *model == model_index)
            .copied()
            .collect();
        for (model, physical) in columnar_editors {
            self.sync_physical_columnar(model, physical);
        }
        self.sync_all_physical_routes();
        self.remove_physical_model(model_index, physical_index)
    }

    pub fn remove_physical_model(
        &mut self,
        model_index: usize,
        physical_index: usize,
    ) -> Result<(), String> {
        let physical = self
            .diagram
            .models
            .get(model_index)
            .and_then(|model| model.physical_models.get(physical_index))
            .ok_or("The physical model no longer exists.")?;
        let removed_sources: HashSet<_> = physical
            .actuals
            .iter()
            .map(|actual| actual.source.clone())
            .collect();
        self.record_history(None);
        self.diagram.models[model_index]
            .physical_models
            .remove(physical_index);

        let remap_physical = |entry_model, entry_physical| {
            if entry_model != model_index {
                Some((entry_model, entry_physical))
            } else if entry_physical == physical_index {
                None
            } else {
                Some((
                    entry_model,
                    if entry_physical > physical_index {
                        entry_physical - 1
                    } else {
                        entry_physical
                    },
                ))
            }
        };
        self.physical_editors = std::mem::take(&mut self.physical_editors)
            .into_iter()
            .filter_map(|((model, physical), editor)| {
                remap_physical(model, physical).map(|key| (key, editor))
            })
            .collect();
        self.physical_columnar_editors =
            std::mem::take(&mut self.physical_columnar_editors)
                .into_iter()
                .filter_map(|((model, physical), editor)| {
                    remap_physical(model, physical).map(|key| (key, editor))
                })
                .collect();

        let remap_tab = |tab| match tab {
            DesignTab::Physical(model, physical) => remap_physical(model, physical)
                .map(|(model, physical)| DesignTab::Physical(model, physical)),
            DesignTab::PhysicalColumnar(model, physical) => {
                remap_physical(model, physical).map(|(model, physical)| {
                    DesignTab::PhysicalColumnar(model, physical)
                })
            }
            other => Some(other),
        };
        let active = remap_tab(self.active_tab);
        self.pinned_tabs = self
            .pinned_tabs
            .iter()
            .filter_map(|tab| remap_tab(*tab))
            .collect();
        if let Some(tab) = active {
            self.active_tab = tab;
        } else {
            self.select_open_tab();
        }
        self.prune_pinned_tabs();

        for tab in &mut self.queries.tabs {
            if tab.model == Some(model_index)
                && tab
                    .source
                    .as_ref()
                    .is_some_and(|source| removed_sources.contains(source))
            {
                tab.model = None;
            }
        }
        for view in self.view_diagrams.values_mut() {
            let remove_target = view.target.as_mut().is_some_and(|target| {
                if target.model != model_index {
                    return false;
                }
                match &mut target.kind {
                    ModelKind::Physical(index) if *index == physical_index => true,
                    ModelKind::Physical(index) if *index > physical_index => {
                        *index -= 1;
                        false
                    }
                    ModelKind::Actual(source) => removed_sources.contains(source),
                    _ => false,
                }
            });
            if remove_target {
                view.target = None;
                view.target_definition = None;
            }
        }

        let source_was_removed = |entry_model, source: &DatabaseSource| {
            entry_model == model_index && removed_sources.contains(source)
        };
        self.explorer
            .live
            .retain(|(model, source), _| !source_was_removed(*model, source));
        self.explorer
            .refresh_errors
            .retain(|(model, source), _| !source_was_removed(*model, source));
        self.explorer
            .pending_refresh
            .retain(|(model, source)| !source_was_removed(*model, source));
        self.explorer
            .remembered_connections
            .retain(|(model, source)| !source_was_removed(*model, source));
        if self
            .explorer
            .model_refresh_requested
            .as_ref()
            .is_some_and(|key| source_was_removed(key.0, &key.1))
        {
            self.explorer.model_refresh_requested = None;
        }
        if self
            .explorer
            .model_refresh_result
            .as_ref()
            .is_some_and(|(key, _, _, _)| source_was_removed(key.0, &key.1))
        {
            self.explorer.model_refresh_result = None;
        }
        if self
            .explorer
            .worker_key
            .as_ref()
            .is_some_and(|key| source_was_removed(key.0, &key.1))
        {
            self.explorer.worker_key = None;
        }
        self.clear_explorer_selection();
        self.explorer.row_count = RowCountState::default();
        self.explorer.rename = None;
        self.record_history(None);
        Ok(())
    }

    fn show_close_model_confirmation(&mut self, ctx: &egui::Context) {
        let Some(index) = self.explorer.close_model_confirmation else {
            return;
        };
        let name = self
            .diagram
            .models
            .get(index)
            .map(|model| model.name.as_str())
            .unwrap_or("model");
        let response = egui::Modal::new(egui::Id::unique("close_model_confirmation")).show(ctx, |ui| {
            ui.heading(format!("Close {name}?"));
            ui.label("The diagram has unsaved changes. Closing removes this model from the current diagram; save the diagram to make that removal permanent.");
            ui.horizontal(|ui| (ui.button("Close model").clicked(), ui.button("Cancel").clicked())).inner
        });
        if response.inner.0 {
            if let Err(error) = self.close_model(index) {
                self.error = Some(error);
            }
        } else if response.inner.1 || response.should_close() {
            self.explorer.close_model_confirmation = None;
        }
    }

    pub fn script_object(
        &mut self,
        model: usize,
        kind: ModelKind,
        object: ObjectScript,
    ) -> Result<(), String> {
        if let ModelKind::Physical(index) = &kind {
            self.sync_physical(model, *index, false);
        }
        let model_ref = self
            .diagram
            .models
            .get(model)
            .ok_or("The model no longer exists.")?;
        let (dbms, source) = match &kind {
            ModelKind::Physical(index) => (
                model_ref
                    .physical_models
                    .get(*index)
                    .ok_or("The physical model no longer exists.")?
                    .dbms
                    .ok_or("The physical model has no DBMS.")?,
                None,
            ),
            ModelKind::Actual(source) => {
                if !model_ref.has_source(source) {
                    return Err("The actual database is no longer attached.".into());
                }
                (source.dbms(), self.query_source(source))
            }
            ModelKind::Logical => {
                return Err("Choose a physical or actual object to script.".into());
            }
        };
        let schema = self
            .explorer_schema(model, &kind)
            .ok_or("The schema is not loaded. Refresh the actual database before scripting.")?
            .clone();
        if let ModelKind::Actual(actual) = &kind {
            if matches!(
                object,
                ObjectScript::Key(..)
                    | ObjectScript::Keys(..)
                    | ObjectScript::Trigger(..)
                    | ObjectScript::Triggers(..)
                    | ObjectScript::Sequence(..)
                    | ObjectScript::Sequences
                    | ObjectScript::Synonym(..)
                    | ObjectScript::Synonyms
                    | ObjectScript::Catalog(..)
                    | ObjectScript::Procedure(..)
                    | ObjectScript::Procedures
                    | ObjectScript::Function(..)
                    | ObjectScript::Functions
            ) {
                if self.explorer.key_script.is_some() {
                    return Err("Actual objects are already being scripted.".into());
                }
                let duckdb_object = dbms == Dbms::DuckDb
                    && matches!(
                        object,
                        ObjectScript::Sequence(..)
                            | ObjectScript::Sequences
                            | ObjectScript::Function(..)
                            | ObjectScript::Functions
                            | ObjectScript::Catalog(
                                crate::ddl::metadata::CatalogKind::Schema
                                    | crate::ddl::metadata::CatalogKind::EnumType
                                    | crate::ddl::metadata::CatalogKind::DataType,
                                _
                            )
                    );
                let capabilities = self.registry.get(dbms).capabilities();
                let table_trigger = capabilities.table_triggers
                    && matches!(
                        object,
                        ObjectScript::Trigger(..) | ObjectScript::Triggers(..)
                    );
                let routine = capabilities.routines
                    && matches!(
                        object,
                        ObjectScript::Procedure(_)
                            | ObjectScript::Procedures
                            | ObjectScript::Function(_)
                            | ObjectScript::Functions
                    );
                let sequence = capabilities.sequences
                    && matches!(object, ObjectScript::Sequence(_) | ObjectScript::Sequences);
                let key = capabilities.key_constraints
                    && matches!(object, ObjectScript::Key(..) | ObjectScript::Keys(_));
                let relation_grant = capabilities.relation_grants
                    && matches!(
                        object,
                        ObjectScript::Catalog(crate::ddl::metadata::CatalogKind::RelationGrant, _)
                    );
                let routine_grant = capabilities.routine_grants
                    && matches!(
                        object,
                        ObjectScript::Catalog(crate::ddl::metadata::CatalogKind::ObjectGrant, _)
                    );
                let database_grant = capabilities.database_grants
                    && matches!(
                        object,
                        ObjectScript::Catalog(crate::ddl::metadata::CatalogKind::DatabaseGrant, _)
                    );
                if !capabilities.detailed_metadata
                    && !duckdb_object
                    && !table_trigger
                    && !routine
                    && !sequence
                    && !key
                    && !relation_grant
                    && !routine_grant
                    && !database_grant
                {
                    return Err(format!(
                        "This object type cannot be scripted for {}.",
                        dbms.label()
                    ));
                }
                let trigger = matches!(
                    object,
                    ObjectScript::Trigger(..) | ObjectScript::Triggers(..)
                );
                let sequence =
                    matches!(object, ObjectScript::Sequence(..) | ObjectScript::Sequences);
                let synonym = matches!(object, ObjectScript::Synonym(..) | ObjectScript::Synonyms);
                let procedure = matches!(
                    object,
                    ObjectScript::Procedure(..) | ObjectScript::Procedures
                );
                let function =
                    matches!(object, ObjectScript::Function(..) | ObjectScript::Functions);
                let catalog = match &object {
                    ObjectScript::Catalog(kind, _) => Some(*kind),
                    _ => None,
                };
                let (table_id, name) = match &object {
                    ObjectScript::Key(id, name) | ObjectScript::Trigger(id, name) => {
                        (Some(*id), Some(name.clone()))
                    }
                    ObjectScript::Keys(id) | ObjectScript::Triggers(id) => (*id, None),
                    ObjectScript::Sequence(name)
                    | ObjectScript::Synonym(name)
                    | ObjectScript::Procedure(name)
                    | ObjectScript::Function(name) => (None, Some(name.clone())),
                    ObjectScript::Sequences
                    | ObjectScript::Synonyms
                    | ObjectScript::Procedures
                    | ObjectScript::Functions => (None, None),
                    ObjectScript::Catalog(_, name) => (None, name.clone()),
                    _ => unreachable!(),
                };
                let table = table_id
                    .map(|id| {
                        schema
                            .tables
                            .iter()
                            .find(|table| table.id == id)
                            .map(|table| table.identity())
                            .ok_or("The table no longer exists.")
                    })
                    .transpose()?;
                let profile = self.source_connection(actual)?;
                let source = actual.clone();
                let quoting = self.identifier_quoting;
                let title = name.clone().unwrap_or_else(|| {
                    if let Some(kind) = catalog {
                        kind.folder().into()
                    } else if function {
                        "Functions".into()
                    } else if procedure {
                        "Stored procedures".into()
                    } else if sequence {
                        "Sequences".into()
                    } else if synonym {
                        "Synonyms".into()
                    } else if trigger {
                        "Triggers".into()
                    } else {
                        "Key constraints".into()
                    }
                });
                let registry = self.registry.clone();
                let source_for_import = actual.clone();
                let (sender, receiver) = mpsc::channel();
                std::thread::Builder::new()
                    .name("script-actual-objects".into())
                    .spawn(move || {
                        let result = registry
                            .read_source(&source_for_import, profile.as_ref())
                            .and_then(|preview| {
                                preview.require_complete()?;
                                physical_schema(&preview)
                            })
                            .and_then(|schema| {
                                let object = if let Some(kind) = catalog {
                                    ObjectScript::Catalog(kind, name)
                                } else if function {
                                    name.map_or(ObjectScript::Functions, ObjectScript::Function)
                                } else if procedure {
                                    name.map_or(ObjectScript::Procedures, ObjectScript::Procedure)
                                } else if sequence {
                                    name.map_or(ObjectScript::Sequences, ObjectScript::Sequence)
                                } else if synonym {
                                    name.map_or(ObjectScript::Synonyms, ObjectScript::Synonym)
                                } else if trigger {
                                    triggers::actual_object(
                                        &schema,
                                        table.as_ref(),
                                        name.as_deref(),
                                    )?
                                } else {
                                    keys::actual_object(&schema, table.as_ref(), name.as_deref())?
                                };
                                let text = crate::ddl::object_script::generate(
                                    &schema,
                                    registry.get(dbms),
                                    &object,
                                    quoting,
                                )?;
                                Ok((schema, text))
                            });
                        let _ = sender.send(result);
                    })
                    .map_err(|error| format!("Could not start actual object scripting: {error}"))?;
                self.explorer.key_script = Some(keys::ScriptWorker {
                    model,
                    source,
                    title,
                    receiver,
                });
                return Ok(());
            }
        }
        let title = match &object {
            ObjectScript::Table(id) => format!(
                "{}: table",
                schema
                    .tables
                    .iter()
                    .find(|table| table.id == *id)
                    .ok_or("The table no longer exists.")?
                    .name
            ),
            ObjectScript::Index(_, Some(name)) => format!("{name}: index"),
            ObjectScript::Index(_, None) => "Full-text index".into(),
            ObjectScript::Indexes(_) => "Indexes".into(),
            ObjectScript::Views => "Views".into(),
            ObjectScript::Check(_, name) => format!("{name}: check constraint"),
            ObjectScript::Checks(_) => "Check constraints".into(),
            ObjectScript::Default(_, name) => format!("{name}: default constraint"),
            ObjectScript::Defaults(_) => "Default constraints".into(),
            ObjectScript::ForeignKey(_, name) => format!("{name}: foreign key"),
            ObjectScript::ForeignKeys(_) => "Foreign keys".into(),
            ObjectScript::Key(_, name) => format!("{name}: key constraint"),
            ObjectScript::Keys(_) => "Key constraints".into(),
            ObjectScript::Trigger(_, name) => format!("{name}: trigger"),
            ObjectScript::Triggers(_) => "Triggers".into(),
            ObjectScript::Sequence(name) => format!("{name}: sequence"),
            ObjectScript::Sequences => "Sequences".into(),
            ObjectScript::Synonym(name) => format!("{name}: synonym"),
            ObjectScript::Synonyms => "Synonyms".into(),
            ObjectScript::Catalog(kind, Some(name)) => format!("{name}: {}", kind.singular()),
            ObjectScript::Catalog(kind, None) => kind.folder().into(),
            ObjectScript::Procedure(name) => format!("{name}: stored procedure"),
            ObjectScript::Procedures => "Stored procedures".into(),
            ObjectScript::Function(name) => format!("{name}: function"),
            ObjectScript::Functions => "Functions".into(),
        };
        let mut text = crate::ddl::object_script::generate(
            &schema,
            self.registry.get(dbms),
            &object,
            self.identifier_quoting,
        )?;
        let origin = if matches!(kind, ModelKind::Actual(_)) {
            text = format!(
                "-- Last-refreshed actual database snapshot; refresh the database to obtain newer metadata.\n{text}"
            );
            "actual snapshot"
        } else {
            "physical model"
        };
        let id = self.queries.open_creation_text(
            model,
            format!("{title} ({origin})"),
            text,
            dbms,
            source,
            schema,
        );
        self.active_tab = DesignTab::Query(id);
        Ok(())
    }

    pub fn open_view_diagram(
        &mut self,
        model: usize,
        kind: ModelKind,
        name: &str,
    ) -> Result<(), String> {
        self.open_view_diagram_identity(
            model,
            kind,
            &crate::diagram::models::ViewIdentity {
                schema_name: None,
                name: name.into(),
            },
        )
    }

    pub fn open_view_diagram_identity(
        &mut self,
        model: usize,
        kind: ModelKind,
        identity: &crate::diagram::models::ViewIdentity,
    ) -> Result<(), String> {
        if let ModelKind::Physical(index) = &kind {
            self.sync_physical(model, *index, false);
        }
        let schema = self.explorer_schema(model, &kind)
            .ok_or("The view collection is no longer available. Refresh the actual database if necessary.")?.clone();
        let selected = super::view_diagram::find_view(&schema, identity)?;
        let name = selected.qualified_name();
        let model_ref = &self.diagram.models[model];
        let physical = match &kind {
            ModelKind::Physical(index) => model_ref.physical_models.get(*index),
            ModelKind::Logical => model_ref.physical_models.iter().find(|physical| {
                schema
                    .views
                    .iter()
                    .find(|view| view.identity() == *identity)
                    .is_some_and(|view| physical.schema.views.contains(view))
            }),
            ModelKind::Actual(_) => None,
        };
        let source = match &kind {
            ModelKind::Actual(source) => Some(source),
            _ => physical.and_then(|physical| match physical.actuals.as_slice() {
                [actual] => Some(&actual.source),
                _ => None,
            }),
        };
        let dbms = source
            .map(DatabaseSource::dbms)
            .or_else(|| physical.and_then(|physical| physical.dbms))
            .ok_or("The view has no associated physical DBMS.")?;
        // Only databases whose queries can reference sibling databases need the name.
        let database = source
            .filter(|source| {
                self.registry
                    .get(source.dbms())
                    .capabilities()
                    .cross_database_queries
            })
            .and_then(DatabaseSource::database_name);
        let title = format!("{}: {name}", model_ref.name);
        let database = database.map(str::to_owned);
        let target = match &kind {
            ModelKind::Logical => Some(super::view_diagram::ViewTarget {
                model,
                kind: ModelKind::Logical,
                source: None,
            }),
            ModelKind::Physical(index) => Some(super::view_diagram::ViewTarget {
                model,
                kind: ModelKind::Physical(*index),
                source: None,
            }),
            ModelKind::Actual(source) => {
                let indices: Vec<_> = model_ref
                    .physical_models
                    .iter()
                    .enumerate()
                    .filter(|(_, physical)| {
                        physical
                            .actuals
                            .iter()
                            .any(|actual| &actual.source == source)
                    })
                    .map(|(index, _)| index)
                    .collect();
                match indices.as_slice() {
                    [index] => Some(super::view_diagram::ViewTarget {
                        model,
                        kind: ModelKind::Physical(*index),
                        source: Some(source.clone()),
                    }),
                    _ => None,
                }
            }
        };
        let target_definition = target
            .as_ref()
            .and_then(|target| match &target.kind {
                ModelKind::Logical => Some(&model_ref.logical),
                ModelKind::Physical(index) => model_ref
                    .physical_models
                    .get(*index)
                    .map(|physical| &physical.schema),
                ModelKind::Actual(_) => None,
            })
            .and_then(|schema| {
                schema
                    .views
                    .iter()
                    .find(|view| view.identity() == *identity)
                    .map(|view| view.definition.clone())
            });
        self.open_view_subset_identity(
            &schema,
            identity,
            dbms,
            database.as_deref(),
            title,
            kind != ModelKind::Logical,
        )?;
        let DesignTab::ViewDiagram(id) = self.active_tab else {
            unreachable!()
        };
        let view = self
            .view_diagrams
            .get_mut(&id)
            .expect("opened view designer");
        view.target = target;
        view.target_definition = target_definition;
        Ok(())
    }

    pub fn open_view_definition(
        &mut self,
        model: usize,
        kind: ModelKind,
        name: &str,
    ) -> Result<(), String> {
        self.open_view_definition_identity(
            model,
            kind,
            &crate::diagram::models::ViewIdentity {
                schema_name: None,
                name: name.into(),
            },
        )
    }

    pub fn open_view_definition_identity(
        &mut self,
        model: usize,
        kind: ModelKind,
        identity: &crate::diagram::models::ViewIdentity,
    ) -> Result<(), String> {
        if let ModelKind::Physical(index) = &kind {
            self.sync_physical(model, *index, false);
        }
        let schema = self.explorer_schema(model, &kind).ok_or("The view collection is no longer available. Refresh the actual database if necessary.")?.clone();
        let view = super::view_diagram::find_view(&schema, identity)?;
        let name = view.qualified_name();
        let definition = view.definition.clone();
        let (dbms, source) = match &kind {
            ModelKind::Physical(index) => {
                let physical = &self.diagram.models[model].physical_models[*index];
                (
                    physical.dbms.ok_or("The physical model has no DBMS.")?,
                    None,
                )
            }
            ModelKind::Actual(source) => (source.dbms(), self.query_source(source)),
            ModelKind::Logical => {
                let dbms = self.diagram.models[model]
                    .physical_models
                    .iter()
                    .find(|physical| {
                        physical
                            .schema
                            .views
                            .iter()
                            .any(|view| view.identity() == *identity)
                    })
                    .and_then(|physical| physical.dbms)
                    .ok_or("The logical view has no associated physical DBMS.")?;
                (dbms, None)
            }
        };
        let hint = self
            .registry
            .get(dbms)
            .definition_access_hint()
            .map(|hint| format!(" {hint}"))
            .unwrap_or_default();
        let mut definition = definition.ok_or_else(|| {
            format!("The definition of view '{name}' is encrypted or inaccessible.{hint}")
        })?;
        if matches!(kind, ModelKind::Actual(_)) {
            definition = format!(
                "-- Last-refreshed actual database snapshot; refresh the database to obtain newer metadata.\n{definition}"
            );
        }
        let id = self.queries.open_creation_text(
            model,
            format!("{name}: view definition"),
            definition,
            dbms,
            source,
            schema,
        );
        self.active_tab = DesignTab::Query(id);
        Ok(())
    }

    /// DBMS whose rules apply to an explorer schema; logical models use their
    /// first physical model's DBMS.
    pub fn explorer_dbms(&self, model: usize, kind: &ModelKind) -> crate::diagram::models::Dbms {
        let physical = &self.diagram.models[model].physical_models;
        match kind {
            ModelKind::Actual(source) => Some(source.dbms()),
            ModelKind::Physical(index) => physical.get(*index).and_then(|physical| physical.dbms),
            ModelKind::Logical => physical.iter().find_map(|physical| physical.dbms),
        }
        .unwrap_or_default()
    }

    /// The source a query tab may execute against, when its database supports query tabs.
    pub fn query_source(&self, source: &DatabaseSource) -> Option<DatabaseSource> {
        self.registry
            .get(source.dbms())
            .capabilities()
            .query_tabs
            .then(|| source.clone())
    }

    pub fn script_tables(
        &mut self,
        model: usize,
        kind: ModelKind,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        if self.explorer.table_script.is_some() {
            return Err("Tables are already being scripted.".into());
        }
        let (source, dbms) = match &kind {
            ModelKind::Logical => {
                return Err("Choose a physical or actual Tables collection.".into());
            }
            ModelKind::Physical(physical) => {
                if self.physical_editors.contains_key(&(model, *physical)) {
                    self.ensure_physical(model, *physical);
                    self.sync_physical(model, *physical, false);
                }
                let physical = self
                    .diagram
                    .models
                    .get(model)
                    .and_then(|model| model.physical_models.get(*physical))
                    .ok_or("The physical model no longer exists.")?;
                let dbms = physical.dbms.ok_or("The physical model has no DBMS.")?;
                let snapshot = physical.schema.clone();
                let text = crate::ddl::script_tables(
                    &snapshot,
                    self.registry.get(dbms),
                    self.identifier_quoting,
                )?;
                return self.open_table_script(model, kind, snapshot, text);
            }
            ModelKind::Actual(source) => {
                if !self
                    .diagram
                    .models
                    .get(model)
                    .is_some_and(|model| model.has_source(source))
                {
                    return Err("The actual database is no longer attached.".into());
                }
                (source.clone(), source.dbms())
            }
        };
        let profile = self.source_connection(&source)?;
        let quoting = self.identifier_quoting;
        let registry = self.registry.clone();
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = registry
                .read_source(&source, profile.as_ref())
                .and_then(|preview| {
                    preview.require_complete()?;
                    physical_schema(&preview)
                })
                .and_then(|database| {
                    let schema = database;
                    let text = crate::ddl::script_tables(&schema, registry.get(dbms), quoting)?;
                    Ok((schema, text))
                });
            let _ = sender.send(result);
            ctx.request_repaint();
        });
        self.explorer.table_script = Some(TableScriptWorker {
            model,
            kind,
            receiver,
        });
        Ok(())
    }

    pub fn open_table_script(
        &mut self,
        model: usize,
        kind: ModelKind,
        schema: Schema,
        text: String,
    ) -> Result<(), String> {
        let model_ref = self
            .diagram
            .models
            .get(model)
            .ok_or("The model no longer exists.")?;
        let (title, dbms, source) = match kind {
            ModelKind::Actual(source) => {
                if !model_ref.has_source(&source) {
                    return Err("The actual database is no longer attached.".into());
                }
                let dbms = source.dbms();
                let query_source = self.query_source(&source);
                (
                    format!("{}: actual tables", source.default_name()),
                    dbms,
                    query_source,
                )
            }
            ModelKind::Physical(index) => {
                let physical = model_ref
                    .physical_models
                    .get(index)
                    .ok_or("The physical model no longer exists.")?;
                let dbms = physical.dbms.ok_or("The physical model has no DBMS.")?;
                let source = match physical.actuals.as_slice() {
                    [actual] => self.query_source(&actual.source),
                    _ => None,
                };
                (
                    format!("{}: {} physical tables", model_ref.name, dbms.label()),
                    dbms,
                    source,
                )
            }
            ModelKind::Logical => {
                return Err("Logical models cannot be scripted as physical tables.".into());
            }
        };
        let id = self
            .queries
            .open_creation_text(model, title, text, dbms, source, schema);
        self.active_tab = DesignTab::Query(id);
        Ok(())
    }

    pub fn attach_database_source(
        &mut self,
        model_index: usize,
        physical_index: usize,
        source: DatabaseSource,
    ) -> Result<(), String> {
        let model = self
            .diagram
            .models
            .get_mut(model_index)
            .ok_or("The model no longer exists.")?;
        if model.has_source(&source) {
            return Err("This database source is already attached to the model.".into());
        }
        let physical = model
            .physical_models
            .get_mut(physical_index)
            .ok_or("The physical model no longer exists.")?;
        if physical.dbms != Some(source.dbms()) {
            return Err("The database source DBMS must match the physical model.".into());
        }
        physical.actuals.push(ActualDatabase {
            name: source.default_name(),
            source: source.clone(),
        });
        self.explorer.live.remove(&(model_index, source.clone()));
        self.explorer.connect_model = None;
        Ok(())
    }

    pub fn regenerate_physical_model(
        &mut self,
        model_index: usize,
        physical_index: usize,
    ) -> Result<(), String> {
        let model = self
            .diagram
            .models
            .get(model_index)
            .ok_or("The model no longer exists.")?;
        let physical = model
            .physical_models
            .get(physical_index)
            .ok_or("The physical model no longer exists.")?;
        let dbms = physical
            .dbms
            .ok_or("Choose a DBMS before regenerating this physical model.")?;
        let design;
        let logical = if self.diagram.design_model == Some(model_index) {
            design = self.design_model("Logical Model".into());
            &design.logical
        } else {
            &model.logical
        };
        let schema = crate::physical_generation::generate_with_mappings(logical, self.registry.get(dbms), &self.dbms_type_mappings)?;
        schema.validate_native()?;
        self.diagram.models[model_index].physical_models[physical_index].schema = schema;
        self.diagram.models[model_index].physical_models[physical_index]
            .presentation
            .routes = None;
        self.diagram.models[model_index].physical_models[physical_index]
            .presentation
            .next_id = None;
        self.diagram.models[model_index].physical_models[physical_index]
            .presentation
            .columnar_positions
            .clear();
        self.diagram.models[model_index].physical_models[physical_index]
            .presentation.logical_table_sources.clear();
        if self
            .physical_editors
            .remove(&(model_index, physical_index))
            .is_some()
        {
            self.ensure_physical(model_index, physical_index);
        }
        if self
            .physical_columnar_editors
            .remove(&(model_index, physical_index))
            .is_some()
        {
            self.ensure_physical_columnar(model_index, physical_index);
        }
        self.capture_toolbar_edit();
        Ok(())
    }

    pub fn update_logical_from_design(&mut self, model_index: usize) -> Result<(), String> {
        let tables = self.diagram.tables.clone();
        let relationships = self.diagram.relationships.clone();
        let table_ids: HashSet<_> = tables.iter().map(|table| table.id).collect();
        let model = self
            .diagram
            .models
            .get_mut(model_index)
            .ok_or("The model no longer exists.")?;
        let island_names = model
            .logical
            .island_names
            .iter()
            .filter(|name| name.tables.iter().all(|id| table_ids.contains(id)))
            .cloned()
            .collect();
        model.logical = Schema {
            refresh_baseline: model.logical.refresh_baseline.clone(),
            sequences: model.logical.sequences.clone(),
            synonyms: model.logical.synonyms.clone(),
            catalog: model.logical.catalog.clone(),
            functions: model.logical.functions.clone(),
            procedures: model.logical.procedures.clone(),
            views: model.logical.views.clone(),
            tables,
            relationships,
            island_names,
        };
        self.capture_toolbar_edit();
        Ok(())
    }

    fn design_model(&self, name: String) -> crate::diagram::models::ImportedModels {
        crate::diagram::models::ImportedModels {
            name,
            logical: Schema {
                tables: self.diagram.tables.clone(),
                relationships: self.diagram.relationships.clone(),
                procedures: Vec::new(),
                functions: Vec::new(),
                sequences: Vec::new(),
                synonyms: Vec::new(),
                catalog: Default::default(),
                views: Vec::new(),
                refresh_baseline: None,
                island_names: Vec::new(),
            },
            physical_models: Vec::new(),
        }
    }

    pub fn create_physical_models_from_design(
        &mut self,
        databases: &[Dbms],
    ) -> Result<(), String> {
        self.create_physical_models_with_preset(databases, None, true)
    }

    fn create_physical_models_with_preset(
        &mut self,
        databases: &[Dbms],
        preset: Option<crate::storage::TypeMappingPreset>,
        use_size: bool,
    ) -> Result<(), String> {
        if databases.is_empty() {
            return Err("Select at least one database.".into());
        }
        let mut model = self.design_model("Logical Model".into());
        if let Some(index) = self.diagram.design_model {
            let existing = self.diagram.models.get(index)
                .ok_or("The logical model's physical model collection no longer exists.")?;
            model.physical_models = existing.physical_models.clone();
        }
        model.logical.validate()?;
        let preset_mappings = preset.as_ref().map(|preset| preset.mappings(&self.type_mapping_profiles)).transpose()?;
        let mappings = preset_mappings.as_ref().unwrap_or(&self.dbms_type_mappings);
        for &dbms in databases {
            let options = self.dbms_creation_options.get(&dbms).cloned().unwrap_or_default();
            model.add_physical_with_mapping_sizes(self.registry.get(dbms), mappings, &options, use_size)
                .map_err(|error| format!("{}: {error}", dbms.label()))?;
        }
        if let Some(index) = self.diagram.design_model {
            self.diagram.models[index].physical_models = model.physical_models;
        } else {
            model.logical.tables.clear();
            model.logical.relationships.clear();
            self.diagram.design_model = Some(self.diagram.models.len());
            self.diagram.models.push(model);
        }
        self.capture_toolbar_edit();
        Ok(())
    }

    fn show_create_physical_models(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.explorer.create_physical_models.take() else {
            return;
        };
        let mut open = true;
        let mut create = false;
        let mut cancel = false;
        egui::Window::new("Create physical models")
            .id(egui::Id::unique("create_physical_models"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("Generate physical models from the current logical model.");
                ui.label("Choose one or more databases:");
                egui::Grid::new("physical_model_databases")
                    .spacing(egui::vec2(24.0, 4.0))
                    .show(ui, |ui| {
                        for row in Dbms::ALL.chunks(2) {
                            for &dbms in row {
                                let exists = self.diagram.design_model
                                    .and_then(|index| self.diagram.models.get(index))
                                    .is_some_and(|model| model.physical_models.iter().any(|physical| physical.dbms == Some(dbms)));
                                let mut selected = exists || state.databases.contains(&dbms);
                                if ui.add_enabled(!exists, egui::Checkbox::new(&mut selected, dbms.label())).changed() {
                                    state.error = None;
                                    if selected {
                                        state.databases.insert(dbms);
                                    } else {
                                        state.databases.remove(&dbms);
                                    }
                                }
                            }
                            ui.end_row();
                        }
                    });
                let mut preset = state.mapping_preset.clone();
                ui.horizontal(|ui| {
                    ui.label("Native type mapping:");
                    egui::ComboBox::from_id_salt("physical_model_mapping_preset")
                        .selected_text(preset.label())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut preset, crate::storage::TypeMappingPreset::Us, "US");
                            ui.selectable_value(&mut preset, crate::storage::TypeMappingPreset::International, "International");
                            for name in self.type_mapping_profiles.keys() {
                                ui.selectable_value(&mut preset, crate::storage::TypeMappingPreset::Custom(name.clone()), name);
                            }
                        });
                });
                if preset != state.mapping_preset {
                    let result = self.settings_path.as_ref().map_err(Clone::clone)
                        .and_then(|path| crate::storage::save_physical_model_mapping_preset(path, preset.clone()));
                    match result {
                        Ok(()) => {
                            state.mapping_preset = preset.clone();
                            self.physical_model_mapping_preset = preset;
                            state.error = None;
                        }
                        Err(error) => state.error = Some(format!("Could not save native type mapping: {error}")),
                    }
                }
                let mut use_size = state.use_size;
                if ui.checkbox(&mut use_size, "Use size").changed() {
                    let result = self.settings_path.as_ref().map_err(Clone::clone)
                        .and_then(|path| crate::storage::save_physical_model_use_size(path, use_size));
                    match result {
                        Ok(()) => {
                            state.use_size = use_size;
                            self.physical_model_use_size = use_size;
                            state.error = None;
                        }
                        Err(error) => state.error = Some(format!("Could not save use size setting: {error}")),
                    }
                }
                if let Some(error) = &state.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                ui.horizontal(|ui| {
                    if ui.button("Create").clicked() {
                        create = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if create {
            let databases: Vec<_> = Dbms::ALL.into_iter()
                .filter(|dbms| state.databases.contains(dbms))
                .collect();
            match self.create_physical_models_with_preset(&databases, Some(state.mapping_preset.clone()), state.use_size) {
                Ok(()) => return,
                Err(error) => state.error = Some(error),
            }
        }
        if open && !cancel {
            self.explorer.create_physical_models = Some(state);
        }
    }

    pub fn show_connect_database(&mut self, ctx: &egui::Context) {
        let Some((model_index, physical_index)) = self.explorer.connect_model else {
            return;
        };
        let Some(model) = self.diagram.models.get(model_index) else {
            self.explorer.connect_model = None;
            return;
        };
        let Some(physical) = model.physical_models.get(physical_index) else {
            self.explorer.connect_model = None;
            return;
        };
        let Some(dbms) = physical.dbms else {
            self.explorer.connect_model = None;
            return;
        };
        let title = format!("Add {} database — {}", dbms.label(), model.name);
        let system = self.registry.shared(dbms).clone();
        let capabilities = system.capabilities();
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
                ui.label(format!(
                    "Attach a {} database to this physical model. Its schema is read only when refreshed.",
                    dbms.label()
                ));
                ui.label("Save the diagram to retain this connection.");
                ui.separator();
                if !capabilities.file_extensions.is_empty() {
                    if ui.button(format!("Choose {} database...", dbms.label())).clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter(format!("{} database", dbms.label()), capabilities.file_extensions)
                            .pick_file()
                        {
                            if dbms == Dbms::Firebird && !super::import::confirm_firebird_file() {
                                return;
                            }
                            match std::fs::canonicalize(&path) {
                                Ok(path) if path.is_file() => {
                                    selected = system.file_source(path)
                                }

                                Ok(_) => self.error = Some(format!("Select a {} database file.", dbms.label())),
                                Err(error) => {
                                    self.error = Some(format!("Could not access {}: {error}", path.display()))
                                }
                            }
                        }
                    }
                }
                if capabilities.server {
                    ui.label(format!("Saved {} connections:", dbms.label()));
                    match &sources {
                        Ok(sources) => {
                            let mut found = false;
                            egui::ScrollArea::vertical()
                                .max_height(240.0)
                                .show(ui, |ui| {
                                    for source in sources.iter().filter(|source| source.dbms() == dbms) {
                                        found = true;
                                        if ui.button(source_label(source)).clicked() {
                                            selected = Some(source.clone());
                                        }
                                    }
                                });
                            if !found {
                                ui.label(format!("No saved {0} connections. Create one in Import > {0}.", dbms.label()));
                            }
                        }
                        Err(error) => {
                            ui.label(error);
                            if ui.button("Open credential settings").clicked() {
                                self.server.settings_open = true;
                            }
                        }
                    }
                }
                if capabilities.server {
                    ui.separator();
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        if let Some(source) = selected {
            if let Err(error) = self.attach_database_source(model_index, physical_index, source) {
                self.error = Some(format!("Could not attach database: {error}"));
            }
        } else if !open || cancel {
            self.explorer.connect_model = None;
        }
    }

    pub fn show_logical_update_confirmation(&mut self, ctx: &egui::Context) {
        let Some(model_index) = self.explorer.logical_update_confirmation else {
            return;
        };
        let title = self
            .diagram
            .models
            .get(model_index)
            .map(|model| model.name.clone())
            .unwrap_or_else(|| "model".into());
        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new(format!("Update logical model — {title}"))
            .id(egui::Id::unique(("update_logical", model_index)))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("This replaces the logical snapshot with tables and relationships from the entire current canvas.");
                ui.label("Existing physical models and actual database connections are left unchanged.");
                ui.horizontal(|ui| {
                    if ui.button("Update logical snapshot").clicked() {
                        confirm = true;
                    }

                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if confirm {
            self.explorer.logical_update_confirmation = None;
            if let Err(error) = self.update_logical_from_design(model_index) {
                self.error = Some(format!("Could not update logical model: {error}"));
            }
        } else if cancel || !open {
            self.explorer.logical_update_confirmation = None;
        }
    }

    pub fn generate_creation_text(
        &mut self,
        model: usize,
        physical: usize,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        if self.explorer.creation_recovery.is_some() {
            return Err("Creation text is already being generated.".into());
        }
        if self.physical_editors.contains_key(&(model, physical)) {
            self.ensure_physical(model, physical);
            self.sync_physical(model, physical, false);
        }
        let model_ref = self
            .diagram
            .models
            .get(model)
            .ok_or("The model no longer exists.")?;
        let physical_ref = model_ref
            .physical_models
            .get(physical)
            .ok_or("The physical model no longer exists.")?;
        let dbms = physical_ref.dbms.ok_or("The physical model has no DBMS.")?;
        let schema = physical_ref.schema.clone();
        let quoting = self.identifier_quoting;
        match crate::ddl::generate(&schema, self.registry.get(dbms), quoting) {
            Ok(text) => {
                self.open_creation_query(model, physical, text)?;
                return Ok(());
            }
            Err(error) if !crate::ddl::needs_foreign_key_metadata(&schema) => return Err(error),
            Err(_) => {}
        }
        let source = match physical_ref.actuals.as_slice() {
            [actual] => actual.source.clone(),
            [] => return Err("This older physical model lacks foreign-key metadata and has no attached database from which to recover it.".into()),
            _ => return Err("This older physical model lacks foreign-key metadata and has multiple attached databases. Reimport the intended database to avoid choosing the wrong source.".into()),
        };
        let profile = self.source_connection(&source)?;
        let registry = self.registry.clone();
        let (sender, receiver) = mpsc::channel();
        let snapshot = schema.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = registry
                .read_source(&source, profile.as_ref())
                .and_then(|preview| {
                    preview.require_complete()?;
                    physical_schema(&preview)
                })
                .and_then(|database| recover_foreign_keys(&snapshot, &database))
                .and_then(|recovered| {
                    crate::ddl::generate(&recovered, registry.get(dbms), quoting)
                });
            let _ = sender.send(result);
            ctx.request_repaint();
        });
        self.explorer.creation_recovery = Some(CreationRecovery {
            model,
            physical,
            schema,
            receiver,
        });
        Ok(())
    }

    pub fn open_creation_query(
        &mut self,
        model: usize,
        physical: usize,
        text: String,
    ) -> Result<(), String> {
        let model_ref = self
            .diagram
            .models
            .get(model)
            .ok_or("The model no longer exists.")?;
        let physical_ref = model_ref
            .physical_models
            .get(physical)
            .ok_or("The physical model no longer exists.")?;
        let dbms = physical_ref.dbms.ok_or("The physical model has no DBMS.")?;
        let text = if let Some(options) = &physical_ref.database_creation {
            self.registry.get(dbms)
                .database_creation_script(&model_ref.name, options, &physical_ref.schema, &text)?
                .unwrap_or(text)
        } else {
            text
        };
        let source = match physical_ref.actuals.as_slice() {
            [actual] => self.query_source(&actual.source),
            _ => None,
        };
        let id = self.queries.open_creation_text(
            model,
            format!("{}: {} creation", model_ref.name, dbms.label()),
            text,
            dbms,
            source,
            physical_ref.schema.clone(),
        );
        self.active_tab = DesignTab::Query(id);
        Ok(())
    }

    pub fn show_creation_text(&mut self, ctx: &egui::Context) {
        if let Some(worker) = &self.explorer.key_script {
            let result = match worker.receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(
                    "Actual object scripting worker stopped unexpectedly.".into(),
                )),
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                let worker = self
                    .explorer
                    .key_script
                    .take()
                    .expect("active key scripting worker");
                match result {
                    Ok((schema, text)) => {
                        if self
                            .diagram
                            .models
                            .get(worker.model)
                            .is_some_and(|model| model.has_source(&worker.source))
                        {
                            let text = format!(
                                "-- Read directly from the selected actual database for this script.\n{text}"
                            );
                            let dbms = worker.source.dbms();
                            let source = self.query_source(&worker.source);
                            let id = self.queries.open_creation_text(
                                worker.model,
                                format!("{} (actual database)", worker.title),
                                text,
                                dbms,
                                source,
                                schema,
                            );
                            self.active_tab = DesignTab::Query(id);
                        } else {
                            self.error = Some("The actual database is no longer attached; object script was not opened.".into());
                        }
                    }
                    Err(error) => {
                        self.error = Some(format!("Could not script actual objects: {error}"))
                    }
                }
            }
        }
        if self.explorer.key_script.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            let mut cancel = false;
            egui::Window::new("Scripting actual objects")
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.spinner();
                    ui.label("Reading definitions from the selected actual database...");
                    cancel = ui.button("Cancel").clicked();
                });
            if cancel {
                self.explorer.key_script = None;
            }
        }
        if let Some(worker) = &self.explorer.table_script {
            let result = match worker.receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Table scripting worker stopped unexpectedly.".into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                let worker = self
                    .explorer
                    .table_script
                    .take()
                    .expect("table scripting worker");
                match result {
                    Ok((schema, text)) => {
                        if let Err(error) =
                            self.open_table_script(worker.model, worker.kind, schema, text)
                        {
                            self.error = Some(format!("Could not open table script: {error}"));
                        }
                    }
                    Err(error) => self.error = Some(format!("Could not script tables: {error}")),
                }
            }
        }
        if self.explorer.table_script.is_some() {
            let mut open = true;
            let mut cancel = false;
            egui::Window::new("Scripting tables")
                .open(&mut open)
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.spinner();
                    ui.label("Reading table definitions and dependencies from the database...");
                    cancel = ui.button("Cancel").clicked();
                });
            if cancel || !open {
                self.explorer.table_script = None;
            }
        }
        if let Some(worker) = &self.explorer.duckdb_creation {
            let result = match worker.receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("DuckDB round-trip worker stopped unexpectedly.".into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                let worker = self
                    .explorer
                    .duckdb_creation
                    .take()
                    .expect("active DuckDB round-trip worker");
                match result {
                    Ok(()) => self.explorer.duckdb_created = Some(worker.path),
                    Err(error) => {
                        self.error =
                            Some(format!("Could not create and verify DuckDB file: {error}"))
                    }
                }
            }
        }
        if self.explorer.duckdb_creation.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            egui::Window::new("Creating DuckDB database")
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.spinner();
                    ui.label(
                        "Writing the model to a new database and verifying the imported schema...",
                    );
                });
        }
        if let Some(path) = self.explorer.duckdb_created.clone() {
            let mut close = false;
            egui::Window::new("DuckDB round trip verified")
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.label(
                        "The new DuckDB file matches the model and was re-imported successfully.",
                    );
                    ui.label(path.display().to_string());
                    close = ui.button("OK").clicked();
                });
            if close {
                self.explorer.duckdb_created = None;
            }
        }
        if let Some(recovery) = &self.explorer.creation_recovery {
            let result = match recovery.receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Database metadata worker stopped unexpectedly.".into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                let recovery = self
                    .explorer
                    .creation_recovery
                    .take()
                    .expect("pending recovery");
                let unchanged = self
                    .diagram
                    .models
                    .get(recovery.model)
                    .and_then(|model| model.physical_models.get(recovery.physical))
                    .is_some_and(|physical| physical.schema == recovery.schema);
                match result {
                    Ok(text) if unchanged => {
                        if let Err(error) =
                            self.open_creation_query(recovery.model, recovery.physical, text)
                        {
                            self.error = Some(format!("Could not open creation text: {error}"));
                        }
                    }
                    Ok(_) => {
                        self.error = Some("The physical model changed while reading database metadata. Generate creation text again.".into());
                    }
                    Err(error) => {
                        self.error =
                            Some(format!("Could not recover foreign-key metadata: {error}"));
                    }
                }
            }
        }
        if self.explorer.creation_recovery.is_none() {
            return;
        }
        let mut open = true;
        let mut close = false;
        egui::Window::new("Generating creation text")
            .id(egui::Id::unique("creation_text"))
            .open(&mut open)
            .default_size([760.0, 550.0])
            .show(ctx, |ui| {
                ui.spinner();
                ui.label("Reading foreign-key metadata from the attached database...");
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        if close || !open {
            self.explorer.creation_recovery = None;
        }
    }

    pub fn clear_explorer_selection(&mut self) {
        self.explorer.island = None;
        self.explorer.selection = None;
    }

    pub fn explorer_schema(&self, model: usize, kind: &ModelKind) -> Option<&Schema> {
        let model_ref = self.diagram.models.get(model)?;
        match kind {
            ModelKind::Logical => Some(&model_ref.logical),
            ModelKind::Physical(index) => Some(&model_ref.physical_models.get(*index)?.schema),
            ModelKind::Actual(source) if model_ref.has_source(source) => {
                self.explorer.live.get(&(model, source.clone()))
            }
            ModelKind::Actual(_) => None,
        }
    }

    pub fn explorer_inspector(&mut self, ui: &mut egui::Ui) -> bool {
        if self.explorer.island.is_some() {
            return self.island_inspector(ui);
        }
        let Some(node) = self.explorer.selection.clone() else {
            return false;
        };
        let row_count = self
            .explorer
            .row_count
            .selected
            .as_ref()
            .filter(|key| key.node == node)
            .map(|_| match &self.explorer.row_count.result {
                None => (" (counting...)".to_owned(), None),
                Some(Ok(count)) => (format!(" ({count})"), None),
                Some(Err(error)) => (" (count unavailable)".to_owned(), Some(error.clone())),
            });
        match node {
            Node::Design | Node::DesignTables => {
                ui.heading("Logical Model");
                ui.label(format!("{} tables, {} relationships",
                    self.diagram.tables.len(), self.diagram.relationships.len()));
            }
            Node::DesignTable(id) => {
                if !self.diagram.tables.iter().any(|table| table.id == id) {
                    self.clear_explorer_selection();
                }
                return false;
            }
            Node::Model(index) => {
                let Some(model) = self.diagram.models.get(index) else {
                    self.clear_explorer_selection();
                    return false;
                };
                ui.heading("Model");
                ui.label(format!("Name: {}", model.name));
                ui.label(format!("{} physical models", model.physical_models.len()));
            }
            Node::Logical(index) => {
                let Some(model) = self.diagram.models.get(index) else {
                    self.clear_explorer_selection();
                    return false;
                };
                ui.heading("Logical model");
                ui.label(format!("Model: {}", model.name));
                ui.label(format!(
                    "{} tables, {} relationships",
                    model.logical.tables.len(),
                    model.logical.relationships.len()
                ));
            }
            Node::Physicals(index) => {
                let Some(model) = self.diagram.models.get(index) else {
                    self.clear_explorer_selection();
                    return false;
                };
                ui.heading("Physical models");
                ui.label(format!("{} physical models", model.physical_models.len()));
            }
            Node::Physical(index, physical_index) => {
                let Some(model) = self.diagram.models.get_mut(index) else {
                    self.clear_explorer_selection();
                    return false;
                };
                let used: HashSet<_> = model
                    .physical_models
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != physical_index)
                    .filter_map(|(_, p)| p.dbms)
                    .collect();
                let Some(physical) = model.physical_models.get_mut(physical_index) else {
                    self.clear_explorer_selection();
                    return false;
                };
                ui.heading("Physical model");
                if let Some(dbms) = physical.dbms {
                    ui.label(format!("DBMS: {} (fixed)", dbms.label()));
                } else {
                    egui::ComboBox::from_id_salt(("inspector_dbms", index, physical_index))
                        .selected_text("Unspecified DBMS")
                        .show_ui(ui, |ui| {
                            for dbms in Dbms::ALL {
                                let valid = physical
                                    .actuals
                                    .iter()
                                    .all(|actual| actual.source.dbms() == dbms)
                                    && !used.contains(&dbms);
                                ui.add_enabled_ui(valid, |ui| {
                                    ui.selectable_value(
                                        &mut physical.dbms,
                                        Some(dbms),
                                        dbms.label(),
                                    );
                                });
                            }
                        });
                    if !physical.actuals.is_empty()
                        && Dbms::ALL.iter().all(|dbms| {
                            physical
                                .actuals
                                .iter()
                                .any(|actual| actual.source.dbms() != *dbms)
                        })
                    {
                        ui.colored_label(egui::Color32::YELLOW, "Legacy actual databases disagree on DBMS; existing connections are preserved.");
                    }
                }
                ui.label(format!("{} tables", physical.schema.tables.len()));
            }
            Node::Actuals(index, physical) => {
                let Some(physical) = self
                    .diagram
                    .models
                    .get(index)
                    .and_then(|m| m.physical_models.get(physical))
                else {
                    self.clear_explorer_selection();
                    return false;
                };
                ui.heading("Actual databases");
                ui.label(format!("{} databases", physical.actuals.len()));
            }
            Node::Actual(index, physical, source) => {
                let Some(physical) = self
                    .diagram
                    .models
                    .get(index)
                    .and_then(|m| m.physical_models.get(physical))
                else {
                    self.clear_explorer_selection();
                    return false;
                };
                let Some(actual) = physical.actuals.iter().find(|a| a.source == source) else {
                    self.clear_explorer_selection();
                    return false;
                };
                ui.heading("Actual database");
                ui.label(format!("Name: {}", actual.name));
                ui.label(source_label(&source));
                if let Some(error) = self.explorer.refresh_errors.get(&(index, source.clone())) {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                if physical.dbms != Some(source.dbms()) {
                    ui.colored_label(
                        egui::Color32::YELLOW,
                        "DBMS mismatch; existing connection preserved.",
                    );
                }
                ui.label(if self.explorer.live.contains_key(&(index, source)) {
                    "Last successful refresh (session only)"
                } else {
                    "Not loaded. Refresh to read this database."
                });
            }
            Node::Schema(model, kind, part) => {
                let dialect = self.registry.get(self.explorer_dbms(model, &kind));
                let Some(schema) = self.explorer_schema(model, &kind) else {
                    self.clear_explorer_selection();
                    return false;
                };
                match part {
                    SchemaNode::Tables => {
                        ui.heading("Tables");
                        ui.label(format!("{} tables", schema.tables.len()));
                    }
                    SchemaNode::Indexes(table) => indexes::inspect_folder(ui, schema, table),
                    SchemaNode::Checks(table) => {
                        checks::inspect(ui, schema, table, None);
                    }
                    SchemaNode::Defaults(table) => {
                        defaults::inspect(ui, schema, table, None);
                    }
                    SchemaNode::ForeignKeys(table) => {
                        foreign_keys::inspect(ui, schema, table, None);
                    }
                    SchemaNode::Keys(table) => {
                        keys::inspect(ui, schema, table, None);
                    }
                    SchemaNode::Triggers(table) => {
                        triggers::inspect(ui, schema, table, None);
                    }
                    SchemaNode::Sequences => {
                        sequences::inspect(ui, schema, None);
                    }
                    SchemaNode::Synonyms => {
                        synonyms::inspect(ui, schema, None);
                    }
                    SchemaNode::Catalog(kind, name) => {
                        if !catalog::inspect(ui, schema, kind, name.as_deref()) {
                            self.clear_explorer_selection();
                            return false;
                        }
                    }
                    SchemaNode::Synonym(name) => {
                        if !synonyms::inspect(ui, schema, Some(&name)) {
                            self.clear_explorer_selection();
                            return false;
                        }
                    }
                    SchemaNode::Procedures => {
                        procedures::inspect(ui, dialect, schema, None);
                    }
                    SchemaNode::Functions => {
                        functions::inspect(ui, dialect, schema, None);
                    }
                    SchemaNode::Function(name) => {
                        if !functions::inspect(ui, dialect, schema, Some(&name)) {
                            self.clear_explorer_selection();
                            return false;
                        }
                    }
                    SchemaNode::Procedure(name) => {
                        if !procedures::inspect(ui, dialect, schema, Some(&name)) {
                            self.clear_explorer_selection();
                            return false;
                        }
                    }
                    SchemaNode::Sequence(name) => {
                        if !sequences::inspect(ui, schema, Some(&name)) {
                            self.clear_explorer_selection();
                            return false;
                        }
                    }
                    SchemaNode::Trigger(table, name) => {
                        if !triggers::inspect(ui, schema, Some(table), Some(&name)) {
                            self.clear_explorer_selection();
                            return false;
                        }
                    }
                    SchemaNode::Key(table, name) => {
                        if !keys::inspect(ui, schema, Some(table), Some(&name)) {
                            self.clear_explorer_selection();
                            return false;
                        }
                    }
                    SchemaNode::ForeignKey(table, name) => {
                        if !foreign_keys::inspect(ui, schema, Some(table), Some(&name)) {
                            self.clear_explorer_selection();
                            return false;
                        }
                    }
                    SchemaNode::Default(table, name) => {
                        if !defaults::inspect(ui, schema, Some(table), Some(&name)) {
                            self.clear_explorer_selection();
                            return false;
                        }
                    }
                    SchemaNode::Check(table, name) => {
                        if !checks::inspect(ui, schema, Some(table), Some(&name)) {
                            self.clear_explorer_selection();
                            return false;
                        }
                    }
                    SchemaNode::Index(table, name) => {
                        if !indexes::inspect_index(ui, schema, table, name.as_deref()) {
                            self.clear_explorer_selection();
                            return false;
                        }
                    }
                    SchemaNode::Views => {
                        ui.heading("Views");
                        ui.label(format!("{} views", schema.views.len()));
                    }
                    SchemaNode::StructuredView(schema_name, name) => {
                        let mut matching = schema.views.iter().filter(|view| {
                            view.schema_name.as_deref() == Some(schema_name.as_str())
                                && view.name == name
                        });
                        let Some(view) = matching.next() else {
                            self.clear_explorer_selection();
                            return false;
                        };
                        if matching.next().is_some() {
                            self.clear_explorer_selection();
                            return false;
                        }
                        ui.heading("View");
                        ui.label(format!(
                            "Schema: {}",
                            view.schema_name.as_deref().unwrap_or_default()
                        ));
                        ui.label(format!("View name: {}", view.name));
                        let identity = view.identity();
                        if view.definition.is_none() {
                            ui.label("Definition encrypted or inaccessible.");
                        }
                        if ui.button("Open as diagram").clicked() {
                            if let Err(error) =
                                self.open_view_diagram_identity(model, kind.clone(), &identity)
                            {
                                self.error = Some(error);
                            }
                        }
                        if ui.button("Open definition").clicked() {
                            if let Err(error) =
                                self.open_view_definition_identity(model, kind, &identity)
                            {
                                self.error = Some(error);
                            }
                        }
                    }
                    SchemaNode::View(name) => {
                        let Some(view) = schema
                            .views
                            .iter()
                            .find(|view| view.schema_name.is_none() && view.name == name)
                        else {
                            self.clear_explorer_selection();
                            return false;
                        };
                        ui.heading("View");
                        ui.label(&view.name);
                        if view.definition.is_none() {
                            ui.label("Definition encrypted or inaccessible (VIEW DEFINITION permission required).");
                        }
                        if ui.button("Open as diagram").clicked() {
                            if let Err(error) = self.open_view_diagram(model, kind.clone(), &name) {
                                self.error = Some(error);
                            }
                        }
                        if ui.button("Open definition").clicked() {
                            if let Err(error) = self.open_view_definition(model, kind, &name) {
                                self.error = Some(error);
                            }
                        }
                    }
                    SchemaNode::Decomposition => {
                        let graph = super::graph_cache::GraphCache::get(
                            ui.ctx(),
                            ui.scope_id().with(("inspector_graph", model, &kind)),
                            &schema.tables,
                            &schema.relationships,
                        );
                        ui.heading("Decomposition");
                        ui.label(format!(
                            "{} islands, {} disconnected tables",
                            graph.islands.len(),
                            graph.disconnected.len()
                        ));
                    }
                    SchemaNode::Cycles(members) => {
                        let graph = super::graph_cache::GraphCache::get(
                            ui.ctx(),
                            ui.scope_id().with(("inspector_graph", model, &kind)),
                            &schema.tables,
                            &schema.relationships,
                        );
                        ui.heading("Cycle groups");
                        ui.label(format!(
                            "{} cycle groups",
                            graph.cycle_groups(ui.ctx(), &members).0.len()
                        ));
                    }
                    SchemaNode::Cycle(_, group) => {
                        ui.heading("Cycle group");
                        table_details(ui, schema, &group);
                    }
                    SchemaNode::NonCyclic(members) => {
                        let graph = super::graph_cache::GraphCache::get(
                            ui.ctx(),
                            ui.scope_id().with(("inspector_graph", model, &kind)),
                            &schema.tables,
                            &schema.relationships,
                        );
                        ui.heading("Non-cyclic tables");
                        table_details(ui, schema, &graph.cycle_groups(ui.ctx(), &members).1);
                    }
                    SchemaNode::Disconnected => {
                        let graph = super::graph_cache::GraphCache::get(
                            ui.ctx(),
                            ui.scope_id().with(("inspector_graph", model, &kind)),
                            &schema.tables,
                            &schema.relationships,
                        );
                        ui.heading("Disconnected tables");
                        table_details(ui, schema, &graph.disconnected);
                    }
                    SchemaNode::Table(_, id) => {
                        let Some(table) = schema.tables.iter().find(|t| t.id == id) else {
                            self.clear_explorer_selection();
                            return false;
                        };
                        use super::table_details::{TableDetails, TableDetailsConfig, TypeRules};
                        ui.label(format!("Model: {}", self.diagram.models[model].name));
                        let types = match &kind {
                            ModelKind::Logical => {
                                ui.heading("Model table");
                                ui.label("Logical model (database-independent)");
                                TypeRules::Logical(crate::logical_types::TYPES)
                            }
                            ModelKind::Physical(physical) => TypeRules::Native(
                                self.diagram.models[model].physical_models[*physical]
                                    .dbms
                                    .map(|dbms| {
                                        self.registry.get(dbms) as &dyn crate::dbms::Dialect
                                    }),
                            ),
                            ModelKind::Actual(source) => {
                                ui.label(format!("Actual database: {}", source_label(source)));
                                ui.label("Read-only database metadata");
                                if let Some((_, Some(error))) = &row_count {
                                    ui.colored_label(
                                        ui.visuals().error_fg_color,
                                        format!("Could not count rows: {error}"),
                                    );
                                    ui.label("Click the table again to retry.");
                                }
                                TypeRules::Native(Some(self.registry.get(source.dbms())))
                            }
                        };
                        let edits = TableDetails {
                            table,
                            tables: &schema.tables,
                            relationships: &schema.relationships,
                            config: TableDetailsConfig {
                                id: ui.scope_id().with(("schema_table", model, &kind, id)),
                                types,
                                logical_table: None,
                                editable: matches!(kind, ModelKind::Logical),
                                show_header: true,
                                show_relationships: true,
                                name_suffix: row_count.as_ref().map(|(suffix, _)| suffix.as_str()),
                                identifier_quoting: self.identifier_quoting,
                                linked_column: None,
                                selected_column: None,
                                selected_columns: None,
                                depth: None,
                            },
                        }
                        .show(ui);
                        if matches!(kind, ModelKind::Logical) {
                            self.apply_logical_table_edits(model, id, edits);
                        }
                    }
                    SchemaNode::Island(_) => {
                        self.clear_explorer_selection();
                        return false;
                    }
                }
            }
        }
        true
    }

    pub fn island_inspector(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(selection) = self.explorer.island.clone() else {
            return false;
        };
        let Some(model) = self.diagram.models.get_mut(selection.model) else {
            self.explorer.island = None;
            return false;
        };
        let schema = match &selection.kind {
            ModelKind::Logical => &mut model.logical,
            ModelKind::Physical(physical_index) => {
                let Some(physical) = model.physical_models.get_mut(*physical_index) else {
                    self.explorer.island = None;
                    return false;
                };
                &mut physical.schema
            }
            ModelKind::Actual(source) => {
                if !model.has_source(source) {
                    self.explorer.island = None;
                    return false;
                }
                let Some(schema) = self
                    .explorer
                    .live
                    .get_mut(&(selection.model, source.clone()))
                else {
                    self.explorer.island = None;
                    return false;
                };
                schema
            }
        };
        let graph = super::graph_cache::GraphCache::get(
            ui.ctx(),
            ui.scope_id()
                .with(("island_graph", selection.model, &selection.kind)),
            &schema.tables,
            &schema.relationships,
        );
        let Some(index) = graph
            .islands
            .iter()
            .position(|members| *members == selection.members)
        else {
            self.explorer.island = None;
            return false;
        };
        ui.heading("Island");
        let mut name = schema.island_name(&selection.members, index);
        if matches!(selection.kind, ModelKind::Actual(_)) {
            ui.label(format!("Name: {name}"));
            ui.label("Read-only database metadata");
            table_details(ui, schema, &selection.members);
            return true;
        }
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
        if matches!(selection.kind, ModelKind::Actual(_)) {
            ui.label("Actual database island names are session-only.");
        }
        true
    }

    pub fn refresh_explorer(
        &mut self,
        model_index: usize,
        source: DatabaseSource,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let model = self
            .diagram
            .models
            .get(model_index)
            .ok_or("The model no longer exists.")?;
        if !model.has_source(&source) {
            return Err("The database source is no longer attached to this model.".into());
        }
        let profile = self.source_connection(&source)?;
        let registry = self.registry.clone();
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        let key = (model_index, source.clone());
        let worker_key = key.clone();
        self.explorer.refresh_errors.remove(&key);
        std::thread::spawn(move || {
            let result = registry
                .read_source(&source, profile.as_ref())
                .and_then(|preview| {
                    preview.require_complete()?;
                    let mut logical = Schema::from_plan(&preview.database_plan()?);
                    logical.views = preview.views.clone();
                    logical.sequences = preview.sequences.clone();
                    logical.synonyms = preview.synonyms.clone();
                    logical.catalog = preview.catalog.clone();
                    logical.functions = preview.functions.clone();
                    logical.procedures = preview.procedures.clone();
                    logical.remember_database_state();
                    Ok((logical, physical_schema(&preview)?, preview.database_properties))
                });
            let _ = sender.send((key, result));
            ctx.request_repaint();
        });
        self.explorer.worker = Some(receiver);
        self.explorer.worker_key = Some(worker_key);
        Ok(())
    }

    pub fn show_explorer(&mut self, root: &mut egui::Ui) {
        self.poll_folder_import();
        self.poll_row_count(root.ctx());
        self.show_create_physical_models(root.ctx());
        if let Some(worker) = &self.explorer.worker {
            match worker.try_recv() {
                Ok((key, result)) => {
                    self.explorer.worker = None;
                    self.explorer.worker_key = None;
                    let update_models =
                        self.explorer.model_refresh_requested.as_ref() == Some(&key);
                    if update_models {
                        self.explorer.model_refresh_requested = None;
                    }
                    let (model_index, source) = (&key.0, &key.1);
                    if self
                        .diagram
                        .models
                        .get(*model_index)
                        .is_some_and(|model| model.has_source(source))
                    {
                        match result {
                            Ok((logical, schema, properties)) => {
                                self.explorer.refresh_errors.remove(&key);
                                self.explorer.remembered_connections.insert(key.clone());
                                self.explorer.live.insert(key.clone(), schema.clone());
                                if update_models {
                                    if let Err(error) =
                                        self.receive_model_refresh_with_properties(key, logical, schema, properties)
                                    {
                                        self.error =
                                            Some(format!("Could not refresh models: {error}"));
                                    }
                                }
                            }
                            Err(error) => {
                                let error =
                                    self.log_database_error("database-refresh", source, &error);
                                self.explorer.refresh_errors.insert(
                                    key,
                                    format!("Could not refresh actual database: {error}"),
                                );
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.explorer.worker = None;
                    if let Some(key) = self.explorer.worker_key.take() {
                        if self.explorer.model_refresh_requested.as_ref() == Some(&key) {
                            self.explorer.model_refresh_requested = None;
                        }
                        let error = self.log_database_error(
                            "database-refresh",
                            &key.1,
                            "Database refresh worker stopped unexpectedly.",
                        );
                        self.explorer.refresh_errors.insert(key, error);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.explorer.worker.is_none() {
            if let Some((model_index, source)) = self.explorer.pending_refresh.pop_front() {
                if self
                    .diagram
                    .models
                    .get(model_index)
                    .is_some_and(|model| model.has_source(&source))
                {
                    if let Err(error) =
                        self.refresh_explorer(model_index, source.clone(), root.ctx())
                    {
                        let error = self.log_database_error("database-refresh", &source, &error);
                        self.explorer.refresh_errors.insert(
                            (model_index, source),
                            format!("Could not load completion schema: {error}"),
                        );
                    }
                }
            }
        }
        self.show_model_refresh_confirmation(root.ctx());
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
        if self.explorer.sidebar_tab == SidebarTab::Servers {
            self.show_server_explorer(root);
            self.show_connect_database(root.ctx());
            self.show_logical_update_confirmation(root.ctx());
            return;
        }
        if self.explorer.sidebar_tab == SidebarTab::Folders {
            self.show_folder_explorer(root);
            self.show_connect_database(root.ctx());
            self.show_logical_update_confirmation(root.ctx());
            return;
        }
        let refresh = std::cell::RefCell::new(None);
        let connect = std::cell::Cell::new(None);
        let mut query = None;
        let mut add_physical = None;
        let mut add_model = false;
        let mut create_physical_models = false;
        let mut close_model = None;
        let mut update_physical = None;
        let mut update_from_physical = None;
        let mut remove_physical = None;
        let mut generate_creation = None;
        let mut update_logical = None;
        let mut show_full = false;
        let mut show_design: Option<DesignTab> = None;
        let mut show_physical = None;
        let mut show_physical_columnar = None;
        let logical_open = self.design_tab_open(DesignTab::Logical);
        let columnar_open = self.design_tab_open(DesignTab::Columnar);
        let grid_open = self.design_tab_open(DesignTab::Grid);
        let registry = self.registry.clone();
        let selected = self.explorer.selection.clone().or_else(|| {
            if matches!(self.active_tab, DesignTab::Logical | DesignTab::Columnar) {
                self.selected.map(Node::DesignTable)
            } else {
                None
            }
        });
        let mut tree = TreeState {
            registry: &registry,
            index_folder_placement: self.index_folder_placement,
            selected: &selected,
            rename: &mut self.explorer.rename,
            clicked: None,
            commit: None,
            script_tables: None,
            create_duckdb: None,
            script_object: None,
            open_view: None,
            diagram_view: None,
        };
        let panel = egui::Panel::left("model_explorer")
            .default_size(self.explorer.width)
            .min_size(160.0)
            .show(root, |ui| {
                sidebar_tabs(ui, &mut self.explorer.sidebar_tab);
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
                ui.horizontal(|ui| {
                    ui.label("New model");
                    ui.text_edit_singleline(&mut self.explorer.new_model_name);
                    if ui.button("Add").clicked() {
                        add_model = true;
                    }
                });
                if self.explorer.worker.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Refreshing database...");
                    });
                }
                egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                    let diagram_name = self.path.as_deref()
                        .and_then(std::path::Path::file_stem)
                        .map(|name| name.to_string_lossy())
                        .unwrap_or_else(|| "Untitled diagram".into());
                    let name = ui.strong(diagram_name);
                    if let Some(path) = &self.path {
                        name.on_hover_text(path.display().to_string());
                    }
                    let design = self.diagram.design_model.and_then(|index| self.diagram.models.get(index).map(|model| (index, model)));
                    let roots = std::iter::once((true, design)).chain(
                        self.diagram.models.iter().enumerate()
                            .filter(|(index, _)| Some(*index) != self.diagram.design_model)
                            .map(|entry| (false, Some(entry)))
                    );
                    for (is_design, entry) in roots {
                        let node = if is_design { Node::Design } else { Node::Model(entry.unwrap().0) };
                        let title = if is_design { "Logical Model" } else { &entry.unwrap().1.name };
                        let icon = if is_design { Icon::Logical } else { Icon::Model };
                        tree_header(ui, &mut tree, node.clone(), title, icon,
                            !is_design || self.diagram.models.is_empty() || design.is_some(),
                            |ui, tree| {
                                if is_design {
                                    if ui.button("Create physical models...").clicked() {
                                        create_physical_models = true;
                                        ui.close();
                                    }
                                } else if let Some((index, model)) = entry {
                                    if ui.button("Rename").clicked() {
                                        *tree.rename = Some(Rename { node: node.clone(), text: model.name.clone(), focus: true });
                                        ui.close();
                                    }
                                    if ui.button("Close").clicked() {
                                        close_model = Some(index);
                                        ui.close();
                                    }
                                }
                            }, |ui, tree| {
                            if is_design {
                            tree_header(ui, tree, Node::DesignTables,
                                &format!("Design tables ({})", self.diagram.tables.len()), Icon::Folder,
                                self.diagram.tables.len() <= 20, |_, _| {}, |ui, tree| {
                                    let mut tables: Vec<_> = self.diagram.tables.iter().collect();
                                    tables.sort_by_key(|table| (
                                        table.schema_name.as_deref().unwrap_or("").to_lowercase(),
                                        table.name.to_lowercase(),
                                    ));
                                    for table in tables {
                                        node_row(ui, tree, &Node::DesignTable(table.id),
                                            &table.qualified_name(), Icon::Table(table.header_color));
                                    }
                                });
                            }
                            let Some((index, model)) = entry else { return };
                            if !is_design {
                            tree_header(ui, tree, Node::Logical(index), "Logical model", Icon::Logical, true, |ui, _| {
                                if ui.add_enabled(!logical_open, egui::Button::new("Show full")).clicked() {
                                    show_full = true;
                                    ui.close();
                                }
                                if ui.add_enabled(!columnar_open, egui::Button::new("Show columnar")).clicked() {
                                    show_design = Some(DesignTab::Columnar);
                                    ui.close();
                                }
                                if ui.add_enabled(!grid_open, egui::Button::new("Show grid")).clicked() {
                                    show_design = Some(DesignTab::Grid);
                                    ui.close();
                                }
                                if ui.button("Update logical from design...").clicked() {
                                    update_logical = Some(index);
                                    ui.close();
                                }
                            }, |ui, tree| {
                                schema_tree(ui, tree, index, ModelKind::Logical, &model.logical, &self.diagram.tables, None);
                            });
                            }
                            tree_header(ui, tree, Node::Physicals(index), "Physical models", Icon::Folder, true, |ui, _| {
                                ui.label("Generate physical model");
                                for dbms in Dbms::ALL {
                                    let exists = model.physical_models.iter().any(|physical| physical.dbms == Some(dbms));
                                    if ui.add_enabled(!exists, egui::Button::new(dbms.label())).clicked() {
                                        add_physical = Some((index, dbms));
                                        ui.close();
                                    }
                                }
                            }, |ui, tree| {
                                for (physical_index, physical) in model.physical_models.iter().enumerate() {
                                    let errors = physical.dbms.map_or_else(Vec::new, |dbms|
                                        super::table_type_cache::schema_errors(&physical.schema, registry.get(dbms)));
                                    let invalid_count = physical.dbms.map_or(0, |dbms|
                                        super::table_type_cache::invalid_table_count(&physical.schema, registry.get(dbms)));
                                    let title = if invalid_count == 0 {
                                        format!("{} physical model", physical.dbms.map(Dbms::label).unwrap_or("Unspecified DBMS"))
                                    } else {
                                        format!("{} physical model — {invalid_count} invalid tables", physical.dbms.map(Dbms::label).unwrap_or("Unspecified DBMS"))
                                    };
                                    tree_header_with_status(ui, tree, Node::Physical(index, physical_index), &title,
                                        if errors.is_empty() { Icon::Physical } else { Icon::InvalidPhysical }, true, |ui, _| {
                                        if ui.add_enabled(physical.dbms.is_some(), egui::Button::new("Generate creation text")).clicked() {
                                            generate_creation = Some((index, physical_index));
                                            ui.close();
                                        }
                                        if ui.add_enabled(!self.physical_editors.contains_key(&(index, physical_index)), egui::Button::new("Show full")).clicked() {
                                            show_physical = Some((index, physical_index));
                                            ui.close();
                                        }
                                        if ui.add_enabled(!self.physical_columnar_editors.contains_key(&(index, physical_index)), egui::Button::new("Show columnar")).clicked() {
                                            show_physical_columnar = Some((index, physical_index));
                                            ui.close();
                                        }
                                        let (update_label, can_update) = Self::model_update_label(
                                            &self.diagram, &registry, &self.physical_model_mapping_preset,
                                            &self.type_mapping_profiles, index, physical_index);
                                        if ui.add_enabled(physical.dbms.is_some() && can_update, egui::Button::new(update_label)).clicked() {
                                            update_physical = Some((index, physical_index));
                                            ui.close();
                                        }
                                        let (update_label, can_update) = Self::reverse_model_label(
                                            &self.diagram, &registry, index, physical_index);
                                        if ui.add_enabled(physical.dbms.is_some() && can_update, egui::Button::new(update_label)).clicked() {
                                            update_from_physical = Some((index, physical_index));
                                            ui.close();
                                        }
                                        if ui.add_enabled(physical.dbms.is_some(), egui::Button::new("Add actual database...")).clicked() {
                                            connect.set(Some((index, physical_index)));
                                            ui.close();
                                        }
                                        if ui.button("Remove physical model").clicked() {
                                            remove_physical = Some((index, physical_index));
                                            ui.close();
                                        }
                                    }, |ui, tree| {
                                        schema_tree(ui, tree, index, ModelKind::Physical(physical_index), &physical.schema, &self.diagram.tables, physical.dbms);
                                        tree_header(ui, tree, Node::Actuals(index, physical_index), "Actual databases", Icon::Folder, true, |ui, _| {
                                            if ui.add_enabled(physical.dbms.is_some(), egui::Button::new("Add actual database...")).clicked() {
                                                connect.set(Some((index, physical_index)));
                                                ui.close();
                                            }
                                        }, |ui, tree| {
                                            for actual in &physical.actuals {
                                                let source = &actual.source;
                                                let actual_node = Node::Actual(index, physical_index, source.clone());
                                                let key = (index, source.clone());
                                                tree_header(ui, tree, actual_node.clone(), &actual_database_label(actual), Icon::Database, true, |ui, tree| {
                                                    if ui.button("Rename").clicked() {
                                                        *tree.rename = Some(Rename { node: actual_node.clone(), text: actual.name.clone(), focus: true });
                                                        ui.close();
                                                    }
                                                    if ui.add_enabled(self.explorer.worker.is_none(), egui::Button::new("Refresh")).clicked() {
                                                        *refresh.borrow_mut() = Some(key.clone());
                                                        ui.close();
                                                    }
                                                    if self.registry.get(source.dbms()).capabilities().query_tabs && ui.button("Query").clicked() {
                                                        query = Some(key.clone());
                                                        ui.close();
                                                    }
                                                }, |ui, tree| {
                                                    if let Some(error) = self.explorer.refresh_errors.get(&key) {
                                                        ui.colored_label(ui.visuals().error_fg_color, "Database refresh failed")
                                                            .on_hover_text(error);
                                                        ui.label("Saved models and SQL are still available offline.");
                                                        if ui.add_enabled(self.explorer.worker.is_none(), egui::Button::new("Retry refresh")).clicked() {
                                                            *refresh.borrow_mut() = Some(key.clone());
                                                        }
                                                    }
                                                    if let Some(schema) = self.explorer.live.get(&key) {
                                                        schema_tree(ui, tree, index, ModelKind::Actual(source.clone()), schema, &self.diagram.tables, None);
                                                    } else {
                                                        ui.label("Not loaded. Refresh to read this database.");
                                                    }
                                                });
                                            }
                                        });
                                    }, (!errors.is_empty()).then(|| errors.join("\n")).as_deref());
                                }
                            });
                        });
                    }
                });
            });
        self.explorer.width = panel.response.rect.width();
        let clicked = tree.clicked.take();
        let commit = tree.commit.take();
        let script_tables = tree.script_tables.take();
        let create_duckdb = tree.create_duckdb.take();
        let script_object = tree.script_object.take();
        let open_view = tree.open_view.take();
        let diagram_view = tree.diagram_view.take();
        if create_physical_models {
            self.explorer.create_physical_models = Some(CreatePhysicalModels {
                databases: HashSet::new(),
                mapping_preset: self.physical_model_mapping_preset.clone(),
                use_size: self.physical_model_use_size,
                error: None,
            });
            root.ctx().request_repaint();
        }
        if let Some(index) = close_model {
            if let Err(error) = self.request_close_model(index) {
                self.error = Some(error);
            }
        }
        self.show_close_model_confirmation(root.ctx());
        if let Some((model, physical)) = remove_physical {
            if let Err(error) = self.request_remove_physical_model(model, physical) {
                self.error = Some(error);
            }
        }
        if let Some((model, kind, identity)) = diagram_view {
            if let Err(error) = self.open_view_diagram_identity(model, kind, &identity) {
                self.error = Some(error);
            }
        }
        if let Some((model, kind, identity)) = open_view {
            if let Err(error) = self.open_view_definition_identity(model, kind, &identity) {
                self.error = Some(format!("Could not open view definition: {error}"));
            }
        }
        if let Some((model, kind)) = script_tables {
            if let Err(error) = self.script_tables(model, kind, root.ctx()) {
                self.error = Some(format!("Could not script tables: {error}"));
            }
        }
        if let Some((model, physical)) = create_duckdb
            && let Err(error) = self.create_duckdb_from_model(model, physical, root.ctx())
        {
            self.error = Some(format!("Could not create DuckDB database: {error}"));
        }
        if let Some((model, kind, object)) = script_object {
            if let Err(error) = self.script_object(model, kind, object) {
                self.error = Some(format!("Could not script object: {error}"));
            }
        }
        if show_full {
            self.reopen_design_tab(DesignTab::Logical);
        }
        if let Some(tab) = show_design {
            self.reopen_design_tab(tab);
        }
        if let Some((model, physical)) = show_physical {
            self.open_physical(model, physical);
        }
        if let Some((model, physical)) = show_physical_columnar {
            self.open_physical_columnar(model, physical);
        }
        if let Some((model, physical)) = generate_creation {
            if let Err(error) = self.generate_creation_text(model, physical, root.ctx()) {
                self.error = Some(format!("Could not generate creation text: {error}"));
            }
        }
        if let Some((model_index, physical_index)) = connect.get() {
            self.explorer.connect_model = Some((model_index, physical_index));
        }
        if let Some((index, source)) = query {
            if self.explorer.schema_for_source(index, &source).is_none() {
                self.explorer.queue_refresh(index, source.clone());
            }
            let id = self.queries.open_for_model(source, index);
            self.active_tab = DesignTab::Query(id);
            root.ctx().request_repaint();
        }
        self.show_connect_database(root.ctx());
        if let Some((model_index, physical_index)) = update_physical {
            if let Err(error) = self.update_physical_model_from_logical(model_index, physical_index) {
                self.error = Some(format!("Could not update physical model: {error}"));
            }
        }
        if let Some((model_index, physical_index)) = update_from_physical {
            if let Err(error) = self.update_logical_from_physical(model_index, physical_index, super::logical_update::Scope::Model) {
                self.error = Some(format!("Could not update logical from physical: {error}"));
            }
        }
        if let Some(model_index) = update_logical {
            self.explorer.logical_update_confirmation = Some(model_index);
        }
        self.show_logical_update_confirmation(root.ctx());
        if let Some((node, name)) = commit {
            match node {
                Node::Model(index) => {
                    if let Some(model) = self.diagram.models.get_mut(index) {
                        model.name = name;
                    }
                }
                Node::Actual(index, physical, source) => {
                    if let Some(actual) = self
                        .diagram
                        .models
                        .get_mut(index)
                        .and_then(|model| model.physical_models.get_mut(physical))
                        .and_then(|physical| {
                            physical
                                .actuals
                                .iter_mut()
                                .find(|actual| actual.source == source)
                        })
                    {
                        actual.name = name;
                    }
                }
                _ => {}
            }
        }
        if let Some(node) = clicked {
            if let Node::DesignTable(id) = node {
                if let Some((model, physical, columnar)) = self.active_tab.physical() {
                    if let Some(child) = self.physical_editor_mut(model, physical, columnar) {
                        child.apply_selection(HashSet::new());
                    }
                }
                if !matches!(self.active_tab, DesignTab::Logical | DesignTab::Columnar) {
                    self.reopen_design_tab(DesignTab::Logical);
                }
                self.apply_selection(HashSet::from([id]));
                self.select_row_count(&Node::DesignTable(id));
            } else {
                let physical_target = match (&node, self.active_tab) {
                    (
                        Node::Schema(model, ModelKind::Physical(physical), SchemaNode::Table(_, id)),
                        DesignTab::Physical(active_model, active_physical)
                        | DesignTab::PhysicalColumnar(active_model, active_physical),
                    ) if (*model, *physical) == (active_model, active_physical) => Some(*id),
                    _ => None,
                };
                if let Some((model, physical, columnar)) = self.active_tab.physical() {
                    if let Some(child) = self.physical_editor_mut(model, physical, columnar) {
                        child.apply_selection(physical_target.into_iter().collect());
                    }
                }
                self.apply_selection(HashSet::new());
                self.explorer.island = match &node {
                    Node::Schema(model, kind, SchemaNode::Island(members)) => Some(IslandSelection {
                        model: *model,
                        kind: kind.clone(),
                        members: members.clone(),
                    }),
                    _ => None,
                };
                self.select_row_count(&node);
                self.explorer.selection = Some(node);
                self.poll_row_count(root.ctx());
            }
        }
        if let Some(index) = refresh.into_inner() {
            if let Err(error) = self.request_model_refresh(index.0, index.1, root.ctx()) {
                self.error = Some(error);
            }
        }
        if let Some((model_index, dbms)) = add_physical {
            if self.diagram.design_model == Some(model_index) {
                if let Err(error) = self.create_physical_models_from_design(&[dbms]) {
                    self.error = Some(format!("Could not generate physical model: {error}"));
                }
            } else if let Some(model) = self.diagram.models.get_mut(model_index) {
                let options = self.dbms_creation_options.get(&dbms).cloned().unwrap_or_default();
                if let Err(error) = model.add_physical_with_creation_options(self.registry.get(dbms), &self.dbms_type_mappings, &options) {
                    self.error = Some(format!("Could not generate physical model: {error}"));
                }
            }
        }
        if add_model {
            let name = self.explorer.new_model_name.trim();
            if name.is_empty() {
                self.error = Some("Enter a name for the model.".into());
            } else {
                let model = self.design_model(name.to_owned());
                self.diagram.models.push(model);
            }
        }
    }
}

pub fn table_details(ui: &mut egui::Ui, schema: &Schema, ids: &[u64]) {
    ui.label(format!("{} tables", ids.len()));
    for table in schema.tables.iter().filter(|table| ids.contains(&table.id)) {
        ui.label(table.qualified_name());
    }
}

pub fn actual_table_id(
    schema: &Schema,
    identity: Option<&crate::diagram::TableIdentity>,
) -> Result<Option<u64>, String> {
    identity
        .map(|identity| {
            let display = crate::diagram::qualified_display_name(
                identity.schema_name.as_deref(),
                &identity.name,
            );
            let mut matches = schema.tables.iter().filter(|table| {
                table.schema_name == identity.schema_name && table.name == identity.name
            });
            let table = matches.next().ok_or_else(|| {
                format!("Table '{display}' no longer exists in the actual database.")
            })?;
            if matches.next().is_some() {
                return Err(format!(
                    "Table identity '{display}' is duplicated in the actual database."
                ));
            }
            Ok(table.id)
        })
        .transpose()
}

pub fn actual_database_label(actual: &ActualDatabase) -> String {
    match actual.source.database_name() {
        None => actual.name.clone(),
        Some(database) => {
            let endpoint = actual.source.endpoint().unwrap_or_default();
            if actual.name == database {
                endpoint
            } else {
                format!("{} — {endpoint}", actual.name)
            }
        }
    }
}

pub fn source_label(source: &DatabaseSource) -> String {
    match source.file_path() {
        Some(path) => path.display().to_string(),
        None => format!(
            "{} — {}",
            source.profile_name().unwrap_or_default(),
            source.endpoint().unwrap_or_default()
        ),
    }
}
