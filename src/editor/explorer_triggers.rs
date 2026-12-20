use super::{Icon, ModelKind, Node, SchemaNode, TreeState, node_row, tree_header};
use crate::{
    ddl::object_script::ObjectScript,
    diagram::{Table, TableIdentity, models::Schema},
};
use eframe::egui;

pub fn actual_object(
    schema: &Schema,
    table: Option<&TableIdentity>,
    name: Option<&str>,
) -> Result<ObjectScript, String> {
    let id = super::actual_table_id(schema, table)?;
    match name {
        Some(name) => Ok(ObjectScript::Trigger(
            id.ok_or("A trigger requires its table.")?,
            name.into(),
        )),
        None => Ok(ObjectScript::Triggers(id)),
    }
}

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
                metadata
                    .triggers
                    .iter()
                    .map(move |trigger| (table, trigger))
            })
        })
        .collect::<Vec<_>>();
    entries.sort_by_cached_key(|(table, trigger)| {
        (
            trigger.schema.to_lowercase(),
            trigger.name.to_lowercase(),
            table.name.to_lowercase(),
        )
    });
    let node = |part| Node::Schema(model, kind.clone(), part);
    tree_header(
        ui,
        tree,
        node(SchemaNode::Triggers(table_id)),
        &format!("Triggers ({})", entries.len()),
        Icon::Folder,
        false,
        |ui, tree| {
            if ui.button("Script triggers").clicked() {
                tree.script_object = Some((model, kind.clone(), ObjectScript::Triggers(table_id)));
                ui.close();
            }
        },
        |ui, tree| {
            for (table, trigger) in entries {
                let name = trigger_name(trigger);
                let title = if table_id.is_some() {
                    name.clone()
                } else {
                    format!("{name} ({})", table.qualified_name())
                };
                let response = node_row(
                    ui,
                    tree,
                    &node(SchemaNode::Trigger(table.id, name.clone())),
                    &title,
                    Icon::Physical,
                );
                response.context_menu(|ui| {
                    if ui.button("Script trigger").clicked() {
                        tree.script_object =
                            Some((model, kind.clone(), ObjectScript::Trigger(table.id, name)));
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
        "Table trigger"
    } else {
        "Table triggers"
    });
    let mut found = false;
    for table in schema
        .tables
        .iter()
        .filter(|table| table_id.is_none_or(|id| table.id == id))
    {
        if let Some(metadata) = &table.native {
            for trigger in metadata
                .triggers
                .iter()
                .filter(|trigger| name.is_none_or(|name| trigger_name(trigger) == name))
            {
                found = true;
                ui.strong(trigger_name(trigger));
                ui.label(format!("Table: {}", table.qualified_name()));
                ui.label(if trigger.disabled {
                    "Disabled"
                } else {
                    "Enabled"
                });
                for (event, order) in &trigger.orders {
                    ui.label(format!("{event}: {order}"));
                }
                match &trigger.sql {
                    Some(sql) => {
                        egui::ScrollArea::both()
                            .id_salt(("trigger_definition", table.id, &trigger.name))
                            .max_height(250.0)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(egui::RichText::new(sql).monospace())
                                        .selectable(true),
                                );
                            });
                    }
                    None => {
                        ui.colored_label(
                            ui.visuals().error_fg_color,
                            "Encrypted, CLR-based or inaccessible definition.",
                        );
                    }
                }
            }
        }
    }
    if !found && name.is_none() {
        ui.label("No imported table triggers. Refresh older snapshots to load them.");
    }
    found || name.is_none()
}

fn trigger_name(trigger: &crate::ddl::metadata::TriggerDefinition) -> String {
    if trigger.schema.is_empty() {
        trigger.name.clone()
    } else {
        format!("{}.{}", trigger.schema, trigger.name)
    }
}
