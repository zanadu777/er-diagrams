use super::{Icon, ModelKind, Node, SchemaNode, TreeState, node_row, tree_header};
use crate::{
    ddl::object_script::ObjectScript,
    diagram::{Table, TableIdentity, models::Schema},
};
use eframe::egui;

pub struct ScriptWorker {
    pub model: usize,
    pub source: crate::diagram::models::DatabaseSource,
    pub title: String,
    pub receiver: std::sync::mpsc::Receiver<Result<(Schema, String), String>>,
}

pub fn actual_object(
    schema: &Schema,
    table: Option<&TableIdentity>,
    name: Option<&str>,
) -> Result<ObjectScript, String> {
    let id = super::actual_table_id(schema, table)?;
    match name {
        Some(name) => Ok(ObjectScript::Key(
            id.ok_or("A key constraint requires its table.")?,
            name.into(),
        )),
        None => Ok(ObjectScript::Keys(id)),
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
                    .indexes
                    .iter()
                    .filter(|index| index.primary || index.constraint)
                    .map(move |index| (table, index))
            })
        })
        .collect::<Vec<_>>();
    entries.sort_by_cached_key(|(table, index)| {
        (index.name.to_lowercase(), table.name.to_lowercase())
    });
    let node = |part| Node::Schema(model, kind.clone(), part);
    tree_header(
        ui,
        tree,
        node(SchemaNode::Keys(table_id)),
        &format!("Key constraints ({})", entries.len()),
        Icon::Folder,
        false,
        |ui, tree| {
            if ui.button("Script key constraints").clicked() {
                tree.script_object = Some((model, kind.clone(), ObjectScript::Keys(table_id)));
                ui.close();
            }
        },
        |ui, tree| {
            for (table, index) in entries {
                let title = if table_id.is_some() {
                    index.name.clone()
                } else {
                    format!("{} ({})", index.name, table.qualified_name())
                };
                let response = node_row(
                    ui,
                    tree,
                    &node(SchemaNode::Key(table.id, index.name.clone())),
                    &title,
                    Icon::Physical,
                );
                response.context_menu(|ui| {
                    if ui.button("Script key constraint").clicked() {
                        tree.script_object = Some((
                            model,
                            kind.clone(),
                            ObjectScript::Key(table.id, index.name.clone()),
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
        "Key constraint"
    } else {
        "Key constraints"
    });
    let mut found = false;
    for table in schema
        .tables
        .iter()
        .filter(|table| table_id.is_none_or(|id| table.id == id))
    {
        if let Some(metadata) = &table.native {
            for index in metadata.indexes.iter().filter(|index| {
                (index.primary || index.constraint) && name.is_none_or(|name| index.name == name)
            }) {
                found = true;
                ui.strong(&index.name);
                ui.label(format!("Table: {}", table.qualified_name()));
                ui.label(if index.primary {
                    "PRIMARY KEY"
                } else if index.unique {
                    "UNIQUE"
                } else {
                    "EXCLUDE"
                });
                super::indexes::inspect_index(ui, schema, table.id, Some(&index.name));
            }
        }
    }
    if !found && name.is_none() {
        ui.label("No imported key constraints.");
    }
    found || name.is_none()
}
