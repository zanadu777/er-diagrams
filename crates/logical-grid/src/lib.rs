mod grid;

pub use grid::{Row, bold_font_family, install_fonts};

/// Read-only logical-model worksheet with layout and export controls.
#[derive(Default)]
pub struct LogicalGrid {
    inner: grid::LogicalGrid,
}

impl LogicalGrid {
    pub fn column_controls(&mut self, ui: &mut egui::Ui) {
        self.inner.column_controls(ui);
    }

    pub fn export_xlsx(&mut self, rows: &[Row]) -> Result<Vec<u8>, String> {
        self.inner.export_xlsx(rows)
    }

    pub fn show(&mut self, ui: &mut egui::Ui, rows: &[Row]) -> Result<(), String> {
        self.inner.show(ui, rows)
    }
}

/// Unstable implementation access for the separate workspace test package.
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub mod test_support {
    pub use crate::grid::*;
}
