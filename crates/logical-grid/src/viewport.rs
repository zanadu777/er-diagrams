//! Worksheet viewport geometry adapted from GridCraft's `grid/geo.rs`,
//! revision a4d025e7789e636f4cbe2f21ae02f5d20751c9ae, under the MIT license.
//! See `GRIDCRAFT-LICENSE-MIT`.

use egui::{Pos2, Rect, Vec2, pos2};
use gridcraft_engine::{
    core::{CellRef, MAX_COLS, MAX_ROWS},
    model::{LineIndex, Sheet},
};

pub struct Viewport {
    pub cells: Rect,
    pub scale: f32,
    pub scroll: Vec2,
    pub frozen_rows: u32,
    pub frozen_columns: u32,
    pub frozen_width: f32,
    pub frozen_height: f32,
    pub rows: LineIndex,
    pub columns: LineIndex,
}

impl Viewport {
    pub fn new(sheet: &Sheet, cells: Rect, scale: f32, scroll: Vec2) -> Self {
        let rows = LineIndex::new(&sheet.rows, sheet.default_row_height, MAX_ROWS);
        let columns = LineIndex::new(&sheet.cols, sheet.default_col_width, MAX_COLS);
        let (frozen_rows, frozen_columns) = sheet.freeze.unwrap_or((0, 0));
        Self {
            cells,
            scale,
            scroll,
            frozen_rows,
            frozen_columns,
            frozen_width: columns.start(frozen_columns) as f32 * scale,
            frozen_height: rows.start(frozen_rows) as f32 * scale,
            rows,
            columns,
        }
    }

    pub fn cell_rect(&self, sheet: &Sheet, cell: CellRef) -> Rect {
        let x = if cell.col < self.frozen_columns {
            self.cells.left() + self.columns.start(cell.col) as f32 * self.scale
        } else {
            self.cells.left()
                + self.frozen_width
                + (self.columns.start(cell.col) as f32
                    - self.columns.start(self.frozen_columns) as f32
                    - self.scroll.x)
                    * self.scale
        };
        let y = if cell.row < self.frozen_rows {
            self.cells.top() + self.rows.start(cell.row) as f32 * self.scale
        } else {
            self.cells.top()
                + self.frozen_height
                + (self.rows.start(cell.row) as f32
                    - self.rows.start(self.frozen_rows) as f32
                    - self.scroll.y)
                    * self.scale
        };
        Rect::from_min_size(
            pos2(x, y),
            Vec2::new(
                sheet.col_width(cell.col) * self.scale,
                sheet.row_height(cell.row) * self.scale,
            ),
        )
    }

    pub fn cell_at(&self, point: Pos2) -> Option<CellRef> {
        if !self.cells.contains(point) {
            return None;
        }
        let x = (point.x - self.cells.left()) / self.scale;
        let y = (point.y - self.cells.top()) / self.scale;
        let column = if x < self.frozen_width / self.scale {
            self.columns.at(x.max(0.0) as f64)
        } else {
            self.columns.at(self.columns.start(self.frozen_columns)
                + self.scroll.x as f64
                + (x - self.frozen_width / self.scale) as f64)
        };
        let row = if y < self.frozen_height / self.scale {
            self.rows.at(y.max(0.0) as f64)
        } else {
            self.rows.at(self.rows.start(self.frozen_rows)
                + self.scroll.y as f64
                + (y - self.frozen_height / self.scale) as f64)
        };
        Some(CellRef::new(row, column))
    }

    pub fn pane_clip(&self, cell: CellRef) -> Rect {
        let split_x = (self.cells.left() + self.frozen_width).min(self.cells.right());
        let split_y = (self.cells.top() + self.frozen_height).min(self.cells.bottom());
        Rect::from_min_max(
            pos2(
                if cell.col < self.frozen_columns {
                    self.cells.left()
                } else {
                    split_x
                },
                if cell.row < self.frozen_rows {
                    self.cells.top()
                } else {
                    split_y
                },
            ),
            pos2(
                if cell.col < self.frozen_columns {
                    split_x
                } else {
                    self.cells.right()
                },
                if cell.row < self.frozen_rows {
                    split_y
                } else {
                    self.cells.bottom()
                },
            ),
        )
    }

    pub fn visible_rows(&self) -> impl Iterator<Item = u32> + '_ {
        let frozen_end = self.frozen_rows.min(MAX_ROWS);
        let start = self.rows.start(frozen_end) + self.scroll.y as f64;
        let first = self.rows.at(start).max(frozen_end);
        let height = (self.cells.height() - self.frozen_height).max(0.0) / self.scale;
        let last = self.rows.at(start + height as f64);
        self.rows
            .visible(0, frozen_end.saturating_sub(1))
            .take_while(move |&row| row < frozen_end)
            .chain(self.rows.visible(first, last))
    }

    pub fn visible_columns(&self) -> impl Iterator<Item = u32> + '_ {
        let frozen_end = self.frozen_columns.min(MAX_COLS);
        let start = self.columns.start(frozen_end) + self.scroll.x as f64;
        let first = self.columns.at(start).max(frozen_end);
        let width = (self.cells.width() - self.frozen_width).max(0.0) / self.scale;
        let last = self.columns.at(start + width as f64);
        self.columns
            .visible(0, frozen_end.saturating_sub(1))
            .take_while(move |&column| column < frozen_end)
            .chain(self.columns.visible(first, last))
    }
}
