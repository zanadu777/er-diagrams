use egui::{Pos2, Rect, Vec2};

/// Geometry for the logical grid's six columns and frozen header row.
pub struct HeaderGeometry {
    pub cells: Rect,
    pub scale: f32,
    pub horizontal_scroll: f32,
    pub row_height: f32,
    pub column_widths: [f32; 6],
}

impl HeaderGeometry {
    pub fn cell_rect(&self, column: usize) -> Rect {
        let before: f64 = self.column_widths[..column]
            .iter()
            .map(|&width| f64::from(width))
            .sum();
        let x = self.cells.left() + (before as f32 - self.horizontal_scroll) * self.scale;
        Rect::from_min_size(
            Pos2::new(x, self.cells.top()),
            Vec2::new(
                self.column_widths[column] * self.scale,
                self.row_height * self.scale,
            ),
        )
    }
}
