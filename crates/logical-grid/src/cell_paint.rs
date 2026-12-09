//! Read-only cell painting adapted from GridCraft's `grid/quadrant.rs` and
//! `grid/cell_paint.rs`, revision a4d025e7789e636f4cbe2f21ae02f5d20751c9ae.
//! See `GRIDCRAFT-LICENSE-MIT`.

use egui::{Color32, FontFamily, FontId, Painter, Stroke, pos2};
use gridcraft_engine::{
    core::{CellRef, Value},
    model::{HAlign, PatternType, Sheet, VAlign, Workbook},
    tables::{shown_edges, table_cell_shown_style},
};

use super::viewport::Viewport;

pub fn paint_gridlines(painter: &Painter, viewport: &Viewport, sheet: &Sheet) {
    if !sheet.show_gridlines {
        return;
    }
    let rows: Vec<_> = viewport.visible_rows().collect();
    let columns: Vec<_> = viewport.visible_columns().collect();
    let mut panes: Vec<(egui::Rect, Vec<u32>, Vec<u32>)> = Vec::new();
    for &row in &rows {
        for &column in &columns {
            let clip = viewport.pane_clip(CellRef::new(row, column));
            let index = panes.iter().position(|pane| pane.0 == clip);
            let pane = match index {
                Some(index) => &mut panes[index],
                None => {
                    panes.push((clip, Vec::new(), Vec::new()));
                    panes.last_mut().expect("pane was just inserted")
                }
            };
            if !pane.1.contains(&row) {
                pane.1.push(row);
            }
            if !pane.2.contains(&column) {
                pane.2.push(column);
            }
        }
    }
    let stroke = Stroke::new(1.0, Color32::from_gray(225));
    for (clip, rows, columns) in panes {
        let (Some(&first_row), Some(&last_row), Some(&first_col), Some(&last_col)) =
            (rows.first(), rows.last(), columns.first(), columns.last())
        else {
            continue;
        };
        let first = viewport.cell_rect(sheet, CellRef::new(first_row, first_col));
        let last = viewport.cell_rect(sheet, CellRef::new(last_row, last_col));
        let painter = painter.with_clip_rect(clip.intersect(painter.clip_rect()));
        for x in columns
            .iter()
            .map(|&col| {
                viewport
                    .cell_rect(sheet, CellRef::new(first_row, col))
                    .left()
            })
            .chain([last.right()])
        {
            let x = x.round() - 0.5;
            painter.line_segment([pos2(x, first.top()), pos2(x, last.bottom())], stroke);
        }
        for y in rows
            .iter()
            .map(|&row| {
                viewport
                    .cell_rect(sheet, CellRef::new(row, first_col))
                    .top()
            })
            .chain([last.bottom()])
        {
            let y = y.round() - 0.5;
            painter.line_segment([pos2(first.left(), y), pos2(last.right(), y)], stroke);
        }
    }
}

pub fn paint_table_backgrounds(
    painter: &Painter,
    viewport: &Viewport,
    workbook: &Workbook,
    sheet: &Sheet,
    sheet_index: usize,
) {
    let columns: Vec<_> = viewport.visible_columns().collect();
    let edges: Vec<_> = sheet
        .tables
        .iter()
        .map(|table| shown_edges(sheet, table))
        .collect();
    for row in viewport.visible_rows() {
        for &column in &columns {
            let cell = CellRef::new(row, column);
            let Some((table_index, table)) = sheet
                .tables
                .iter()
                .enumerate()
                .find(|(_, table)| table.range.contains(cell))
            else {
                continue;
            };
            let style =
                table_cell_shown_style(workbook, sheet_index, table, edges[table_index], cell);
            let Some(rgb) = (style.fill.pattern == PatternType::Solid)
                .then(|| style.fill.fg.resolve(&workbook.theme))
                .flatten()
            else {
                continue;
            };
            let rect = viewport.cell_rect(sheet, cell);
            let clip = viewport.pane_clip(cell).intersect(painter.clip_rect());
            if rect.intersects(clip) {
                painter.with_clip_rect(clip).rect_filled(
                    rect,
                    0.0,
                    Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                );
            }
        }
    }
}

