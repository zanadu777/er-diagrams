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
            table
                .native
                .iter()
                .flat_map(move |metadata| metadata.checks.iter().map(move |check| (table, check)))
        })
        .collect::<Vec<_>>();
    entries.sort_by_cached_key(|(table, check)| {
        (check.name.to_lowercase(), table.name.to_lowercase())
    });
    let node = |part| Node::Schema(model, kind.clone(), part);
    tree_header(
        ui,
        tree,
        node(SchemaNode::Checks(table_id)),
        &format!("Check constraints ({})", entries.len()),
        Icon::Folder,
        false,
        |ui, tree| {
            if ui.button("Script check constraints").clicked() {
                tree.script_object = Some((model, kind.clone(), ObjectScript::Checks(table_id)));
                ui.close();
            }
        },
        |ui, tree| {
            for (table, check) in entries {
                let title = if table_id.is_some() {
                    check.name.clone()
                } else {
                    format!("{} ({})", check.name, table.qualified_name())
                };
                let response = node_row(
                    ui,
                    tree,
                    &node(SchemaNode::Check(table.id, check.name.clone())),
                    &title,
                    Icon::Physical,
                );
                response.context_menu(|ui| {
                    if ui.button("Script check constraint").clicked() {
                        tree.script_object = Some((
                            model,
                            kind.clone(),
                            ObjectScript::Check(table.id, check.name.clone()),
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
        "Check constraint"
    } else {
        "Check constraints"
    });
    let mut found = false;
    for table in schema
        .tables
        .iter()
        .filter(|table| table_id.is_none_or(|id| table.id == id))
    {
        if let Some(metadata) = &table.native {
            for check in metadata
                .checks
                .iter()
                .filter(|check| name.is_none_or(|name| check.name == name))
            {
                found = true;
                ui.strong(&check.name);
                ui.label(format!("Table: {}", table.qualified_name()));
                ui.monospace(&check.expression);
                ui.label(if check.disabled {
                    "Disabled"
                } else {
                    "Enabled"
                });
                ui.label(if check.untrusted {
                    "Not trusted"
                } else {
                    "Trusted"
                });
                if check.not_for_replication {
                    ui.label("Not for replication");
                }
            }
        }
    }
    if !found && name.is_none() {
        ui.label("No imported check constraints.");
    }
    found || name.is_none()
}
