use super::*;

pub(super) fn test_frame(
    ctx: &egui::Context,
    input: egui::RawInput,
    ui: impl FnMut(&mut egui::Ui),
) -> egui::FullOutput {
    let mut output = ctx.run_ui(input, ui);
    output.textures_delta.clear();
    output
}

#[path = "tests\\interaction.rs"]
mod interaction;
#[path = "tests\\layout.rs"]
mod layout;
#[path = "tests\\persistence.rs"]
mod persistence;
