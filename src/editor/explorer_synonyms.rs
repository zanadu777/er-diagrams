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
        node(SchemaNode::Synonyms),
        &format!("Synonyms ({})", schema.synonyms.len()),
        Icon::Folder,
        false,
        |ui, tree| {
            if ui.button("Script synonyms").clicked() {
                tree.script_object = Some((model, kind.clone(), ObjectScript::Synonyms));
                ui.close();
            }
        },
        |ui, tree| {
            let mut entries = schema.synonyms.iter().collect::<Vec<_>>();
            entries.sort_by_cached_key(|synonym| synonym.qualified_name().to_lowercase());
            for synonym in entries {
                let name = synonym.qualified_name();
                let response = node_row(
                    ui,
                    tree,
                    &node(SchemaNode::Synonym(name.clone())),
                    &name,
                    Icon::Physical,
                );
                response.context_menu(|ui| {
                    if ui.button("Script synonym").clicked() {
                        tree.script_object =
                            Some((model, kind.clone(), ObjectScript::Synonym(name.clone())));
                        ui.close();
                    }
                });
            }
        },
    );
}

pub fn inspect(ui: &mut egui::Ui, schema: &Schema, name: Option<&str>) -> bool {
    ui.heading(if name.is_some() {
        "Synonym"
    } else {
        "Synonyms"
    });
    let mut found = false;
    for synonym in schema
        .synonyms
        .iter()
        .filter(|synonym| name.is_none_or(|name| synonym.qualified_name() == name))
    {
        found = true;
        ui.strong(synonym.qualified_name());
        ui.label(format!("Target: {}", synonym.base_object_name));
        let scope = match (&synonym.server, &synonym.database) {
            (Some(server), Some(database)) => {
                format!("Linked server {server}, database {database}")
            }
            (None, Some(database)) => format!("Database {database}"),
            _ => "Current database".into(),
        };
        ui.label(scope);
    }
    if !found && name.is_none() {
        ui.label("No imported synonyms.");
    }
    found || name.is_none()
}
