use super::*;

impl Editor {
    pub(super) fn inspector(&mut self, ui: &mut egui::Ui) {
        if self.island_inspector(ui) {
            return;
        }
        ui.heading("Table");
        let Some(table_id) = self.selected else {
            if self.selected_tables.len() > 1 {
                ui.label(format!(
                    "{} tables selected. Drag a selected table to move the group.",
                    self.selected_tables.len()
                ));
            } else {
                ui.label("Select a table on the canvas to edit it.");
            }
            return;
        };
        let Some(index) = self
            .diagram
            .tables
            .iter()
            .position(|table| table.id == table_id)
        else {
            self.selected = None;
            return;
        };
        if ui.button("Delete table").clicked() {
            self.request_delete();
            return;
        }
        ui.horizontal(|ui| {
            ui.label("Name");
            ui.text_edit_singleline(&mut self.diagram.tables[index].name);
        });
        if let Some(depth) = self.diagram.dependency_depths().get(&table_id) {
            let value = match depth {
                crate::diagram::DependencyDepth::Level(level) => level.to_string(),
                crate::diagram::DependencyDepth::Cyclic => "Cyclic".to_owned(),
            };
            ui.label(format!("Dependency depth: {value}")).on_hover_text(
                "Ignoring self-references: disconnected = 0; referenced roots = 1; otherwise deepest referenced table + 1. Cycles and their dependents are Cyclic.",
            );
        }
        ui.separator();
        ui.heading("Columns");

        let (remove_column, _, _) = column_grid(ui, &mut self.diagram.tables[index]);
        if let Some(column_id) = remove_column {
            self.diagram.tables[index]
                .columns
                .retain(|c| c.id != column_id);
            self.diagram.relationships.retain(|r| {
                !(r.from_table == table_id && r.from_column == column_id
                    || r.to_table == table_id && r.to_column == column_id)
            });
        }
        if ui.button("+ Add column").clicked() {
            let id = self.diagram.id();
            self.diagram.tables[index].columns.push(Column {
                id,
                name: "column".into(),
                data_type: "TEXT".into(),
                length: None,
                primary_key: false,
                nullable: false,
            });
        }

        ui.separator();
        ui.heading("Relationships");
        ui.label("From this table's column to a referenced column:");
        let source_columns = &self.diagram.tables[index].columns;
        select_column(ui, "Source", &mut self.relationship_source, source_columns);

        let target_name = self
            .diagram
            .tables
            .iter()
            .find(|table| Some(table.id) == self.relationship_target_table)
            .map(|table| table.name.as_str())
            .unwrap_or("Select table");
        egui::ComboBox::from_id_salt("target_table")
            .selected_text(target_name)
            .show_ui(ui, |ui| {
                for table in &self.diagram.tables {
                    if ui
                        .selectable_value(
                            &mut self.relationship_target_table,
                            Some(table.id),
                            &table.name,
                        )
                        .changed()
                    {
                        self.relationship_target_column = None;
                    }
                }
            });
        if let Some(table) = self
            .diagram
            .tables
            .iter()
            .find(|table| Some(table.id) == self.relationship_target_table)
        {
            select_column(
                ui,
                "Target",
                &mut self.relationship_target_column,
                &table.columns,
            );
        }
        let selection = self
            .relationship_source
            .zip(self.relationship_target_table)
            .zip(self.relationship_target_column);
        let valid = selection.is_some_and(|((source, target_table), target)| {
            self.diagram.has_column(table_id, source)
                && self.diagram.has_column(target_table, target)
                && !(table_id == target_table && source == target)
                && !self.diagram.relationships.iter().any(|r| {
                    r.from_table == table_id
                        && r.from_column == source
                        && r.to_table == target_table
                        && r.to_column == target
                })
        });
        if ui
            .add_enabled(valid, egui::Button::new("+ Add relationship"))
            .clicked()
        {
            if let Some(((from_column, to_table), to_column)) = selection {
                let id = self.diagram.id();
                self.diagram.relationships.push(Relationship {
                    id,
                    from_table: table_id,
                    from_column,
                    to_table,
                    to_column,
                });
            }
        }
        let mut remove_relationship = None;
        for relationship in &self.diagram.relationships {
            if relationship.from_table != table_id && relationship.to_table != table_id {
                continue;
            }
            let from = column_label(
                &self.diagram,
                relationship.from_table,
                relationship.from_column,
            );
            let to = column_label(&self.diagram, relationship.to_table, relationship.to_column);
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{from} -> {to}"));
                if ui.small_button("Remove").clicked() {
                    remove_relationship = Some(relationship.id);
                }
            });
        }
        if let Some(id) = remove_relationship {
            self.diagram.relationships.retain(|r| r.id != id);
        }
    }
}

