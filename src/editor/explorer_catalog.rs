use super::{Icon, ModelKind, Node, SchemaNode, TreeState, node_row, tree_header};
use crate::{
    ddl::{metadata::CatalogKind, object_script::ObjectScript},
    diagram::models::Schema,
};
use eframe::egui;

pub fn folders(
    ui: &mut egui::Ui,
    tree: &mut TreeState<'_>,
    model: usize,
    kind: &ModelKind,
    schema: &Schema,
) {
    for catalog in CatalogKind::ALL {
        folder(ui, tree, model, kind, schema, catalog);
    }
}

pub(super) fn folder(
    ui: &mut egui::Ui,
    tree: &mut TreeState<'_>,
    model: usize,
    kind: &ModelKind,
    schema: &Schema,
    object: CatalogKind,
) {
    let node = |name| Node::Schema(model, kind.clone(), SchemaNode::Catalog(object, name));
    let names = schema.catalog.names(object);
    let (folder_label, singular) = labels(schema, object);
    if names.is_empty() {
        return;
    }
    tree_header(
        ui,
        tree,
        node(None),
        &format!("{folder_label} ({})", names.len()),
        Icon::Folder,
        false,
        |ui, tree| {
            if ui
                .button(format!("Script {}", folder_label.to_lowercase()))
                .clicked()
            {
                tree.script_object =
                    Some((model, kind.clone(), ObjectScript::Catalog(object, None)));
                ui.close();
            }
        },
        |ui, tree| {
            for name in names {
                let response = node_row(ui, tree, &node(Some(name.clone())), &name, Icon::Physical);
                response.context_menu(|ui| {
                    if ui.button(format!("Script {singular}")).clicked() {
                        tree.script_object = Some((
                            model,
                            kind.clone(),
                            ObjectScript::Catalog(object, Some(name.clone())),
                        ));
                        ui.close();
                    }
                });
            }
        },
    );
}

fn labels(schema: &Schema, object: CatalogKind) -> (&'static str, &'static str) {
    if object == CatalogKind::RelationGrant
        && schema.catalog.relation_grants.iter().any(|grant| {
            schema
                .sequences
                .iter()
                .any(|sequence| sequence.schema.is_empty() && sequence.name == grant.relation)
        })
    {
        (
            "Table, view and sequence privileges",
            "table, view or sequence privilege",
        )
    } else {
        (object.folder(), object.singular())
    }
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

fn on_off(value: bool) -> &'static str {
    if value { "ON" } else { "OFF" }
}

fn type_label(data_type: &str, schema: Option<&str>) -> String {
    schema.map_or_else(
        || data_type.to_owned(),
        |schema| format!("{schema}.{data_type}"),
    )
}

fn problems(ui: &mut egui::Ui, unsupported: &[String]) {
    for reason in unsupported {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("Not scriptable: {reason}"),
        );
    }
}

