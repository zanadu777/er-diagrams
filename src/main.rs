mod diagram;
mod editor;
mod import;
mod logical_types;
mod storage;
mod vault;

use editor::Editor;
use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        persist_window: true,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([800.0, 500.0]),
        ..Default::default()
    };
    eframe::run_native(
        "ER Diagram Editor",
        options,
        Box::new(|_cc| Ok(Box::new(Editor::default()))),
    )
}
