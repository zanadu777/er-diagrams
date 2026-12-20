use super::{Icon, ModelKind, Node, SchemaNode, TreeState, node_row, tree_header};
use crate::{
    ddl::object_script::ObjectScript,
    diagram::{Table, models::Schema},
};
use eframe::egui;

pub fn folder(
    ui: &mut egui::Ui,
    tree: &mut TreeState<'_>,
    model: usize,
    kind: &ModelKind,
    tables: &[Table],
    table_id: Option<u64>,
) {
    let mut entries = tables
        .iter()
        .flat_map(|table| {
            table.native.iter().flat_map(move |metadata| {
                metadata.columns.iter().filter_map(move |(column, extra)| {
                    extra
                        .default
                        .as_ref()
                        .map(|(name, _)| (table, column, name))
                })
            })
        })
        .collect::<Vec<_>>();
    entries.sort_by_cached_key(|(table, _, name)| (name.to_lowercase(), table.name.to_lowercase()));
    let node = |part| Node::Schema(model, kind.clone(), part);
    tree_header(
        ui,
        tree,
        node(SchemaNode::Defaults(table_id)),
        &format!("Default constraints ({})", entries.len()),
        Icon::Folder,
        false,
        |ui, tree| {
            if ui.button("Script default constraints").clicked() {
                tree.script_object = Some((model, kind.clone(), ObjectScript::Defaults(table_id)));
                ui.close();
            }
        },
        |ui, tree| {
            for (table, column, name) in entries {
                let title = if table_id.is_some() {
                    name.clone()
                } else {
                    format!("{name} ({})", table.qualified_name())
                };
                let response = node_row(
                    ui,
                    tree,
                    &node(SchemaNode::Default(table.id, name.clone())),
                    &title,
                    Icon::Physical,
                );
                response.clone().on_hover_text(format!("Column: {column}"));
                response.context_menu(|ui| {
                    if ui.button("Script default constraint").clicked() {
                        tree.script_object = Some((
                            model,
                            kind.clone(),
                            ObjectScript::Default(table.id, name.clone()),
                        ));
                        ui.close();
                    }
                });
            }
        },
    );
}

pub fn inspect(
    ui: &mut egui::Ui,
    schema: &Schema,
    table_id: Option<u64>,
    name: Option<&str>,
) -> bool {
    ui.heading(if name.is_some() {
        "Default constraint"
    } else {
        "Default constraints"
    });
    let mut found = false;
    for table in schema
        .tables
        .iter()
        .filter(|table| table_id.is_none_or(|id| table.id == id))
    {
        if let Some(metadata) = &table.native {
            for (original, extra) in &metadata.columns {
                if let Some((constraint, expression)) = extra
                    .default
                    .as_ref()
                    .filter(|(candidate, _)| name.is_none_or(|name| candidate == name))
                {
                    found = true;
                    ui.strong(constraint);
                    ui.label(format!("Table: {}", table.qualified_name()));
                    match crate::ddl::metadata::current_column(table, original) {
                        Ok(column) => {
                            ui.label(format!("Column: {}", column.name));
                        }
                        Err(error) => {
                            ui.colored_label(ui.visuals().error_fg_color, error);
                        }
                    }
                    ui.monospace(expression);
                }
            }
        }
    }
    if !found && name.is_none() {
        ui.label("No imported default constraints.");
    }
    found || name.is_none()
}
