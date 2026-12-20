use super::{Icon, ModelKind, Node, SchemaNode, TreeState, node_row, tree_header};
use crate::ddl::object_script::ObjectScript;
use crate::diagram::{Table, models::Schema};
use eframe::egui;

pub fn folder(
    ui: &mut egui::Ui,
    tree: &mut TreeState<'_>,
    model: usize,
    kind: &ModelKind,
    tables: &[Table],
    table_id: Option<u64>,
) {
    let count = tables.iter().map(count).sum::<usize>();
    let node = |part| Node::Schema(model, kind.clone(), part);
    tree_header(
        ui,
        tree,
        node(SchemaNode::Indexes(table_id)),
        &format!("Indexes ({count})"),
        Icon::Folder,
        false,
        |ui, tree| {
            if ui.button("Script indexes").clicked() {
                tree.script_object = Some((model, kind.clone(), ObjectScript::Indexes(table_id)));
                ui.close();
            }
        },
        |ui, tree| {
            let mut entries = Vec::new();
            for table in tables {
                if let Some(metadata) = &table.native {
                    for index in &metadata.indexes {
                        entries.push((table, Some(index.name.as_str()), index.name.as_str()));
                    }
                    if metadata.fulltext.is_some() {
                        entries.push((table, None, "Full-text"));
                    }
                }
            }
            entries.sort_by_cached_key(|(table, _, name)| {
                (name.to_lowercase(), table.name.to_lowercase())
            });
            for (table, name, label) in entries {
                let title = if table_id.is_some() {
                    label.to_owned()
                } else {
                    format!("{label} ({})", table.qualified_name())
                };
                let response = node_row(
                    ui,
                    tree,
                    &node(SchemaNode::Index(table.id, name.map(str::to_owned))),
                    &title,
                    Icon::Physical,
                );
                response.context_menu(|ui| {
                    if ui.button("Script index").clicked() {
                        tree.script_object = Some((
                            model,
                            kind.clone(),
                            ObjectScript::Index(table.id, name.map(str::to_owned)),
                        ));
                        ui.close();
                    }
                });
            }
        },
    );
}

pub fn count(table: &Table) -> usize {
    table.native.as_ref().map_or(0, |metadata| {
        metadata.indexes.len() + usize::from(metadata.fulltext.is_some())
    })
}

pub fn inspect_folder(ui: &mut egui::Ui, schema: &Schema, table_id: Option<u64>) {
    ui.heading("Indexes");
    for table in schema
        .tables
        .iter()
        .filter(|table| table_id.is_none_or(|id| table.id == id))
    {
        if let Some(metadata) = &table.native {
            ui.strong(table.qualified_name());
            for index in &metadata.indexes {
                ui.label(&index.name);
            }
            if metadata.fulltext.is_some() {
                ui.label("Full-text");
            }
        }
    }
    ui.label("Select an index to inspect its definition.");
}

pub fn inspect_index(
    ui: &mut egui::Ui,
    schema: &Schema,
    table_id: u64,
    name: Option<&str>,
) -> bool {
    let Some(table) = schema.tables.iter().find(|table| table.id == table_id) else {
        return false;
    };
    let Some(metadata) = &table.native else {
        return false;
    };
    if !match name {
        Some(name) => metadata.indexes.iter().any(|index| index.name == name),
        None => metadata.fulltext.is_some(),
    } {
        return false;
    }
    ui.label(format!("Table: {}", table.qualified_name()));
    super::super::table_details::indexes::show_selected(ui, table, name);
    true
}
