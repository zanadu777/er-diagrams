//! Adapted from GridCraft's `grid/show.rs` at revision
//! a4d025e7789e636f4cbe2f21ae02f5d20751c9ae. See `GRIDCRAFT-LICENSE-MIT`.

use egui::{Align2, Color32, FontId, Painter, Rect, Shape, Stroke, pos2, vec2};
use gridcraft_engine::{
    Selection,
    core::{CellRef, col_to_letters},
    model::Sheet,
};

use super::viewport::Viewport;

pub fn paint(
    painter: &Painter,
    viewport: &Viewport,
    sheet: &Sheet,
    selection: &Selection,
    heading_rect: Rect,
    font: FontId,
    dark: bool,
) {
    if !sheet.show_headings {
        return;
    }
    let cells = viewport.cells;
    let top = Rect::from_min_max(
        pos2(cells.left(), heading_rect.top()),
        pos2(cells.right(), cells.top()),
    );
    let left = Rect::from_min_max(
        pos2(heading_rect.left(), cells.top()),
        pos2(cells.left(), cells.bottom()),
    );
    let (background, text, line, selected_background, selected_text, full_background, accent) =
        if dark {
            (
                48,
                204,
                69,
                69,
                Color32::from_rgb(111, 211, 154),
                Color32::from_rgb(46, 85, 62),
                Color32::from_rgb(92, 197, 135),
            )
        } else {
            (
                248,
                66,
                214,
                225,
                Color32::from_rgb(11, 94, 49),
                Color32::from_rgb(200, 230, 211),
                Color32::from_rgb(16, 124, 65),
            )
        };
    let background = Color32::from_gray(background);
    let text = Color32::from_gray(text);
    let line = Stroke::new(1.0, Color32::from_gray(line));
    painter.rect_filled(top, 0.0, background);
    painter.rect_filled(left, 0.0, background);
    let first_row = viewport.visible_rows().next();
    let first_column = viewport.visible_columns().next();
    if let Some(row) = first_row {
        for column in viewport.visible_columns() {
            let cell = CellRef::new(row, column);
            let source = viewport.cell_rect(sheet, cell);
            let rect = Rect::from_min_size(
                pos2(source.left(), top.top()),
                vec2(source.width(), top.height()),
            );
            let pane = viewport.pane_clip(cell);
            let clip = Rect::from_min_max(
                pos2(pane.left(), top.top()),
                pos2(pane.right(), top.bottom()),
            );
            let p = painter.with_clip_rect(clip.intersect(painter.clip_rect()));
            let selected = selection
                .ranges
                .iter()
                .any(|r| column >= r.start.col && column <= r.end.col);
            let full = selection
                .ranges
                .iter()
                .any(|r| r.is_full_cols() && column >= r.start.col && column <= r.end.col);
            if selected {
                p.rect_filled(
                    rect,
                    0.0,
                    if full {
                        full_background
                    } else {
                        Color32::from_gray(selected_background)
                    },
                );
                p.line_segment(
                    [
                        pos2(rect.left(), rect.bottom() - 1.0),
                        pos2(rect.right(), rect.bottom() - 1.0),
                    ],
                    Stroke::new(2.0, accent),
                );
            }
            p.line_segment(
                [
                    pos2(rect.right() - 0.5, rect.top() + 3.0),
                    pos2(rect.right() - 0.5, rect.bottom()),
                ],
                line,
            );
            for x in [
                (column > 0 && sheet.col_width(column - 1) <= 0.0).then_some(rect.left()),
                column
                    .checked_add(1)
                    .filter(|&next| sheet.col_width(next) <= 0.0)
                    .map(|_| rect.right()),
            ]
            .into_iter()
            .flatten()
            {
                for dx in [-1.5, 1.5] {
                    p.line_segment(
                        [pos2(x + dx, rect.top() + 3.0), pos2(x + dx, rect.bottom())],
                        Stroke::new(1.0, text.gamma_multiply(0.6)),
                    );
                }
            }
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                col_to_letters(column),
                font.clone(),
                if selected { selected_text } else { text },
            );
        }
    }
    if let Some(column) = first_column {
        for row in viewport.visible_rows() {
            let cell = CellRef::new(row, column);
            let source = viewport.cell_rect(sheet, cell);
            let rect = Rect::from_min_size(
                pos2(left.left(), source.top()),
                vec2(left.width(), source.height()),
            );
            let pane = viewport.pane_clip(cell);
            let clip = Rect::from_min_max(
                pos2(left.left(), pane.top()),
                pos2(left.right(), pane.bottom()),
            );
            let p = painter.with_clip_rect(clip.intersect(painter.clip_rect()));
            let selected = selection
                .ranges
                .iter()
                .any(|r| row >= r.start.row && row <= r.end.row);
            let full = selection
                .ranges
                .iter()
                .any(|r| r.is_full_rows() && row >= r.start.row && row <= r.end.row);
            if selected {
                p.rect_filled(
                    rect,
                    0.0,
                    if full {
                        full_background
                    } else {
                        Color32::from_gray(selected_background)
                    },
                );
                p.line_segment(
                    [
                        pos2(rect.right() - 1.0, rect.top()),
                        pos2(rect.right() - 1.0, rect.bottom()),
                    ],
                    Stroke::new(2.0, accent),
                );
            }
            p.line_segment(
                [
                    pos2(rect.left() + 3.0, rect.bottom() - 0.5),
                    pos2(rect.right(), rect.bottom() - 0.5),
                ],
                line,
            );
            for y in [
                (row > 0 && sheet.row_height(row - 1) <= 0.0).then_some(rect.top()),
                row.checked_add(1)
                    .filter(|&next| sheet.row_height(next) <= 0.0)
                    .map(|_| rect.bottom()),
            ]
            .into_iter()
            .flatten()
            {
                for dy in [-1.5, 1.5] {
                    p.line_segment(
                        [pos2(rect.left() + 3.0, y + dy), pos2(rect.right(), y + dy)],
                        Stroke::new(1.0, text.gamma_multiply(0.6)),
                    );
                }
            }
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                (u64::from(row) + 1).to_string(),
                font.clone(),
                if selected { selected_text } else { text },
            );
        }
    }
    let corner = Rect::from_min_max(heading_rect.min, cells.min);
    painter.rect_filled(corner, 0.0, background);
    painter.add(Shape::convex_polygon(
        vec![
            pos2(corner.right() - 3.0, corner.top() + 5.0),
            pos2(corner.right() - 3.0, corner.bottom() - 3.0),
            pos2(corner.left() + 7.0, corner.bottom() - 3.0),
        ],
        Color32::from_gray(190),
        Stroke::NONE,
    ));
    painter.line_segment(
        [
            pos2(heading_rect.left(), cells.top() - 0.5),
            pos2(heading_rect.right(), cells.top() - 0.5),
        ],
        line,
    );
    painter.line_segment(
        [
            pos2(cells.left() - 0.5, heading_rect.top()),
            pos2(cells.left() - 0.5, heading_rect.bottom()),
        ],
        line,
    );
}
