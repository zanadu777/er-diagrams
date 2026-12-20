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
        node(SchemaNode::Sequences),
        &format!("Sequences ({})", schema.sequences.len()),
        Icon::Folder,
        false,
        |ui, tree| {
            if ui.button("Script sequences").clicked() {
                tree.script_object = Some((model, kind.clone(), ObjectScript::Sequences));
                ui.close();
            }
        },
        |ui, tree| {
            let mut entries = schema.sequences.iter().collect::<Vec<_>>();
            entries.sort_by_cached_key(|sequence| sequence.qualified_name().to_lowercase());
            for sequence in entries {
                let name = sequence.qualified_name();
                let response = node_row(
                    ui,
                    tree,
                    &node(SchemaNode::Sequence(name.clone())),
                    &name,
                    Icon::Physical,
                );
                response.context_menu(|ui| {
                    if ui.button("Script sequence").clicked() {
                        tree.script_object =
                            Some((model, kind.clone(), ObjectScript::Sequence(name.clone())));
                        ui.close();
                    }
                });
            }
        },
    );
}

pub fn inspect(ui: &mut egui::Ui, schema: &Schema, name: Option<&str>) -> bool {
    ui.heading(if name.is_some() {
        "Sequence"
    } else {
        "Sequences"
    });
    let mut found = false;
    for sequence in schema
        .sequences
        .iter()
        .filter(|sequence| name.is_none_or(|name| sequence.qualified_name() == name))
    {
        found = true;
        ui.strong(sequence.qualified_name());
        if !sequence.unsupported.is_empty() {
            ui.label(format!(
                "Definition unavailable: {}",
                sequence.unsupported.join("; ")
            ));
            continue;
        }
        ui.label(format!("Type: {}", sequence.data_type));
        ui.label(format!(
            "Configured start: {}; increment: {}",
            sequence.start, sequence.increment
        ));
        ui.label(format!(
            "Range: {} to {}",
            sequence.minimum, sequence.maximum
        ));
        ui.label(if sequence.cycle { "CYCLE" } else { "NO CYCLE" });
        ui.label(
            sequence
                .cache
                .as_ref()
                .map_or_else(|| "NO CACHE".into(), |size| format!("CACHE {size}")),
        );
    }
    if !found && name.is_none() {
        ui.label("No imported sequences.");
    }
    found || name.is_none()
}
