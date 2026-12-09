use crate::diagram::Column;
use eframe::egui;

pub fn logical_type_selector(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + Copy + std::fmt::Debug,
    value: &mut String,
) -> egui::Response {
    type_selector(ui, id, value, crate::logical_types::TYPES)
}

pub fn type_selector(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + Copy + std::fmt::Debug,
    value: &mut String,
    types: &[&str],
) -> egui::Response {
    type_selector_with_width(ui, id, value, types, 150.0)
}

pub fn type_selector_with_width(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + Copy + std::fmt::Debug,
    value: &mut String,
    types: &[&str],
    width: f32,
) -> egui::Response {
    let response = egui::ComboBox::from_id_salt(("logical_type", id))
        .width(width)
        .selected_text(value.as_str())
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            ui.label("Custom type:");
            ui.add(
                egui::TextEdit::singleline(value)
                    .id_salt(("custom_type", id))
                    .desired_width(180.0),
            );
            ui.separator();
            for &data_type in types {
                if ui.selectable_label(value == data_type, data_type).clicked() {
                    *value = data_type.to_owned();
                    ui.close();
                }
            }
        });
    response.response.on_hover_text(crate::logical_types::description(value))
}

pub fn length_editor(ui: &mut egui::Ui, data_type: &str, length: &mut Option<u32>) {
    if !crate::logical_types::supports_length(data_type) {
        ui.add_sized([65.0, ui.spacing().interact_size.y], egui::Label::new("-"));
        return;
    }
    let mut value = length.unwrap_or(0);
    if ui
        .add_sized(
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
        )
        .on_hover_text(if data_type.trim().eq_ignore_ascii_case("TEXT") {
            "Maximum characters. Blank (or 0) means unspecified."
        } else {
            "Maximum bytes. Blank (or 0) means unspecified."
        })
        .changed()
    {
        *length = (value != 0).then_some(value);
    }
}

pub fn select_column(
    ui: &mut egui::Ui,
    label: &str,
    selected: &mut Option<u64>,
    columns: &[Column],
) {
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