pub fn paint_selection(
    painter: &Painter,
    viewport: &Viewport,
    sheet: &Sheet,
    selection: &gridcraft_engine::Selection,
    dark: bool,
) {
    let columns: Vec<_> = viewport.visible_columns().collect();
    let outline = Color32::from_rgb(16, 124, 65);
    let fill = Color32::from_rgba_unmultiplied(16, 124, 65, if dark { 36 } else { 28 });
    for row in viewport.visible_rows() {
        for &column in &columns {
            let cell = CellRef::new(row, column);
            let rect = viewport.cell_rect(sheet, cell);
            let clip = viewport.pane_clip(cell).intersect(painter.clip_rect());
            if !rect.intersects(clip) {
                continue;
            }
            let p = painter.with_clip_rect(clip);
            if cell != selection.active && selection.contains(cell) {
                p.rect_filled(rect, 0.0, fill);
            }
            let range = selection.current();
            if !range.contains(cell) {
                continue;
            }
            let stroke = Stroke::new(2.0, outline);
            if column == range.start.col {
                p.line_segment([rect.left_top(), rect.left_bottom()], stroke);
            }
            if column == range.end.col {
                p.line_segment([rect.right_top(), rect.right_bottom()], stroke);
            }
            if row == range.start.row {
                p.line_segment([rect.left_top(), rect.right_top()], stroke);
            }
            if row == range.end.row {
                p.line_segment([rect.left_bottom(), rect.right_bottom()], stroke);
            }
        }
    }
}

pub fn paint_table_text(
    painter: &Painter,
    viewport: &Viewport,
    workbook: &Workbook,
    sheet: &Sheet,
    sheet_index: usize,
    font_family: impl Fn(&str, bool, bool) -> FontFamily,
) {
    let columns: Vec<_> = viewport.visible_columns().collect();
    let edges: Vec<_> = sheet
        .tables
        .iter()
        .map(|table| shown_edges(sheet, table))
        .collect();
    for row in viewport.visible_rows() {
        for &column in &columns {
            let cell = CellRef::new(row, column);
            let Some((index, table)) = sheet
                .tables
                .iter()
                .enumerate()
                .find(|(_, table)| table.range.contains(cell))
            else {
                continue;
            };
            let value = sheet.value(cell);
            if value.is_empty() {
                continue;
            }
            let style = table_cell_shown_style(workbook, sheet_index, table, edges[index], cell);
            let rect = viewport.cell_rect(sheet, cell);
            let clip = rect
                .intersect(viewport.pane_clip(cell))
                .intersect(painter.clip_rect());
            if !clip.is_positive() {
                continue;
            }
            let font = FontId::new(
                style.font.size * 96.0 / 72.0 * viewport.scale,
                font_family(&style.font.name, style.font.bold, style.font.italic),
            );
            let text_color = style
                .font
                .color
                .resolve(&workbook.theme)
                .map_or(Color32::BLACK, |[r, g, b]| Color32::from_rgb(r, g, b));
            let numeric = matches!(value, Value::Number(_));
            let text = if let Value::Number(number) = value {
                let char_width = painter
                    .layout_no_wrap("0".into(), font.clone(), text_color)
                    .size()
                    .x
                    .max(1.0);
                let max_chars = ((rect.width() - 4.0) / char_width).floor().max(1.0) as usize;
                gridcraft_engine::numfmt::format_general_fit(number, max_chars.min(11))
                    .unwrap_or_else(|| "#".repeat(max_chars))
            } else {
                value.display()
            };
            let text: String = text
                .chars()
                .filter(|ch| *ch != '\n' && *ch != '\r')
                .collect();
            let mut galley = painter.layout_no_wrap(text, font.clone(), text_color);
            let pad = 2.5 * viewport.scale;
            if numeric && galley.size().x > rect.width() - 2.0 * pad {
                let hash_width = painter
                    .layout_no_wrap("#".into(), font.clone(), text_color)
                    .size()
                    .x
                    .max(1.0);
                let count = ((rect.width() - 2.0 * pad) / hash_width).floor().max(1.0) as usize;
                galley = painter.layout_no_wrap("#".repeat(count), font, text_color);
            }
            let indent = style.align.indent as f32 * 9.0 * viewport.scale;
            let x = match style.align.h {
                HAlign::Center | HAlign::CenterAcross | HAlign::Distributed => {
                    rect.center().x - galley.size().x / 2.0
                }
                HAlign::Right => rect.right() - pad - galley.size().x - indent,
                HAlign::General if numeric => rect.right() - pad - galley.size().x - indent,
                _ => rect.left() + pad + indent,
            };
            let (glyph_top, glyph_bottom) = galley
                .rows
                .first()
                .and_then(|row| {
                    row.glyphs.first().map(|glyph| {
                        let top = row.pos.y + glyph.pos.y - glyph.font_ascent;
                        (top, top + glyph.font_height)
                    })
                })
                .unwrap_or((0.0, galley.size().y));
            let top = rect.top() + 1.5 * viewport.scale;
            let bottom = rect.bottom() - (glyph_bottom - glyph_top) - 0.5 * viewport.scale;
            let y = match style.align.v {
                VAlign::Top => top,
                VAlign::Center | VAlign::Justify | VAlign::Distributed => (top + bottom) / 2.0,
                VAlign::Bottom => bottom,
            }
            .max(top)
                - glyph_top;
            painter
                .with_clip_rect(clip)
                .galley(pos2(x, y), galley, text_color);
        }
    }
}
