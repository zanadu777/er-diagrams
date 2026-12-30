pub fn compatible(logical: Option<&str>, categories: &str) -> bool {
    let Some(logical) = logical else { return false };
    let logical = logical.trim().to_ascii_uppercase();
    let logical = if crate::physical_generation::parse_decimal(&logical).is_some() {
        "DECIMAL"
    } else {
        logical.as_str()
    };
    !logical.is_empty() && categories.split('|').any(|category| category == logical)
}

pub(crate) fn dropdown(
    ui: &mut egui::Ui,
    id: impl egui::AsIdSalt,
    dialect: &dyn crate::dbms::Dialect,
    logical: Option<&str>,
    selected: &str,
    compatible_only: bool,
) -> Option<&'static str> {
    let mut picked = None;
    egui::ComboBox::from_id_salt(id)
        .selected_text("")
        .width(0.0)
        .show_ui(ui, |ui| {
            let mut choices = dialect.native_type_choices().to_vec();
            if compatible_only {
                choices.retain(|(_, category)| compatible(logical, category));
            }
            choices.sort_unstable_by_key(|(name, _)| name.to_ascii_lowercase());
            let font = egui::TextStyle::Body.resolve(ui.style());
            let widest = choices.iter().map(|(name, _)| *name)
                .chain(["Compatible with logical type", "Other native types"])
                .map(|label| ui.fonts_mut(|fonts| fonts.layout_no_wrap(
                    label.to_owned(), font.clone(), egui::Color32::WHITE,
                ).size().x))
                .fold(0.0_f32, f32::max);
            ui.set_min_width(widest + ui.spacing().scroll.bar_width + 16.0);
            let is_compatible = |category: &str| compatible(logical, category);
            let has_compatible = choices.iter().any(|(_, category)| is_compatible(category));
            let has_other = choices.iter().any(|(_, category)| !is_compatible(category));
            if has_compatible {
                if !compatible_only {
                    ui.label("Compatible with logical type");
                }
                for &(name, category) in &choices {
                    if is_compatible(category) && ui.selectable_label(selected.eq_ignore_ascii_case(name), name).clicked() {
                        picked = Some(name);
                        ui.close();
                    }
                }
                if has_other {
                    ui.separator();
                    ui.label("Other native types");
                }
            }
            for &(name, category) in &choices {
                if !is_compatible(category) && ui.selectable_label(selected.eq_ignore_ascii_case(name), name).clicked() {
                    picked = Some(name);
                    ui.close();
                }
            }
        });
    picked
}
use eframe::egui;

