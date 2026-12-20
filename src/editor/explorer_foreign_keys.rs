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
                metadata.foreign_keys.values().map(move |key| (table, key))
            })
        })
        .collect::<Vec<_>>();
    entries.sort_by_cached_key(|(table, key)| (key.name.to_lowercase(), table.name.to_lowercase()));
    let node = |part| Node::Schema(model, kind.clone(), part);
    tree_header(
        ui,
        tree,
        node(SchemaNode::ForeignKeys(table_id)),
        &format!("Foreign keys ({})", entries.len()),
        Icon::Folder,
        false,
        |ui, tree| {
            if ui.button("Script foreign keys").clicked() {
                tree.script_object =
                    Some((model, kind.clone(), ObjectScript::ForeignKeys(table_id)));
                ui.close();
            }
        },
        |ui, tree| {
            for (table, key) in entries {
                let title = if table_id.is_some() {
                    key.name.clone()
                } else {
                    format!("{} ({})", key.name, table.qualified_name())
                };
                let response = node_row(
                    ui,
                    tree,
                    &node(SchemaNode::ForeignKey(table.id, key.name.clone())),
                    &title,
                    Icon::Physical,
                );
                response.context_menu(|ui| {
                    if ui.button("Script foreign key").clicked() {
                        tree.script_object = Some((
                            model,
                            kind.clone(),
                            ObjectScript::ForeignKey(table.id, key.name.clone()),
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
        "Foreign key"
    } else {
        "Foreign keys"
    });
    let mut found = false;
    for table in schema
        .tables
        .iter()
        .filter(|table| table_id.is_none_or(|id| table.id == id))
    {
        if let Some(metadata) = &table.native {
            for (group, key) in metadata
                .foreign_keys
                .iter()
                .filter(|(_, key)| name.is_none_or(|name| key.name == name))
            {
                found = true;
                ui.strong(&key.name);
                ui.label(format!("Table: {}", table.qualified_name()));
                let mut links = schema
                    .relationships
                    .iter()
                    .filter(|link| {
                        link.from_table == table.id
                            && link
                                .foreign_key
                                .as_ref()
                                .is_some_and(|part| part.group == *group)
                    })
                    .collect::<Vec<_>>();
                links.sort_by_key(|link| link.foreign_key.as_ref().map(|part| part.ordinal));
                if links.is_empty() {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        "Missing column mappings; refresh the database.",
                    );
                }
                for link in links {
                    let source = table
                        .columns
                        .iter()
                        .find(|column| column.id == link.from_column);
                    let target = schema.tables.iter().find(|table| table.id == link.to_table);
                    let column = target.and_then(|table| {
                        table
                            .columns
                            .iter()
                            .find(|column| column.id == link.to_column)
                    });
                    match (source, target, column) {
                        (Some(source), Some(target), Some(column)) => {
                            ui.label(format!(
                                "{} -> {}.{}",
                                source.name, target.name, column.name
                            ));
                        }
                        _ => {
                            ui.colored_label(
                                ui.visuals().error_fg_color,
                                "Missing table or column in foreign-key mapping.",
                            );
                        }
                    }
                }
                ui.label(format!(
                    "On delete: {} | On update: {}",
                    key.delete_action.replace('_', " "),
                    key.update_action.replace('_', " ")
                ));
                if matches!(metadata.dialect.as_str(), "turso" | "libsql") {
                    ui.label("Declared; enforcement depends on the database connection.");
                } else {
                    ui.label(if key.disabled { "Disabled" } else { "Enabled" });
                    ui.label(if key.untrusted {
                        "Not trusted"
                    } else {
                        "Trusted"
                    });
                }
                if key.not_for_replication {
                    ui.label("Not for replication");
                }
            }
        }
    }
    if !found && name.is_none() {
        ui.label("No imported foreign keys.");
    }
    found || name.is_none()
}