pub(super) fn column_grid(ui: &mut egui::Ui, table: &mut Table) -> (Option<u64>, f32, f32) {
    let output = egui::ScrollArea::horizontal()
        .id_salt("column_grid_scroll")
        .show(ui, |ui| render_column_grid(ui, table).0);
    (
        output.inner,
        output.content_size.x,
        output.inner_rect.width(),
    )
}

fn render_column_grid(ui: &mut egui::Ui, table: &mut Table) -> (Option<u64>, f32) {
    let mut remove_column = None;
    let grid = egui::Grid::new(("column_grid", table.id))
        .striped(true)
        .spacing([8.0, 3.0])
        .show(ui, |ui| {
            ui.label("PK").on_hover_text("Primary key");
            ui.label("Column name");
            ui.label("Logical type");
            ui.label("Length");
            ui.label("Allow nulls");
            ui.label("");
            ui.end_row();

            for column in &mut table.columns {
                ui.push_id(("primary", column.id), |ui| {
                    ui.checkbox(&mut column.primary_key, "")
                        .on_hover_text("Primary key");
                });
                ui.add(
                    egui::TextEdit::singleline(&mut column.name)
                        .id_salt(("name", column.id))
                        .desired_width(140.0),
                );
                let old_type = column.data_type.clone();
                logical_type_selector(ui, column.id, &mut column.data_type);
                if old_type != column.data_type {
                    column.length = None;
                }
                ui.push_id(("length", column.id), |ui| {
                    length_editor(ui, &column.data_type, &mut column.length);
                });
                ui.push_id(("nullable", column.id), |ui| {
                    ui.checkbox(&mut column.nullable, "")
                        .on_hover_text("Allow nulls");
                });
                ui.push_id(("remove", column.id), |ui| {
                    if ui.small_button("Remove").clicked() {
                        remove_column = Some(column.id);
                    }
                });
                ui.end_row();
            }
        });
    (remove_column, grid.response.rect.width())
}

pub(super) fn logical_type_selector(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + Copy + std::fmt::Debug,
    value: &mut String,
) -> egui::Response {
    let display = if value.chars().count() > 14 {
        format!("{}...", value.chars().take(11).collect::<String>())
    } else {
        value.clone()
    };
    let response = egui::ComboBox::from_id_salt(("logical_type", id))
        .width(115.0)
        .selected_text(display)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            ui.label("Custom type:");
            ui.add(
                egui::TextEdit::singleline(value)
                    .id_salt(("custom_type", id))
                    .desired_width(150.0),
            );
            ui.separator();
            for &data_type in crate::logical_types::TYPES {
                if ui.selectable_label(value == data_type, data_type).clicked() {
                    *value = data_type.to_owned();
                    ui.close();
                }
            }
        });
    response.response.on_hover_text(value.as_str())
}

pub(super) fn inspector_content_width(ctx: &egui::Context) -> f32 {
    let mut diagram = Diagram::new();
    diagram.add_table();
    let mut ui = egui::Ui::new(
        ctx.clone(),
        egui::Id::unique("inspector_measurement"),
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(Pos2::ZERO, Vec2::new(2000.0, 1000.0)))
            .invisible(),
    );
    let (_, width) = render_column_grid(&mut ui, &mut diagram.tables[0]);
    let panel_margin = egui::Frame::side_top_panel(ui.style()).inner_margin.sum().x;
    (width + panel_margin + ui.spacing().scroll.bar_width + 4.0).ceil()
}