pub fn inspect(
    ui: &mut egui::Ui,
    schema: &Schema,
    object: CatalogKind,
    name: Option<&str>,
) -> bool {
    let catalog = &schema.catalog;
    let (folder_label, singular) = labels(schema, object);
    let Some(name) = name else {
        ui.heading(folder_label);
        let count = catalog.names(object).len();
        ui.label(if count == 0 {
            format!("No imported {}.", folder_label.to_lowercase())
        } else {
            format!("{count} imported")
        });
        return true;
    };
    let qualified =
        |schema: &str, item: &str| crate::ddl::metadata::qualified(schema, item) == name;
    ui.heading(format!(
        "{}{}",
        singular[..1].to_uppercase(),
        &singular[1..]
    ));
    ui.strong(name);
    match object {
        CatalogKind::Schema => {
            let Some(item) = catalog.schemas.iter().find(|item| item.name == name) else {
                return false;
            };
            ui.label(format!(
                "Owner: {}",
                if item.owner.is_empty() {
                    "unknown"
                } else {
                    &item.owner
                }
            ));
        }
        CatalogKind::DataType => {
            let Some(item) = catalog
                .data_types
                .iter()
                .find(|item| qualified(&item.schema, &item.name))
            else {
                return false;
            };
            ui.label(format!("Base type: {}", item.base_type));
            ui.label(format!("Nullable: {}", yes_no(item.nullable)));
            problems(ui, &item.unsupported);
        }
        CatalogKind::TableType => {
            let Some(item) = catalog
                .table_types
                .iter()
                .find(|item| qualified(&item.schema, &item.name))
            else {
                return false;
            };
            for column in &item.columns {
                let declaration = match &column.computed {
                    Some(expression) => format!("AS {expression}"),
                    None => format!(
                        "{} {}",
                        type_label(&column.data_type, column.type_schema.as_deref()),
                        if column.nullable { "NULL" } else { "NOT NULL" }
                    ),
                };
                ui.label(format!("{} {declaration}", column.name));
            }
            ui.label(format!("Indexes and keys: {}", item.indexes.len()));
            ui.label(format!("Check constraints: {}", item.checks.len()));
            ui.label(format!(
                "Memory-optimized: {}",
                yes_no(item.memory_optimized)
            ));
            problems(ui, &item.unsupported);
        }
        CatalogKind::XmlSchemaCollection => {
            let Some(item) = catalog
                .xml_schema_collections
                .iter()
                .find(|item| qualified(&item.schema, &item.name))
            else {
                return false;
            };
            ui.label(match &item.content {
                Some(content) => format!("Definition: {} characters", content.chars().count()),
                None => "Definition not visible".into(),
            });
        }
        CatalogKind::DatabaseTrigger => {
            let Some(item) = catalog
                .database_triggers
                .iter()
                .find(|item| item.name == name)
            else {
                return false;
            };
            ui.label(format!("Enabled: {}", yes_no(!item.disabled)));
            ui.label(format!(
                "ANSI_NULLS {}, QUOTED_IDENTIFIER {}",
                on_off(item.ansi),
                on_off(item.quoted)
            ));
            if item.sql.is_none() {
                ui.label("Definition not visible");
            }
            problems(ui, &item.unsupported);
        }
        CatalogKind::PartitionFunction => {
            let Some(item) = catalog
                .partition_functions
                .iter()
                .find(|item| item.name == name)
            else {
                return false;
            };
            ui.label(format!(
                "Parameter type: {}",
                type_label(&item.parameter_type, item.parameter_type_schema.as_deref())
            ));
            ui.label(format!(
                "Range: {}",
                if item.range_right { "RIGHT" } else { "LEFT" }
            ));
            ui.label(format!(
                "Boundaries: {}",
                item.values
                    .iter()
                    .map(|value| value.as_ref().map_or("NULL", |value| value.value.as_str()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        CatalogKind::PartitionScheme => {
            let Some(item) = catalog
                .partition_schemes
                .iter()
                .find(|item| item.name == name)
            else {
                return false;
            };
            ui.label(format!("Function: {}", item.function));
            ui.label(format!("Filegroups: {}", item.filegroups.join(", ")));
        }
        CatalogKind::EnumType => {
            let Some(item) = catalog
                .enum_types
                .iter()
                .find(|item| qualified(&item.schema, &item.name))
            else {
                return false;
            };
            ui.label(format!("Labels: {}", item.labels.join(", ")));
        }
        CatalogKind::Domain => {
            let Some(item) = catalog
                .domains
                .iter()
                .find(|item| qualified(&item.schema, &item.name))
            else {
                return false;
            };
            ui.label(format!("Base type: {}", item.base_type));
            ui.label(format!("Nullable: {}", yes_no(!item.not_null)));
            if let Some(default) = &item.default {
                ui.label(format!("Default: {default}"));
            }
            if let Some(collation) = &item.collation {
                ui.label(format!("Collation: {collation}"));
            }
            for (constraint, definition) in &item.checks {
                ui.label(format!("{constraint}: {definition}"));
            }
            problems(ui, &item.unsupported);
        }
        CatalogKind::CompositeType => {
            let Some(item) = catalog
                .composite_types
                .iter()
                .find(|item| qualified(&item.schema, &item.name))
            else {
                return false;
            };
            for (attribute, data_type) in &item.attributes {
                ui.label(format!("{attribute} {data_type}"));
            }
        }
        CatalogKind::Extension => {
            let Some(item) = catalog.extensions.iter().find(|item| item.name == name) else {
                return false;
            };
            ui.label(format!("Schema: {}", item.schema));
            ui.label(format!("Version: {}", item.version));
        }
        CatalogKind::Package => {
            let Some(item) = catalog.packages.iter().find(|item| item.name == name) else {
                return false;
            };
            ui.label(format!(
                "Header: {}",
                if item.header.is_some() {
                    "available"
                } else {
                    "not visible"
                }
            ));
            ui.label(format!(
                "Body: {}",
                if item.body.is_some() {
                    "available"
                } else {
                    "none or not visible"
                }
            ));
            problems(ui, &item.unsupported);
        }
        CatalogKind::Exception => {
            let Some(item) = catalog.exceptions.iter().find(|item| item.name == name) else {
                return false;
            };
            ui.label(item.message.as_deref().unwrap_or("Message not visible"));
        }
        CatalogKind::BlobFilter => {
            let Some(item) = catalog.blob_filters.iter().find(|item| item.name == name) else {
                return false;
            };
            ui.label(format!(
                "Input subtype: {}",
                item.input_subtype
                    .map_or_else(|| "unknown".into(), |value| value.to_string())
            ));
            ui.label(format!(
                "Output subtype: {}",
                item.output_subtype
                    .map_or_else(|| "unknown".into(), |value| value.to_string())
            ));
            ui.label(format!(
                "Module: {}",
                item.module.as_deref().unwrap_or("unknown")
            ));
            ui.label(format!(
                "Entry point: {}",
                item.entrypoint.as_deref().unwrap_or("unknown")
            ));
        }
        CatalogKind::Collation => {
            let Some(item) = catalog.collations.iter().find(|item| item.name == name) else {
                return false;
            };
            ui.label(format!(
                "Character set: {}",
                item.character_set.as_deref().unwrap_or("unknown")
            ));
            ui.label(format!(
                "External definition: {}",
                item.external_name.as_deref().unwrap_or("unknown")
            ));
            ui.label(format!(
                "Attributes: {}",
                item.attributes
                    .map_or_else(|| "unknown".into(), |value| value.to_string())
            ));
            if let Some(attributes) = &item.specific_attributes {
                ui.label(format!("Specific attributes: {attributes}"));
            }
        }
        CatalogKind::Role => {
            let Some(item) = catalog.roles.iter().find(|item| item.name == name) else {
                return false;
            };
            if item.system_privileges.is_empty() && item.unsupported.is_empty() {
                ui.label("System privileges: none");
            } else {
                for privilege in &item.system_privileges {
                    ui.label(format!("System privilege: {privilege}"));
                }
            }
            problems(ui, &item.unsupported);
        }
        CatalogKind::RoleGrant => {
            let Some(item) = catalog
                .role_grants
                .iter()
                .find(|item| item.display_name() == name)
            else {
                return false;
            };
            ui.label(format!("Role: {}", item.role));
            ui.label(format!("Grantee: {}", item.grantee));
            ui.label(format!("Grantor: {}", item.grantor));
            ui.label(format!("Grantee type: {:?}", item.grantee_type));
            ui.label(format!("Grant option: {:?}", item.grant_option));
            if let Some(field) = &item.field {
                ui.label(format!("Flags: {field}"));
            }
        }
        CatalogKind::DatabaseGrant => {
            let Some(item) = catalog
                .database_grants
                .iter()
                .find(|item| item.display_name() == name)
            else {
                return false;
            };
            ui.label(format!("Database: {}", item.database));
            ui.label(format!("Privilege: {}", item.privilege));
            ui.label(format!("Grantee: {}", item.grantee));
            ui.label(format!("Grant option: {:?}", item.grant_option));
        }
        CatalogKind::ObjectGrant => {
            let Some(item) = catalog
                .object_grants
                .iter()
                .find(|item| item.display_name() == name)
            else {
                return false;
            };
            ui.label(format!("Object: {}", item.object));
            ui.label(format!("Object type: {}", item.object_type));
            ui.label(format!("Privilege: {}", item.privilege));
            ui.label(format!("Field: {:?}", item.field));
            ui.label(format!("Grantee: {}", item.grantee));
            ui.label(format!("Grantee type: {:?}", item.grantee_type));
            ui.label(if item.grantor.is_empty() {
                "Grantor: Original grantor not retained.".into()
            } else {
                format!("Grantor: {}", item.grantor)
            });
            ui.label(format!("Grant option: {:?}", item.grant_option));
        }
        CatalogKind::RelationGrant => {
            let Some(item) = catalog
                .relation_grants
                .iter()
                .find(|item| item.display_name() == name)
            else {
                return false;
            };
            ui.label(format!("Table or view: {}", item.relation));
            ui.label(format!("Privilege: {}", item.privilege));
            if let Some(field) = &item.field {
                ui.label(format!("Column: {field}"));
            }
            ui.label(format!("Grantee: {}", item.grantee));
            ui.label(format!("Grantee type: {:?}", item.grantee_type));
            ui.label(if item.grantor.is_empty() {
                "Grantor: Not captured by the source catalog.".into()
            } else {
                format!("Grantor: {}", item.grantor)
            });
            ui.label(format!("Grant option: {:?}", item.grant_option));
        }
    }
    true
}
