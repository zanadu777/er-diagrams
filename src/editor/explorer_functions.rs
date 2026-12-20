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
        node(SchemaNode::Functions),
        &format!("Functions ({})", schema.functions.len()),
        Icon::Folder,
        false,
        |ui, tree| {
            if ui.button("Script functions").clicked() {
                tree.script_object = Some((model, kind.clone(), ObjectScript::Functions));
                ui.close();
            }
        },
        |ui, tree| {
            let mut entries = schema.functions.iter().collect::<Vec<_>>();
            entries.sort_by_cached_key(|function| function.qualified_name().to_lowercase());
            for function in entries {
                let name = function.qualified_name();
                let response = node_row(
                    ui,
                    tree,
                    &node(SchemaNode::Function(name.clone())),
                    &name,
                    Icon::Physical,
                );
                response.context_menu(|ui| {
                    if ui.button("Script function").clicked() {
                        tree.script_object =
                            Some((model, kind.clone(), ObjectScript::Function(name.clone())));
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
        "Function"
    } else {
        "Functions"
    });
    let mut found = false;
    for function in schema
        .functions
        .iter()
        .filter(|function| name.is_none_or(|name| function.qualified_name() == name))
    {
        found = true;
        ui.strong(function.qualified_name());
        match dialect.module_settings(function.ansi, function.quoted) {
            Some(settings) => ui.label(format!("Type: {}; {settings}", function.kind_label())),
            None => ui.label(format!("Type: {}", function.kind_label())),
        };
        for error in &function.unsupported {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        if let Some(sql) = &function.sql {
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
        ui.label("No imported functions.");
    }
    found || name.is_none()
}