pub(super) fn length_editor(ui: &mut egui::Ui, data_type: &str, length: &mut Option<u32>) {
    if !crate::logical_types::supports_length(data_type) {
        *length = None;
        ui.add_sized([65.0, ui.spacing().interact_size.y], egui::Label::new("-"));
        return;
    }
    let mut value = length.unwrap_or(0);
    let response = ui.add_sized(
        [65.0, ui.spacing().interact_size.y],
        egui::DragValue::new(&mut value)
            .range(0..=u32::MAX)
            .custom_formatter(|value, _| {
                if value == 0.0 {
                    String::new()
                } else {
                    format!("{value:.0}")
                }
            })
            .custom_parser(|text| {
                if text.trim().is_empty() {
                    Some(0.0)
                } else {
                    text.trim().parse::<u32>().ok().map(f64::from)
                }
            }),
    );
    response.on_hover_text(if data_type.trim().eq_ignore_ascii_case("TEXT") {
        "Maximum characters. Blank (or 0) means unspecified."
    } else {
        "Maximum bytes. Blank (or 0) means unspecified."
    });
    *length = if value == 0 { None } else { Some(value) };
}

fn select_column(ui: &mut egui::Ui, label: &str, selected: &mut Option<u64>, columns: &[Column]) {
    let name = columns
        .iter()
        .find(|column| Some(column.id) == *selected)
        .map(|column| column.name.as_str())
        .unwrap_or("Select column");
    egui::ComboBox::from_id_salt(label)
        .selected_text(format!("{label}: {name}"))
        .show_ui(ui, |ui| {
            for column in columns {
                ui.selectable_value(selected, Some(column.id), &column.name);
            }
        });
}

fn column_label(diagram: &Diagram, table_id: u64, column_id: u64) -> String {
    let table = diagram.tables.iter().find(|table| table.id == table_id);
    let column = table.and_then(|table| table.columns.iter().find(|column| column.id == column_id));
    match (table, column) {
        (Some(table), Some(column)) => format!("{}.{}", table.name, column.name),
        _ => "Invalid column".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_pos(shapes: &[egui::epaint::ClippedShape], text: &str) -> Option<Pos2> {
        fn find(shape: &egui::Shape, text: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(shape) if shape.galley.job.text == text => {
                    Some(shape.pos + shape.galley.size() / 2.0)
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, text)),
                _ => None,
            }
        }
        shapes.iter().find_map(|shape| find(&shape.shape, text))
    }

    #[test]
    fn dropdown_selects_standard_type_and_preserves_legacy_and_custom_values() {
        let ctx = egui::Context::default();
        let mut column = Column {
            id: 1,
            name: "test".into(),
            data_type: "nvarchar(200)".into(),
            length: None,
            primary_key: false,
            nullable: false,
        };
        let mut combo_rect = Rect::NOTHING;
        let run = |column: &mut Column, combo_rect: &mut Rect, events| {
            crate::editor::test_frame(&ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        *combo_rect =
                            logical_type_selector(ui, column.id, &mut column.data_type).rect;
                    });
                },
            )
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = run(&mut column, &mut combo_rect, vec![]);
        assert_eq!(column.data_type, "nvarchar(200)");
        let pos = combo_rect.center();
        let _ = run(
            &mut column,
            &mut combo_rect,
            vec![egui::Event::PointerMoved(pos), button(pos, true)],
        );
        let _ = run(&mut column, &mut combo_rect, vec![button(pos, false)]);
        let output = run(&mut column, &mut combo_rect, vec![]);
        let boolean = text_pos(&output.shapes, "BOOLEAN").expect("logical type dropdown opens");
        let _ = run(
            &mut column,
            &mut combo_rect,
            vec![egui::Event::PointerMoved(boolean), button(boolean, true)],
        );
        let _ = run(&mut column, &mut combo_rect, vec![button(boolean, false)]);
        assert_eq!(column.data_type, "BOOLEAN");

        let pos = combo_rect.center();
        let _ = run(
            &mut column,
            &mut combo_rect,
            vec![egui::Event::PointerMoved(pos), button(pos, true)],
        );
        let _ = run(&mut column, &mut combo_rect, vec![button(pos, false)]);
        let output = run(&mut column, &mut combo_rect, vec![]);
        let label =
            text_pos(&output.shapes, "Custom type:").expect("custom type input is available");
        let input = label + Vec2::new(0.0, 23.0);
        let _ = run(
            &mut column,
            &mut combo_rect,
            vec![egui::Event::PointerMoved(input), button(input, true)],
        );
        let output = run(&mut column, &mut combo_rect, vec![button(input, false)]);
        assert!(
            text_pos(&output.shapes, "Custom type:").is_some(),
            "clicking input must keep dropdown open"
        );
        let _ = run(
            &mut column,
            &mut combo_rect,
            vec![egui::Event::Text("x".into())],
        );
        assert!(column.data_type.contains('x'));
    }
}
