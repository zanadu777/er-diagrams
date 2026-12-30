use crate::diagram::Column;
use eframe::egui;

pub const LENGTH_WIDTH: f32 = 65.0;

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
        ui.add_sized([LENGTH_WIDTH, ui.spacing().interact_size.y], egui::Label::new("-"));
        return;
    }
    numeric_length_editor(
        ui,
        length,
        None,
        if data_type.trim().eq_ignore_ascii_case("TEXT") {
            "Maximum characters. Blank (or 0) means unspecified."
        } else {
            "Maximum bytes. Blank (or 0) means unspecified."
        },
    );
}

#[derive(Clone)]
struct LengthDraft {
    value: Option<u32>,
    text: String,
}

pub(super) fn length_text_edit(
    ui: &mut egui::Ui,
    text: &mut String,
    error: Option<&str>,
) -> egui::Response {
    let fill = if error.is_some() {
        if ui.visuals().dark_mode {
            egui::Color32::from_rgb(92, 40, 42)
        } else {
            egui::Color32::from_rgb(255, 220, 220)
        }
    } else {
        ui.visuals().widgets.inactive.weak_bg_fill
    };
    let mut edit = egui::TextEdit::singleline(text)
        .desired_width(LENGTH_WIDTH)
        .background_color(fill);
    if error.is_some() {
        edit = edit.text_color(ui.visuals().error_fg_color);
    }
    ui.add_sized([LENGTH_WIDTH, ui.spacing().interact_size.y], edit)
}

pub(super) fn numeric_length_editor(
    ui: &mut egui::Ui,
    value: &mut Option<u32>,
    error: Option<&str>,
    hint: &str,
) -> Option<String> {
    let id = ui.make_persistent_id("numeric_length_draft");
    let mut draft = ui.ctx().data_mut(|data| data.get_temp::<LengthDraft>(id))
        .filter(|draft| draft.value == *value)
        .unwrap_or_else(|| LengthDraft {
            value: *value,
            text: value.map_or_else(String::new, |number| number.to_string()),
        });
    let invalid = |text: &str| {
        !text.trim().is_empty() && text.trim().parse::<u32>().is_err()
    };
    let draft_error = invalid(&draft.text).then_some("Enter a non-negative whole number. This value has not been applied.");
    let response = length_text_edit(ui, &mut draft.text, error.or(draft_error));
    if response.changed() {
        if draft.text.trim().is_empty() {
            *value = None;
        } else if let Ok(number) = draft.text.trim().parse::<u32>() {
            *value = (number != 0).then_some(number);
        }
        draft.value = *value;
    }
    let draft_error = invalid(&draft.text).then(|| "Enter a non-negative whole number. This value has not been applied.".to_owned());
    response.on_hover_text(draft_error.as_deref().or(error).unwrap_or(hint));
    ui.ctx().data_mut(|data| data.insert_temp(id, draft));
    draft_error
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
