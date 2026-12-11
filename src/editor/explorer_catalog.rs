use super::{Icon, ModelKind, Node, SchemaNode, TreeState, node_row, tree_header};
use crate::{ddl::{metadata::{CatalogKind, DatabaseCatalog}, object_script::ObjectScript}, diagram::models::Schema};
use eframe::egui;

pub fn folders(ui: &mut egui::Ui, tree: &mut TreeState<'_>, model: usize, kind: &ModelKind, schema: &Schema) {
    for catalog in CatalogKind::ALL {
        folder(ui, tree, model, kind, &schema.catalog, catalog);
    }
}

fn folder(ui: &mut egui::Ui, tree: &mut TreeState<'_>, model: usize, kind: &ModelKind, catalog: &DatabaseCatalog, object: CatalogKind) {
    let node = |name| Node::Schema(model, kind.clone(), SchemaNode::Catalog(object, name));
    let names = catalog.names(object);
    if names.is_empty() {
        return;
    }
    tree_header(ui, tree, node(None), &format!("{} ({})", object.folder(), names.len()), Icon::Folder, false, |ui, tree| {
        if ui.button(format!("Script {}", object.folder().to_lowercase())).clicked() {
            tree.script_object = Some((model, kind.clone(), ObjectScript::Catalog(object, None)));
            ui.close();
        }
    }, |ui, tree| {
        for name in names {
            let response = node_row(ui, tree, &node(Some(name.clone())), &name, Icon::Physical);
            response.context_menu(|ui| {
                if ui.button(format!("Script {}", object.singular())).clicked() {
                    tree.script_object = Some((model, kind.clone(), ObjectScript::Catalog(object, Some(name.clone()))));
                    ui.close();
                }
            });
        }
    });
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

fn on_off(value: bool) -> &'static str {
    if value { "ON" } else { "OFF" }
}

fn type_label(data_type: &str, schema: Option<&str>) -> String {
    schema.map_or_else(|| data_type.to_owned(), |schema| format!("{schema}.{data_type}"))
}

fn problems(ui: &mut egui::Ui, unsupported: &[String]) {
    for reason in unsupported {
        ui.colored_label(ui.visuals().warn_fg_color, format!("Not scriptable: {reason}"));
    }
}

pub fn inspect(ui: &mut egui::Ui, schema: &Schema, object: CatalogKind, name: Option<&str>) -> bool {
    let catalog = &schema.catalog;
    let Some(name) = name else {
        ui.heading(object.folder());
        let count = catalog.names(object).len();
        ui.label(if count == 0 { format!("No imported {}.", object.folder().to_lowercase()) } else { format!("{count} imported") });
        return true;
    };
    let qualified = |schema: &str, item: &str| format!("{schema}.{item}") == name;
    let singular = object.singular();
    ui.heading(format!("{}{}", singular[..1].to_uppercase(), &singular[1..]));
    ui.strong(name);
    match object {
        CatalogKind::Schema => {
            let Some(item) = catalog.schemas.iter().find(|item| item.name == name) else { return false };
            ui.label(format!("Owner: {}", if item.owner.is_empty() { "unknown" } else { &item.owner }));
        }
        CatalogKind::DataType => {
            let Some(item) = catalog.data_types.iter().find(|item| qualified(&item.schema, &item.name)) else { return false };
            ui.label(format!("Base type: {}", item.base_type));
            ui.label(format!("Nullable: {}", yes_no(item.nullable)));
            problems(ui, &item.unsupported);
        }
        CatalogKind::TableType => {
            let Some(item) = catalog.table_types.iter().find(|item| qualified(&item.schema, &item.name)) else { return false };
            for column in &item.columns {
                let declaration = match &column.computed {
                    Some(expression) => format!("AS {expression}"),
                    None => format!("{} {}", type_label(&column.data_type, column.type_schema.as_deref()),
                        if column.nullable { "NULL" } else { "NOT NULL" }),
                };
                ui.label(format!("{} {declaration}", column.name));
            }
            ui.label(format!("Indexes and keys: {}", item.indexes.len()));
            ui.label(format!("Check constraints: {}", item.checks.len()));
            ui.label(format!("Memory-optimized: {}", yes_no(item.memory_optimized)));
            problems(ui, &item.unsupported);
        }
        CatalogKind::XmlSchemaCollection => {
            let Some(item) = catalog.xml_schema_collections.iter().find(|item| qualified(&item.schema, &item.name)) else { return false };
            ui.label(match &item.content {
                Some(content) => format!("Definition: {} characters", content.chars().count()),
                None => "Definition not visible".into(),
            });
        }
        CatalogKind::DatabaseTrigger => {
            let Some(item) = catalog.database_triggers.iter().find(|item| item.name == name) else { return false };
            ui.label(format!("Enabled: {}", yes_no(!item.disabled)));
            ui.label(format!("ANSI_NULLS {}, QUOTED_IDENTIFIER {}", on_off(item.ansi), on_off(item.quoted)));
            if item.sql.is_none() { ui.label("Definition not visible"); }
            problems(ui, &item.unsupported);
        }
        CatalogKind::PartitionFunction => {
            let Some(item) = catalog.partition_functions.iter().find(|item| item.name == name) else { return false };
            ui.label(format!("Parameter type: {}", type_label(&item.parameter_type, item.parameter_type_schema.as_deref())));
            ui.label(format!("Range: {}", if item.range_right { "RIGHT" } else { "LEFT" }));
            ui.label(format!("Boundaries: {}", item.values.iter()
                .map(|value| value.as_ref().map_or("NULL", |value| value.value.as_str()))
                .collect::<Vec<_>>().join(", ")));
        }
        CatalogKind::PartitionScheme => {
            let Some(item) = catalog.partition_schemes.iter().find(|item| item.name == name) else { return false };
            ui.label(format!("Function: {}", item.function));
            ui.label(format!("Filegroups: {}", item.filegroups.join(", ")));
        }
        CatalogKind::EnumType => {
            let Some(item) = catalog.enum_types.iter().find(|item| qualified(&item.schema, &item.name)) else { return false };
            ui.label(format!("Labels: {}", item.labels.join(", ")));
        }
        CatalogKind::Domain => {
            let Some(item) = catalog.domains.iter().find(|item| qualified(&item.schema, &item.name)) else { return false };
            ui.label(format!("Base type: {}", item.base_type));
            ui.label(format!("Nullable: {}", yes_no(!item.not_null)));
            if let Some(default) = &item.default { ui.label(format!("Default: {default}")); }
            if let Some(collation) = &item.collation { ui.label(format!("Collation: {collation}")); }
            for (constraint, definition) in &item.checks {
                ui.label(format!("{constraint}: {definition}"));
            }
        }
        CatalogKind::CompositeType => {
            let Some(item) = catalog.composite_types.iter().find(|item| qualified(&item.schema, &item.name)) else { return false };
            for (attribute, data_type) in &item.attributes {
                ui.label(format!("{attribute} {data_type}"));
            }
        }
        CatalogKind::Extension => {
            let Some(item) = catalog.extensions.iter().find(|item| item.name == name) else { return false };
            ui.label(format!("Schema: {}", item.schema));
            ui.label(format!("Version: {}", item.version));
        }
    }
    true
}
