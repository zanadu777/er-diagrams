pub use super::table_details::controls::{length_editor, logical_type_selector};
use super::table_details::{TableDetails, TableDetailsConfig, TableEdit, TypeRules};
use super::*;

impl Editor {
    pub fn apply_logical_table_edits(&mut self, model: usize, table_id: u64, edits: Vec<TableEdit>) {
        for edit in edits {
            let Some(target) = self.diagram.models.get_mut(model) else {
                self.error = Some("The logical model no longer exists.".into());
                return;
            };
            if matches!(edit, TableEdit::DeleteTable) {
                if !target.logical.tables.iter().any(|table| table.id == table_id) {
                    self.error = Some("The logical table no longer exists.".into());
                } else if self.pending_delete.is_none() {
                    self.pending_delete = Some(HashSet::from([table_id]));
                    self.pending_delete_logical_model = Some(model);
                }
                return;
            }
            if let Err(error) = edit.apply_to_schema(&mut target.logical, table_id, "TEXT") {
                self.error = Some(error);
                return;
            }
        }
    }

    pub fn inspector(&mut self, ui: &mut egui::Ui) {
        let physical_target = match (&self.explorer.selection, self.active_tab) {
            (
                Some(explorer::Node::Schema(
                    model,
                    explorer::ModelKind::Physical(physical),
                    explorer::SchemaNode::Table(_, id),
                )),
                _,
            ) => Some((*model, *physical, Some(*id))),
            (None, DesignTab::Physical(model, physical) | DesignTab::PhysicalColumnar(model, physical)) => Some((model, physical, None)),
            _ => None,
        };
        if let Some((model, physical, table)) = physical_target {
            let columnar = self.active_tab == DesignTab::PhysicalColumnar(model, physical);
            self.ensure_physical_editor(model, physical, columnar);
            if let Some(model) = self.diagram.models.get(model) {
                ui.label(format!("Model: {}", model.name));
                if self.active_tab.physical().is_none() {
                    ui.label("Showing the explorer's physical selection, not the logical canvas.");
                }
            }
            let editors = if columnar { &mut self.physical_columnar_editors } else { &mut self.physical_editors };
            if let Some(child) = editors.get_mut(&(model, physical)) {
                if let Some(table) = table
                    && child.selected != Some(table)
                {
                    child.apply_selection(HashSet::from([table]));
                }
                ui.push_id(("physical_table", model, physical), |ui| {
                    child.inspector(ui)
                });
            }
            self.sync_physical_editor(model, physical, columnar);
            return;
        }
        if self.explorer_inspector(ui) {
            return;
        }
        let types = if self.native_types {
            TypeRules::Native(self.physical_dbms.map(|dbms| self.registry.get(dbms) as &dyn crate::dbms::Dialect))
        } else {
            TypeRules::Logical(crate::logical_types::TYPES)
        };
        ui.label(match types {
            TypeRules::Logical(_) => "Logical model (database-independent)".to_owned(),
            TypeRules::Native(Some(dialect)) => format!("Physical design ({})", dialect.label()),
            TypeRules::Native(None) => "Physical design (native types)".to_owned(),
        });
        if let Some(id) = self.selected_relationship {
            if let Some(link) = self.diagram.relationships.iter().find(|link| link.id == id) {
                ui.heading("Relationship");
                let group = crate::diagram::composite_relationship_groups(&self.diagram.tables, &self.diagram.relationships)
                    .into_iter().find(|group| group.iter().any(|member| member.id == id));
                let mut changed = None;
                if let Some(group) = &group {
                    for member in group {
                        ui.label(format!("{} -> {}",
                            column_label(&self.diagram, member.from_table, member.from_column),
                            column_label(&self.diagram, member.to_table, member.to_column)));
                    }
                    let mut multiple = group.iter().any(|member|
                        member.foreign_key.as_ref().is_some_and(|part| part.show_multiple_connectors));
                    if ui.checkbox(&mut multiple, "Show multiple connectors").changed() {
                        changed = Some(TableEdit::SetMultipleConnectors { relationship: id, enabled: multiple });
                    }
                } else {
                    ui.label(format!(
                        "{} -> {}",
                        column_label(&self.diagram, link.from_table, link.from_column),
                        column_label(&self.diagram, link.to_table, link.to_column)
                    ));
                }
                ui.separator();
                relationship_table(
                    ui,
                    &self.diagram,
                    link.to_table,
                    link.to_column,
                    "Referenced table",
                    types,
                    self.identifier_quoting,
                );
                ui.separator();
                relationship_table(
                    ui,
                    &self.diagram,
                    link.from_table,
                    link.from_column,
                    "Referencing table",
                    types,
                    self.identifier_quoting,
                );
                let table_id = link.from_table;
                if let Some(edit) = changed {
                    self.apply_table_edits(table_id, vec![edit]);
                }
                return;
            }
            self.selected_relationship = None;
        }
        let Some(table_id) = self.selected else {
            ui.heading("Table");
            if self.selected_tables.len() > 1 {
                ui.label(format!(
                    "{} tables selected. Drag a selected table to move the group.",
                    self.selected_tables.len()
                ));
            } else {
                ui.label("Select a table on the canvas to edit it.");
            }
            return;
        };
        let Some(table) = self
            .diagram
            .tables
            .iter()
            .find(|table| table.id == table_id)
        else {
            self.selected = None;
            return;
        };
        let config = TableDetailsConfig {
            id: ui.scope_id().with(("table_details", table_id)),
            types,
            logical_table: super::physical_update::logical_table(
                table, &self.physical_logical_tables, &self.physical_logical_table_sources),
            identifier_quoting: self.identifier_quoting,
            editable: true,
            show_header: true,
            name_suffix: None,
            show_relationships: true,
            linked_column: None,
            selected_column: self.selected_column.and_then(|(selected_table, column)|
                (selected_table == table_id).then_some(column)),
            selected_columns: Some(&self.selected_columns),
            depth: super::graph_cache::GraphCache::get(ui.ctx(), ui.scope_id().with("inspector_graph"),
                &self.diagram.tables, &self.diagram.relationships).depths.get(&table_id).copied(),
        };
        let edits = TableDetails {
            table,
            tables: &self.diagram.tables,
            relationships: &self.diagram.relationships,
            config,
        }
        .show(ui);
        self.apply_table_edits(table_id, edits);
    }

