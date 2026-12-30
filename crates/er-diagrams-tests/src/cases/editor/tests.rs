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

pub(super) fn command_strip_frame(
    editor: &mut Editor,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    test_frame(ctx, egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
        events,
        ..Default::default()
    }, |root| {
        editor.show_command_strip(root);
        egui::CentralPanel::default().show(root, |_| {});
    })
}

pub(super) fn click_command(editor: &mut Editor, ctx: &egui::Context, index: usize) {
    let output = command_strip_frame(editor, ctx, vec![]);
    let mut buttons: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Rect(rect)
            if (rect.rect.width() - 34.0).abs() < 0.1
                && (rect.rect.height() - 34.0).abs() < 0.1
                && rect.rect.right() <= 52.0 => Some(rect.rect.center()),
        _ => None,
    }).collect();
    buttons.sort_by(|a, b| a.y.total_cmp(&b.y));
    buttons.dedup();
    assert_eq!(buttons.len(), 5, "command button rectangles: {buttons:?}");
    let pos = buttons[index];
    let pointer = |pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    command_strip_frame(editor, ctx, vec![egui::Event::PointerMoved(pos), pointer(true)]);
    command_strip_frame(editor, ctx, vec![pointer(false)]);
}

#[path = "tests\\interaction.rs"]
mod interaction;
#[path = "tests\\layout.rs"]
mod layout;
#[path = "tests\\persistence.rs"]
mod persistence;
