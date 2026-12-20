use super::{Icon, ModelKind, Node, SchemaNode, TreeState, node_row, tree_header};
use crate::{ddl::object_script::ObjectScript, diagram::models::Schema};
use eframe::egui;

pub fn folder(
    ui: &mut egui::Ui,
    tree: &mut TreeState<'_>,
    model: usize,
    kind: &ModelKind,
    schema: &Schema,
) {
    let node = |part| Node::Schema(model, kind.clone(), part);
    tree_header(
        ui,
        tree,
        node(SchemaNode::Procedures),
        &format!("Stored procedures ({})", schema.procedures.len()),
        Icon::Folder,
        false,
        |ui, tree| {
            if ui.button("Script stored procedures").clicked() {
                tree.script_object = Some((model, kind.clone(), ObjectScript::Procedures));
                ui.close();
            }
        },
        |ui, tree| {
            let mut entries = schema.procedures.iter().collect::<Vec<_>>();
            entries.sort_by_cached_key(|procedure| procedure.qualified_name().to_lowercase());
            for procedure in entries {
                let name = procedure.qualified_name();
                let response = node_row(
                    ui,
                    tree,
                    &node(SchemaNode::Procedure(name.clone())),
                    &name,
                    Icon::Physical,
                );
                response.context_menu(|ui| {
                    if ui.button("Script stored procedure").clicked() {
                        tree.script_object =
                            Some((model, kind.clone(), ObjectScript::Procedure(name.clone())));
                        ui.close();
                    }
                });
            }
        },
    );
}

pub fn inspect(
    ui: &mut egui::Ui,
    dialect: &dyn crate::dbms::Dialect,
    schema: &Schema,
    name: Option<&str>,
) -> bool {
    ui.heading(if name.is_some() {
        "Stored procedure"
    } else {
        "Stored procedures"
    });
    let mut found = false;
    for procedure in schema
        .procedures
        .iter()
        .filter(|procedure| name.is_none_or(|name| procedure.qualified_name() == name))
    {
        found = true;
        ui.strong(procedure.qualified_name());
        if let Some(settings) = dialect.module_settings(procedure.ansi, procedure.quoted) {
            ui.label(settings);
        }
        if procedure.startup {
            ui.label(format!("Runs at {} startup.", dialect.label()));
        }
        for error in &procedure.unsupported {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        if let Some(sql) = &procedure.sql {
            ui.monospace(sql);
        } else {
            let hint = dialect
                .definition_access_hint()
                .map(|hint| format!(" {hint}"))
                .unwrap_or_default();
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Definition unavailable.{hint}"),
            );
        }
    }
    if !found && name.is_none() {
        ui.label("No imported stored procedures.");
    }
    found || name.is_none()
}