    pub fn apply_table_edits(&mut self, table_id: u64, edits: Vec<TableEdit>) {
        let default_type = self.physical_dbms
            .map_or("TEXT", |dbms| self.registry.get(dbms).default_column_type());
        for edit in edits {
            if matches!(edit, TableEdit::DeleteTable) {
                self.request_delete();
                break;
            }
            if let Err(error) = edit.apply(&mut self.diagram, table_id, default_type) {
                self.error = Some(error);
                break;
            }
        }
    }
}

pub fn relationship_table(
    ui: &mut egui::Ui,
    diagram: &Diagram,
    table_id: u64,
    linked_column: u64,
    heading: &str,
    types: TypeRules<'_>,
    identifier_quoting: crate::ddl::identifier_quoting::IdentifierQuoting,
) {
    let Some(table) = diagram.tables.iter().find(|table| table.id == table_id) else {
        return;
    };
    ui.heading(heading);
    ui.strong(&table.name);
    TableDetails {
        table,
        tables: &diagram.tables,
        relationships: &diagram.relationships,
        config: TableDetailsConfig {
            id: ui
                .scope_id()
                .with(("relationship_table", heading, table_id)),
            types,
            logical_table: None,
            identifier_quoting,
            editable: false,
            show_header: false,
            name_suffix: None,
            show_relationships: false,
            linked_column: Some(linked_column),
            selected_column: None,
            selected_columns: None,
            depth: None,
        },
    }
    .show(ui);
}

pub fn column_grid(
    ui: &mut egui::Ui,
    table: &mut Table,
    relationships: &[Relationship],
) -> (Option<u64>, f32, f32) {
    let mut edits = Vec::new();
    let mut errors = Vec::new();
    let config = TableDetailsConfig {
        id: ui.scope_id().with(("column_grid", table.id)),
        types: TypeRules::Logical(crate::logical_types::TYPES),
        logical_table: None,
        identifier_quoting: Default::default(),
        editable: true,
        show_header: false,
        name_suffix: None,
        show_relationships: false,
        linked_column: None,
        selected_column: None,
        selected_columns: None,
        depth: None,
    };
    let output = egui::ScrollArea::horizontal()
        .id_salt("column_grid_scroll")
        .show(ui, |ui| {
            TableDetails {
                table,
                tables: &[],
                relationships,
                config,
            }
            .columns_and_errors(ui, &mut edits, &mut errors);
        });
    TableDetails::show_column_errors(ui, &errors);
    let mut remove = None;
    for edit in edits {
        match edit {
            TableEdit::UpdateColumn(column) => {
                if let Some(target) = table
                    .columns
                    .iter_mut()
                    .find(|target| target.id == column.id)
                {
                    *target = column;
                }
            }
            TableEdit::RemoveColumn(id) => remove = Some(id),
            _ => {}
        }
    }
    (remove, output.content_size.x, output.inner_rect.width())
}

pub fn inspector_content_width(ctx: &egui::Context) -> f32 {
    let mut diagram = Diagram::new();
    // Measure both the text length editor and the combined PK/FK marker.
    let table_id = diagram.add_table();
    let column_id = diagram.id();
    let relationship_id = diagram.id();
    let table = &mut diagram.tables[0];
    let key_id = table.columns[0].id;
    let mut text_column = table.columns[0].clone();
    text_column.id = column_id;
    text_column.data_type = "TEXT".into();
    text_column.primary_key = false;
    table.columns.push(text_column);
    diagram.relationships.push(Relationship {
        id: relationship_id,
        from_table: table_id,
        from_column: key_id,
        to_table: table_id,
        to_column: column_id,
        foreign_key: None,
    });
    let mut ui = egui::Ui::new(
        ctx.clone(),
        egui::Id::unique("inspector_measurement"),
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(Pos2::ZERO, Vec2::new(2000.0, 1000.0)))
            .invisible(),
    );
    let (_, width, _) =
        column_grid(&mut ui, &mut diagram.tables[0], &diagram.relationships);
    let panel_margin = egui::Frame::side_top_panel(ui.style()).inner_margin.sum().x;
    (width + panel_margin + ui.spacing().scroll.bar_width + 4.0).ceil()
}

pub fn column_label(diagram: &Diagram, table_id: u64, column_id: u64) -> String {
    let table = diagram.tables.iter().find(|table| table.id == table_id);
    let column = table.and_then(|table| table.columns.iter().find(|column| column.id == column_id));
    match (table, column) {
        (Some(table), Some(column)) => format!("{}.{}", table.name, column.name),
        _ => "Invalid column".into(),
    }
}
