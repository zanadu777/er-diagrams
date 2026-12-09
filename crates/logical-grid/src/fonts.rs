use std::{path::PathBuf, sync::Arc};

use egui::{FontData, FontDefinitions, FontFamily, FontId};

pub const CELL: [&str; 4] = [
    "grid-cell",
    "grid-cell-bold",
    "grid-cell-italic",
    "grid-cell-bold-italic",
];
pub const UI: &str = "grid-ui";

pub fn cell_family(_name: &str, bold: bool, italic: bool) -> FontFamily {
    FontFamily::Name(CELL[usize::from(bold) + 2 * usize::from(italic)].into())
}

pub fn ui_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(UI.into()))
}

pub fn definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let windows = std::env::var_os("WINDIR").map(|dir| PathBuf::from(dir).join("Fonts"));
    let faces = [
        (
            "calibri.ttf",
            "Carlito-Regular.ttf",
            "LiberationSans-Regular.ttf",
        ),
        (
            "calibrib.ttf",
            "Carlito-Bold.ttf",
            "LiberationSans-Bold.ttf",
        ),
        (
            "calibrii.ttf",
            "Carlito-Italic.ttf",
            "LiberationSans-Italic.ttf",
        ),
        (
            "calibriz.ttf",
            "Carlito-BoldItalic.ttf",
            "LiberationSans-BoldItalic.ttf",
        ),
    ];
    for (role, (win, carlito, liberation)) in CELL.into_iter().zip(faces) {
        let mut candidates = Vec::new();
        if let Some(dir) = &windows {
            candidates.push(dir.join(win));
            if role == "grid-cell-bold" {
                candidates.push(dir.join("segoeuib.ttf"));
            }
        }
        candidates.push(PathBuf::from("/Library/Fonts").join(match win {
            "calibri.ttf" => "Calibri.ttf",
            "calibrib.ttf" => "Calibri Bold.ttf",
            "calibrii.ttf" => "Calibri Italic.ttf",
            _ => "Calibri Bold Italic.ttf",
        }));
        candidates.push(PathBuf::from("/usr/share/fonts/truetype/crosextra").join(carlito));
        candidates.push(PathBuf::from("/usr/share/fonts/truetype/carlito").join(carlito));
        candidates.push(PathBuf::from("/usr/share/fonts/truetype/liberation").join(liberation));
        candidates.push(PathBuf::from("/usr/share/fonts/truetype/liberation2").join(liberation));
        let mut family = fallback.clone();
        if let Some(data) = candidates.iter().find_map(|path| std::fs::read(path).ok()) {
            fonts
                .font_data
                .insert(role.into(), Arc::new(FontData::from_owned(data)));
            family.insert(0, role.into());
        }
        fonts.families.insert(FontFamily::Name(role.into()), family);
    }
    let mut ui = fallback;
    if let Some(data) = windows.and_then(|dir| std::fs::read(dir.join("segoeui.ttf")).ok()) {
        fonts
            .font_data
            .insert(UI.into(), Arc::new(FontData::from_owned(data)));
        ui.insert(0, UI.into());
    }
    fonts.families.insert(FontFamily::Name(UI.into()), ui);
    fonts
}
