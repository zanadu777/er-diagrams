use crate::ddl::metadata::{IndexDefinition, current_column};
use crate::diagram::Table;
use eframe::egui;

pub fn show(ui: &mut egui::Ui, table: &Table) {
    show_matching(ui, table, None);
}

pub fn show_selected(ui: &mut egui::Ui, table: &Table, name: Option<&str>) {
    show_matching(ui, table, Some(name));
}

fn show_matching(ui: &mut egui::Ui, table: &Table, selected: Option<Option<&str>>) {
    let Some(metadata) = &table.native else {
        return;
    };
    ui.separator();
    ui.heading(format!(
        "Indexes ({})",
        metadata.indexes.len() + usize::from(metadata.fulltext.is_some())
    ));
    ui.small("Imported definitions (read-only)");
    for (ordinal, index) in metadata.indexes.iter().enumerate() {
        if selected.is_some_and(|name| name != Some(index.name.as_str())) {
            continue;
        }
        let label = format!(
            "{} - {}{}{}",
            index.name,
            if index.primary {
                "Primary key / "
            } else if index.constraint && index.unique {
                "Unique constraint / "
            } else if index.constraint {
                "Exclusion constraint / "
            } else if index.unique {
                "Unique / "
            } else {
                ""
            },
            index.kind,
            if index.disabled { " (disabled)" } else { "" }
        );
        egui::CollapsingHeader::new(label)
            .id_salt(("index", table.id, ordinal))
            .default_open(selected.is_some())
            .show(ui, |ui| {
                property(ui, "Columns", column_names(table, index));
                if !index.included.is_empty() {
                    property(
                        ui,
                        "Included",
                        index
                            .included
                            .iter()
                            .map(|name| {
                                current_column(table, name).map(|column| column.name.clone())
                            })
                            .collect::<Result<Vec<_>, _>>()
                            .map(|names| names.join(", ")),
                    );
                }
                if let Some(filter) = &index.filter {
                    ui.label("Filter");
                    ui.monospace(filter);
                }
                if let Some(definition) = &index.definition {
                    ui.label("Definition");
                    ui.monospace(definition);
                }
                if let Some(parent) = &index.xml_parent {
                    ui.label(format!("Parent XML index: {parent}"));
                }
                if !index.options.is_empty() {
                    ui.label(format!("Options: {}", index.options.trim()));
                }
                if !index.storage.is_empty() {
                    ui.label(format!("Storage: {}", index.storage.trim()));
                }
            });
    }
    if let Some(fulltext) = metadata
        .fulltext
        .as_ref()
        .filter(|_| selected.is_none_or(|name| name.is_none()))
    {
        egui::CollapsingHeader::new(format!(
            "Full-text{}",
            if fulltext.enabled { "" } else { " (disabled)" }
        ))
        .id_salt(("fulltext", table.id))
        .default_open(selected.is_some())
        .show(ui, |ui| {
            ui.label(format!("Catalog: {}", fulltext.catalog));
            ui.label(format!("Key index: {}", fulltext.key));
            ui.label(format!("Change tracking: {}", fulltext.tracking));
            for (name, type_column, language, semantics) in &fulltext.columns {
                property(
                    ui,
                    "Column",
                    current_column(table, name).map(|column| column.name.clone()),
                );
                if let Some(name) = type_column {
                    property(
                        ui,
                        "Type column",
                        current_column(table, name).map(|column| column.name.clone()),
                    );
                }
                ui.label(format!(
                    "Language: {language}{}",
                    if *semantics {
                        " / Statistical semantics"
                    } else {
                        ""
                    }
                ));
            }
        });
    }
    for warning in &metadata.unsupported {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("Scripting limitation: {warning}"),
        );
    }
}

fn column_names(table: &Table, index: &IndexDefinition) -> Result<String, String> {
    let ordered = matches!(index.kind.as_str(), "CLUSTERED" | "NONCLUSTERED" | "btree");
    index
        .columns
        .iter()
        .map(|(name, descending)| {
            if name.is_empty() {
                return Ok("(expression)".to_owned());
            }
            current_column(table, name).map(|column| {
                if ordered {
                    format!(
                        "{} {}",
                        column.name,
                        if *descending { "DESC" } else { "ASC" }
                    )
                } else {
                    column.name.clone()
                }
            })
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|columns| columns.join(", "))
}

fn property(ui: &mut egui::Ui, label: &str, value: Result<String, String>) {
    match value {
        Ok(value) => {
            ui.label(format!("{label}: {value}"));
        }
        Err(error) => {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
    }
}
