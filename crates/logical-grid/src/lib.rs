use std::{collections::BTreeSet, sync::Arc};

use gridcraft_engine::{
    Session,
    core::{CellRef, Value},
};
use gridcraft_ui_egui::{Services, SheetApp};
use serde_json::json;

const HEADERS: [&str; 6] = [
    "Table Name",
    "Foreign keys out",
    "Foreign keys in",
    "Number of columns",
    "Key tables",
    "Articulation level",
];
const COLUMN_WIDTHS: [u32; 6] = [230, 180, 180, 210, 200, 200];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: u64,
    pub name: String,
    pub foreign_keys_out: usize,
    pub foreign_keys_in: usize,
    pub columns: usize,
    pub tables_in_key: usize,
    pub articulation_level: usize,
}

pub struct LogicalGrid {
    app: SheetApp,
    rows: Option<Vec<Row>>,
    fonts_installed: bool,
    excluded: [BTreeSet<String>; 6],
    sort: Option<(usize, bool)>,
    view_changed: bool,
    filter_draft: Option<FilterDraft>,
    column_order: [usize; 6],
    column_layout: [Option<gridcraft_engine::model::LineInfo>; 6],
}

struct FilterDraft {
    column: usize,
    excluded: BTreeSet<String>,
    search: String,
}

impl Default for LogicalGrid {
    fn default() -> Self {
        let mut session = Session::new();
        session.new_workbook();
        Self {
            app: SheetApp::new(session, Services::default()),
            rows: None,
            fonts_installed: false,
            excluded: Default::default(),
            sort: None,
            view_changed: false,
            filter_draft: None,
            column_order: [0, 1, 2, 3, 4, 5],
            column_layout: Default::default(),
        }
    }
}

impl LogicalGrid {
    /// Shows controls for the order and visibility of the logical grid columns.
    pub fn column_controls(&mut self, ui: &mut egui::Ui) {
        egui::containers::menu::MenuButton::new("Columns")
            .config(
                egui::containers::menu::MenuConfig::default()
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
            )
            .ui(ui, |ui| {
                ui.label("Show or hide columns and change their order");
                ui.separator();
                for position in 0..self.column_order.len() {
                    let column = self.column_order[position];
                    ui.horizontal(|ui| {
                        let info = self.column_layout[column].get_or_insert_with(|| {
                            gridcraft_engine::model::LineInfo {
                                size: Some(COLUMN_WIDTHS[column] as f32),
                                custom: true,
                                ..Default::default()
                            }
                        });
                        let mut visible = !info.hidden;
                        if ui.checkbox(&mut visible, HEADERS[column]).changed() {
                            info.hidden = !visible;
                            if visible && info.size == Some(0.0) {
                                info.size = Some(COLUMN_WIDTHS[column] as f32);
                            }
                            self.view_changed = true;
                        }
                        if ui
                            .add_enabled(position > 0, egui::Button::new("<"))
                            .on_hover_text("Move column left")
                            .clicked()
                        {
                            self.column_order.swap(position, position - 1);
                            self.view_changed = true;
                        }
                        if ui
                            .add_enabled(position + 1 < HEADERS.len(), egui::Button::new(">"))
                            .on_hover_text("Move column right")
                            .clicked()
                        {
                            self.column_order.swap(position, position + 1);
                            self.view_changed = true;
                        }
                    });
                }
            });
    }

    /// Exports the current filtered and sorted view as an editable Excel workbook.
    pub fn export_xlsx(&mut self, rows: &[Row]) -> Result<Vec<u8>, String> {
        if self.rows.as_deref() != Some(rows) || self.view_changed {
            self.replace_rows(rows)?;
            self.view_changed = false;
        }
        let mut workbook = self
            .app
            .session
            .active()
            .ok_or("GridCraft lost the workbook.")?
            .wb
            .as_ref()
            .clone();
        let sheet = workbook
            .sheet_mut(0)
            .ok_or("GridCraft lost the worksheet.")?;
        sheet.name = "Logical grid".into();
        sheet.protection = None;
        sheet
            .tables
            .first_mut()
            .ok_or("GridCraft lost the formatted table.")?
            .filter_button = true;
        gridcraft_engine::io::save_bytes(&workbook, "logical-grid.xlsx")
            .map_err(|error| format!("Could not create Excel workbook: {error}"))
    }

    pub fn show(&mut self, ui: &mut egui::Ui, rows: &[Row]) -> Result<(), String> {
        if self.rows.as_deref() != Some(rows) || self.view_changed {
            self.replace_rows(rows)?;
            self.view_changed = false;
        }

        if !self.fonts_installed {
            let mut fonts = egui::FontDefinitions::default();
            let craft = gridcraft_ui_egui::theme::font_definitions();
            fonts.font_data.extend(craft.font_data);
            for (family, names) in craft.families {
                if matches!(family, egui::FontFamily::Name(_)) {
                    fonts.families.insert(family, names);
                }
            }
            ui.ctx().set_fonts(fonts);
            ui.ctx().request_repaint();
            self.fonts_installed = true;
            return Ok(());
        }
        let visible_width =
            (ui.available_width() - 42.0).max(0.0) / gridcraft_ui_egui::grid::DISPLAY_SCALE;
        let sheet = self
            .app
            .session
            .active()
            .and_then(|doc| doc.wb.sheet(0))
            .ok_or("GridCraft lost the worksheet.")?;
        let sheet_width: f32 = (0..HEADERS.len())
            .map(|column| sheet.col_width(column as u32))
            .sum();
        let max_scroll = (sheet_width - visible_width).max(0.0);
        if max_scroll > 0.0 {
            if let Some(view) = self.app.view_mut() {
                ui.add(
                    egui::Slider::new(&mut view.scroll.x, 0.0..=max_scroll)
                        .text("Horizontal scroll"),
                );
            }
        } else if let Some(view) = self.app.view_mut() {
            view.scroll.x = 0.0;
        }
        let workbook = self
            .app
            .session
            .active()
            .ok_or("GridCraft lost the workbook.")?
            .wb
            .clone();
        gridcraft_ui_egui::grid::show(&mut self.app, ui);
        self.keep_column_layout(workbook)?;
        if self.app.message.as_ref().is_some_and(|(_, message)| {
            message == "The cell or chart you're trying to change is on a protected sheet."
        }) {
            self.app.message = None;
        }
        gridcraft_ui_egui::widgets::message_box(&mut self.app, ui.ctx());
        self.filter_headers(ui, rows)?;
        Ok(())
    }

    fn keep_column_layout(
        &mut self,
        workbook: Arc<gridcraft_engine::model::Workbook>,
    ) -> Result<(), String> {
        let doc = self
            .app
            .session
            .active_mut()
            .ok_or("GridCraft lost the workbook.")?;
        if !Arc::ptr_eq(&workbook, &doc.wb) {
            let changed_sheet = doc.wb.sheet(0).ok_or("GridCraft lost the worksheet.")?;
            for (position, &column) in self.column_order.iter().enumerate() {
                self.column_layout[column] = changed_sheet.cols.get(&(position as u32)).cloned();
            }
            doc.wb = workbook;
            let sheet = Arc::make_mut(&mut doc.wb)
                .sheet_mut(0)
                .ok_or("GridCraft lost the worksheet.")?;
            for (position, &column) in self.column_order.iter().enumerate() {
                if let Some(info) = &self.column_layout[column] {
                    sheet.cols.insert(position as u32, info.clone());
                } else {
                    sheet.cols.remove(&(position as u32));
                }
            }
            doc.undo.clear();
            doc.redo.clear();
        }
        Ok(())
    }

    fn replace_rows(&mut self, rows: &[Row]) -> Result<(), String> {
        if rows.len() >= gridcraft_engine::core::MAX_ROWS as usize {
            return Err("The logical grid exceeds the spreadsheet row limit.".into());
        }
        let scroll = self.app.view().scroll;
        let mut visible: Vec<&Row> = rows
            .iter()
            .filter(|row| {
                (0..HEADERS.len())
                    .all(|column| !self.excluded[column].contains(&value(row, column)))
            })
            .collect();
        if let Some((column, descending)) = self.sort {
            visible.sort_by(|a, b| {
                let order = match column {
                    0 => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                    1 => a.foreign_keys_out.cmp(&b.foreign_keys_out),
                    2 => a.foreign_keys_in.cmp(&b.foreign_keys_in),
                    3 => a.columns.cmp(&b.columns),
                    4 => a.tables_in_key.cmp(&b.tables_in_key),
                    5 => a.articulation_level.cmp(&b.articulation_level),
                    _ => unreachable!("invalid logical grid column"),
                };
                if descending { order.reverse() } else { order }
            });
        }
        let mut session = Session::new();
        session.new_workbook();
        {
            let doc = session
                .active_mut()
                .ok_or("GridCraft did not create a workbook.")?;
            let workbook = Arc::make_mut(&mut doc.wb);
            let sheet = workbook
                .sheet_mut(0)
                .ok_or("GridCraft did not create a worksheet.")?;
            sheet.freeze = Some((1, 0));
            for (position, &column) in self.column_order.iter().enumerate() {
                sheet.set_value(
                    CellRef::new(0, position as u32),
                    Value::from(HEADERS[column]),
                );
            }
            for (index, row) in visible.iter().enumerate() {
                let values = [
                    Value::from(row.name.clone()),
                    Value::Number(row.foreign_keys_out as f64),
                    Value::Number(row.foreign_keys_in as f64),
                    Value::Number(row.columns as f64),
                    Value::Number(row.tables_in_key as f64),
                    Value::Number(row.articulation_level as f64),
                ];
                for (position, &column) in self.column_order.iter().enumerate() {
                    sheet.set_value(
                        CellRef::new(index as u32 + 1, position as u32),
                        values[column].clone(),
                    );
                }
            }
        }
        session
            .run(
                "insert.table",
                json!({"range": format!("A1:F{}", visible.len() + 1), "header": true}),
            )
            .map_err(|error| format!("Could not format the logical grid: {error}"))?;
        for (position, &column) in self.column_order.iter().enumerate() {
            let letter = char::from(b'A' + position as u8);
            session
                .run(
                    "home.columnWidth",
                    json!({"cols": format!("{letter}:{letter}"), "width": COLUMN_WIDTHS[column]}),
                )
                .map_err(|error| format!("Could not size the logical grid: {error}"))?;
        }
        {
            let doc = session.active_mut().ok_or("GridCraft lost the workbook.")?;
            let sheet = Arc::make_mut(&mut doc.wb)
                .sheet_mut(0)
                .ok_or("GridCraft lost the worksheet.")?;
            for (position, &column) in self.column_order.iter().enumerate() {
                if let Some(info) = &self.column_layout[column] {
                    sheet.cols.insert(position as u32, info.clone());
                } else {
                    self.column_layout[column] = sheet.cols.get(&(position as u32)).cloned();
                }
            }
            if let Some(table) = sheet.tables.first_mut() {
                table.filter_button = false;
            } else {
                return Err("GridCraft did not create the formatted table.".into());
            }
        }
        session
            .run("review.protectSheet", json!({"formatColumns": true}))
            .map_err(|error| format!("Could not protect the logical grid: {error}"))?;
        let doc = session.active_mut().ok_or("GridCraft lost the workbook.")?;
        doc.undo.clear();
        doc.redo.clear();
        self.app = SheetApp::new(session, Services::default());
        if let Some(view) = self.app.view_mut() {
            view.scroll = scroll;
        }
        self.rows = Some(rows.to_vec());
        Ok(())
    }

    fn filter_headers(&mut self, ui: &mut egui::Ui, rows: &[Row]) -> Result<(), String> {
        let geo = match self.app.grid.geo.clone() {
            Some(geo) => geo,
            None => return Ok(()),
        };
        let sheet = self
            .app
            .session
            .active()
            .and_then(|doc| doc.wb.sheet(0))
            .ok_or("GridCraft lost the worksheet.")?;
        let buttons: Vec<_> = self
            .column_order
            .iter()
            .enumerate()
            .map(|(position, &column)| {
                let cell = geo.cell_rect(sheet, CellRef::new(0, position as u32));
                let size = (cell.height() - 4.0).clamp(0.0, 17.0);
                (
                    column,
                    sheet.col_width(position as u32),
                    egui::Rect::from_min_size(
                        egui::pos2(cell.right() - size - 2.0, cell.center().y - size / 2.0),
                        egui::vec2(size, size),
                    ),
                )
            })
            .collect();
        for (column, width, rect) in buttons {
            if width <= 0.0 || rect.width() < 4.0 || !geo.cells.contains_rect(rect) {
                continue;
            }
            let values: BTreeSet<_> = rows
                .iter()
                .filter(|row| {
                    (0..HEADERS.len()).all(|other| {
                        other == column || !self.excluded[other].contains(&value(row, other))
                    })
                })
                .map(|row| value(row, column))
                .collect();
            egui::Area::new(egui::Id::unique(("logical_grid_filter", column)))
                .order(egui::Order::Foreground)
                .fixed_pos(rect.min)
                .show(ui.ctx(), |ui| {
                    ui.set_visuals(egui::Visuals::light());
                    let (button_rect, response) =
                        ui.allocate_exact_size(rect.size(), egui::Sense::click());
                    let painter = ui.painter();
                    let background = if response.hovered() {
                        egui::Color32::from_rgb(220, 235, 244)
                    } else {
                        egui::Color32::from_gray(248)
                    };
                    painter.rect_filled(button_rect, 1.0, background);
                    painter.rect_stroke(
                        button_rect,
                        1.0,
                        egui::Stroke::new(1.0, egui::Color32::from_gray(160)),
                        egui::StrokeKind::Inside,
                    );
                    let center = button_rect.center();
                    let ink = egui::Color32::from_gray(75);
                    if self.excluded[column].is_empty() {
                        painter.add(egui::Shape::convex_polygon(
                            vec![
                                center + egui::vec2(-3.5, -1.5),
                                center + egui::vec2(3.5, -1.5),
                                center + egui::vec2(0.0, 2.0),
                            ],
                            ink,
                            egui::Stroke::NONE,
                        ));
                    } else {
                        painter.add(egui::Shape::convex_polygon(
                            vec![
                                center + egui::vec2(-4.0, -3.0),
                                center + egui::vec2(4.0, -3.0),
                                center + egui::vec2(1.2, 0.5),
                                center + egui::vec2(-1.2, 0.5),
                            ],
                            ink,
                            egui::Stroke::NONE,
                        ));
                        painter.rect_filled(
                            egui::Rect::from_min_max(
                                center + egui::vec2(-1.2, 0.0),
                                center + egui::vec2(1.2, 3.5),
                            ),
                            0.0,
                            ink,
                        );
                    }
                    let menu = egui::Popup::menu(&response)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                            ui.spacing_mut().button_padding = egui::vec2(6.0, 3.0);
                            ui.set_min_width(230.0);
                            if self
                                .filter_draft
                                .as_ref()
                                .is_none_or(|draft| draft.column != column)
                            {
                                self.filter_draft = Some(FilterDraft {
                                    column,
                                    excluded: self.excluded[column].clone(),
                                    search: String::new(),
                                });
                            }
                            let draft = self.filter_draft.as_mut().unwrap();
                            let (ascending, descending) = if is_numeric(column) {
                                ("Sort Smallest to Largest", "Sort Largest to Smallest")
                            } else {
                                ("Sort A to Z", "Sort Z to A")
                            };
                            if filter_menu_action(
                                ui,
                                ascending,
                                FilterIcon::Sort {
                                    descending: false,
                                    numeric: is_numeric(column),
                                },
                                true,
                            )
                            .clicked()
                            {
                                self.sort = Some((column, false));
                                self.view_changed = true;
                                ui.close();
                            }
                            if filter_menu_action(
                                ui,
                                descending,
                                FilterIcon::Sort {
                                    descending: true,
                                    numeric: is_numeric(column),
                                },
                                true,
                            )
                            .clicked()
                            {
                                self.sort = Some((column, true));
                                self.view_changed = true;
                                ui.close();
                            }
                            ui.separator();
                            if filter_menu_action(
                                ui,
                                &format!("Clear Filter From \"{}\"", HEADERS[column]),
                                FilterIcon::Clear,
                                !self.excluded[column].is_empty(),
                            )
                            .clicked()
                            {
                                self.excluded[column].clear();
                                self.view_changed = true;
                                ui.close();
                            }
                            ui.separator();
                            ui.add(
                                egui::TextEdit::singleline(&mut draft.search)
                                    .hint_text("Search")
                                    .desired_width(f32::INFINITY),
                            );
                            let search = draft.search.to_lowercase();
                            let matching: Vec<_> = values
                                .iter()
                                .filter(|item| item.to_lowercase().contains(&search))
                                .collect();
                            egui::Frame::new()
                                .fill(egui::Color32::from_gray(248))
                                .stroke(egui::Stroke::new(1.0, egui::Color32::LIGHT_GRAY))
                                .inner_margin(4.0)
                                .show(ui, |ui| {
                                    ui.set_min_width(220.0);
                                    let mut all = !matching.is_empty()
                                        && matching
                                            .iter()
                                            .all(|item| !draft.excluded.contains(*item));
                                    if ui
                                        .add_enabled(
                                            !matching.is_empty(),
                                            egui::Checkbox::new(&mut all, "(Select All)"),
                                        )
                                        .changed()
                                    {
                                        for item in &matching {
                                            if all {
                                                draft.excluded.remove(*item);
                                            } else {
                                                draft.excluded.insert((*item).clone());
                                            }
                                        }
                                    }
                                    egui::ScrollArea::vertical()
                                        .max_height(240.0)
                                        .show(ui, |ui| {
                                            for item in matching {
                                                let mut checked = !draft.excluded.contains(item);
                                                if ui.checkbox(&mut checked, item).changed() {
                                                    if checked {
                                                        draft.excluded.remove(item);
                                                    } else {
                                                        draft.excluded.insert(item.clone());
                                                    }
                                                }
                                            }
                                        });
                                });
                            ui.separator();
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button("Cancel").clicked() {
                                        ui.close();
                                    }
                                    if ui.button("OK").clicked() {
                                        self.excluded[column] = draft.excluded.clone();
                                        self.view_changed = true;
                                        ui.close();
                                    }
                                },
                            );
                        });
                    response.on_hover_text(format!("Sort and filter {}", HEADERS[column]));
                    if menu.is_none()
                        && self
                            .filter_draft
                            .as_ref()
                            .is_some_and(|draft| draft.column == column)
                    {
                        self.filter_draft = None;
                    }
                });
        }
        if self.view_changed {
            ui.ctx().request_repaint();
        }
        Ok(())
    }
}

enum FilterIcon {
    Sort { descending: bool, numeric: bool },
    Clear,
}

fn filter_menu_action(
    ui: &mut egui::Ui,
    label: &str,
    icon: FilterIcon,
    enabled: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 26.0),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let painter = ui.painter();
    if enabled && response.hovered() {
        painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(225, 238, 247));
    }
    let text_color = if enabled {
        egui::Color32::from_gray(25)
    } else {
        egui::Color32::from_gray(150)
    };
    painter.text(
        egui::pos2(rect.left() + 30.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        text_color,
    );
    let origin = egui::pos2(rect.left() + 5.0, rect.center().y);
    match icon {
        FilterIcon::Sort {
            descending,
            numeric,
        } => {
            let (top, bottom) = match (numeric, descending) {
                (true, false) => ("1", "9"),
                (true, true) => ("9", "1"),
                (false, false) => ("A", "Z"),
                (false, true) => ("Z", "A"),
            };
            for (letter, y) in [(top, -5.0), (bottom, 5.0)] {
                painter.text(
                    origin + egui::vec2(4.0, y),
                    egui::Align2::CENTER_CENTER,
                    letter,
                    egui::FontId::proportional(9.0),
                    egui::Color32::from_rgb(20, 105, 165),
                );
            }
            let stroke = egui::Stroke::new(1.0, egui::Color32::from_gray(60));
            let x = origin.x + 14.0;
            painter.line_segment(
                [egui::pos2(x, origin.y - 7.0), egui::pos2(x, origin.y + 7.0)],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(x - 3.0, origin.y + 4.0),
                    egui::pos2(x, origin.y + 7.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(x + 3.0, origin.y + 4.0),
                    egui::pos2(x, origin.y + 7.0),
                ],
                stroke,
            );
        }
        FilterIcon::Clear => {
            let stroke = egui::Stroke::new(1.0, text_color);
            let points = [
                origin + egui::vec2(0.0, -7.0),
                origin + egui::vec2(14.0, -7.0),
                origin + egui::vec2(9.0, -1.0),
                origin + egui::vec2(9.0, 5.0),
                origin + egui::vec2(5.0, 7.0),
                origin + egui::vec2(5.0, -1.0),
                origin + egui::vec2(0.0, -7.0),
            ];
            painter.add(egui::Shape::line(points.to_vec(), stroke));
            painter.line_segment(
                [
                    origin + egui::vec2(12.0, 1.0),
                    origin + egui::vec2(17.0, 6.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    origin + egui::vec2(17.0, 1.0),
                    origin + egui::vec2(12.0, 6.0),
                ],
                stroke,
            );
        }
    }
    response
}

fn value(row: &Row, column: usize) -> String {
    match column {
        0 => row.name.clone(),
        1 => row.foreign_keys_out.to_string(),
        2 => row.foreign_keys_in.to_string(),
        3 => row.columns.to_string(),
        4 => row.tables_in_key.to_string(),
        5 => row.articulation_level.to_string(),
        _ => unreachable!("invalid logical grid column"),
    }
}

fn is_numeric(column: usize) -> bool {
    matches!(column, 1..=5)
}
#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str) -> Row {
        Row {
            id: 1,
            name: name.into(),
            foreign_keys_out: 2,
            foreign_keys_in: 3,
            columns: 4,
            tables_in_key: 0,
            articulation_level: 0,
        }
    }

    #[test]
    fn sheet_has_literal_values_and_rejects_edits() {
        let mut grid = LogicalGrid::default();
        grid.replace_rows(&[row("=not a formula")]).unwrap();
        let sheet = grid.app.session.active().unwrap().wb.sheet(0).unwrap();
        assert_eq!(sheet.value(CellRef::new(1, 0)).display(), "=not a formula");
        assert_eq!(sheet.value(CellRef::new(1, 1)), Value::Number(2.0));
        assert_eq!(sheet.value(CellRef::new(1, 4)), Value::Number(0.0));
        assert!(sheet.is_protected());
        assert!(!sheet.tables[0].filter_button);
        assert!(
            grid.app
                .session
                .run("cell.set", json!({"cell": "A2", "input": "changed"}))
                .is_err()
        );
        grid.replace_rows(&[row("updated")]).unwrap();
        let sheet = grid.app.session.active().unwrap().wb.sheet(0).unwrap();
        assert_eq!(sheet.value(CellRef::new(1, 0)).display(), "updated");
        grid.replace_rows(&[]).unwrap();
    }

    #[test]
    fn grid_uses_banded_table_style() {
        let mut grid = LogicalGrid::default();
        grid.replace_rows(&[row("First"), row("Second")]).unwrap();
        let workbook = &grid.app.session.active().unwrap().wb;
        let sheet = workbook.sheet(0).unwrap();
        let table = &sheet.tables[0];
        assert_eq!(table.style, "TableStyleMedium2");
        assert!(table.header_row && table.banded_rows);
        let style = |row| {
            gridcraft_engine::tables::table_cell_style(workbook, 0, table, CellRef::new(row, 0))
        };
        assert_eq!(
            style(0).fill.fg.resolve(&workbook.theme),
            Some([0x15, 0x60, 0x82])
        );
        assert!(style(0).font.bold);
        assert_ne!(style(1).fill, style(2).fill);
    }

    #[test]
    fn embedded_grid_renders_after_font_setup() {
        let mut grid = LogicalGrid::default();
        let ctx = egui::Context::default();
        let mut displayed = false;
        for _ in 0..3 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900.0, 600.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default()
                        .show(ui, |ui| grid.show(ui, &[row("Customers")]).unwrap());
                },
            );
            assert!(!output.shapes.is_empty());
            fn contains(shape: &egui::Shape, text: &str) -> bool {
                match shape {
                    egui::Shape::Text(value) => value.galley.text() == text,
                    egui::Shape::Vec(shapes) => shapes.iter().any(|shape| contains(shape, text)),
                    _ => false,
                }
            }
            displayed |= output
                .shapes
                .iter()
                .any(|shape| contains(&shape.shape, "Customers"));
            output.textures_delta.clear();
        }
        assert!(
            displayed,
            "the table name must be painted by the embedded grid"
        );
    }

    #[test]
    fn refresh_retains_scroll_and_clears_obsolete_rows() {
        let mut grid = LogicalGrid::default();
        grid.replace_rows(&[row("First"), row("Second")]).unwrap();
        grid.app.view_mut().unwrap().scroll = egui::vec2(12.0, 30.0);
        grid.replace_rows(&[row("Renamed")]).unwrap();
        assert_eq!(grid.app.view().scroll, egui::vec2(12.0, 30.0));
        let sheet = grid.app.session.active().unwrap().wb.sheet(0).unwrap();
        assert_eq!(sheet.value(CellRef::new(1, 0)).display(), "Renamed");
        assert_eq!(sheet.value(CellRef::new(2, 0)), Value::Empty);
    }

    #[test]
    fn editing_through_grid_is_refused() {
        let mut grid = LogicalGrid::default();
        let ctx = egui::Context::default();
        let frame = |grid: &mut LogicalGrid, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900.0, 600.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default()
                        .show(ui, |ui| grid.show(ui, &[row("Customers")]).unwrap());
                },
            );
            output.textures_delta.clear();
            output
        };
        let _ = frame(&mut grid, vec![]);
        let output = frame(&mut grid, vec![]);
        fn position(shape: &egui::Shape) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == "Customers" => {
                    Some(text.pos + egui::vec2(2.0, 2.0))
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(position),
                _ => None,
            }
        }
        let pos = output
            .shapes
            .iter()
            .find_map(|shape| position(&shape.shape))
            .unwrap();
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(
            &mut grid,
            vec![egui::Event::PointerMoved(pos), button(true)],
        );
        let _ = frame(&mut grid, vec![button(false)]);
        assert_eq!(
            grid.app.session.active().unwrap().selection.active,
            CellRef::new(1, 0)
        );
        let _ = frame(
            &mut grid,
            vec![egui::Event::Key {
                key: egui::Key::F2,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(grid.app.message.is_none());
        let _ = frame(&mut grid, vec![egui::Event::Text("Changed".into())]);
        let _ = frame(
            &mut grid,
            vec![egui::Event::Key {
                key: egui::Key::Delete,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(grid.app.message.is_none());
        assert_eq!(
            grid.app
                .session
                .active()
                .unwrap()
                .wb
                .sheet(0)
                .unwrap()
                .value(CellRef::new(1, 0))
                .display(),
            "Customers"
        );
    }

    #[test]
    fn filtering_and_numeric_sort_survive_model_refresh() {
        let mut grid = LogicalGrid::default();
        let mut first = row("First");
        first.foreign_keys_out = 10;
        let mut second = row("Second");
        second.foreign_keys_out = 2;
        second.id = 2;
        let mut third = row("Third");
        third.foreign_keys_out = 1;
        third.id = 3;
        grid.excluded[0].insert("Third".into());
        grid.sort = Some((1, false));
        grid.replace_rows(&[first.clone(), second.clone(), third.clone()])
            .unwrap();
        let sheet = grid.app.session.active().unwrap().wb.sheet(0).unwrap();
        assert_eq!(sheet.value(CellRef::new(1, 0)).display(), "Second");
        assert_eq!(sheet.value(CellRef::new(2, 0)).display(), "First");
        assert_eq!(sheet.value(CellRef::new(3, 0)), Value::Empty);
        first.foreign_keys_out = 1;
        grid.replace_rows(&[first, second, third]).unwrap();
        let sheet = grid.app.session.active().unwrap().wb.sheet(0).unwrap();
        assert_eq!(sheet.value(CellRef::new(1, 0)).display(), "First");
        assert_eq!(sheet.value(CellRef::new(2, 0)).display(), "Second");
        assert_eq!(sheet.value(CellRef::new(3, 0)), Value::Empty);
        assert_eq!(sheet.freeze, Some((1, 0)));
    }

    #[test]
    fn new_columns_sort_filter_reorder_and_export_as_numbers() {
        let mut grid = LogicalGrid::default();
        let mut first = row("First");
        first.tables_in_key = 10;
        first.articulation_level = 1;
        let mut second = row("Second");
        second.id = 2;
        second.tables_in_key = 2;
        second.articulation_level = 3;
        let rows = [first, second];
        for column in [4, 5] {
            assert!(is_numeric(column));
        }
        grid.sort = Some((4, false));
        grid.replace_rows(&rows).unwrap();
        let sheet = grid.app.session.active().unwrap().wb.sheet(0).unwrap();
        assert_eq!(sheet.value(CellRef::new(1, 0)).display(), "Second");
        assert_eq!(sheet.value(CellRef::new(2, 0)).display(), "First");
        grid.sort = Some((5, true));
        grid.excluded[4].insert("10".into());
        grid.column_order.swap(0, 5);
        grid.column_layout[4] = Some(gridcraft_engine::model::LineInfo {
            hidden: true,
            ..Default::default()
        });
        grid.view_changed = true;
        let bytes = grid.export_xlsx(&rows).unwrap();
        let (book, _) = gridcraft_engine::io::open_bytes("export.xlsx", &bytes).unwrap();
        let sheet = book.sheet(0).unwrap();
        assert_eq!(
            sheet.value(CellRef::new(0, 0)).display(),
            "Articulation level"
        );
        assert_eq!(sheet.value(CellRef::new(1, 0)), Value::Number(3.0));
        assert_eq!(sheet.value(CellRef::new(1, 4)), Value::Number(2.0));
        assert_eq!(sheet.value(CellRef::new(1, 5)).display(), "Second");
        assert_eq!(sheet.value(CellRef::new(2, 0)), Value::Empty);
        assert!(sheet.cols[&4].hidden);
    }

    #[test]
    fn column_layout_survives_refresh_filter_sort_and_export() {
        let mut grid = LogicalGrid::default();
        let mut second = row("Second");
        second.id = 2;
        second.foreign_keys_out = 8;
        let rows = [row("First"), second];
        grid.replace_rows(&rows).unwrap();
        let snapshot = grid.app.session.active().unwrap().wb.clone();
        grid.app
            .session
            .run("home.hideColumns", json!({"cols": "B:B"}))
            .unwrap();
        grid.app
            .session
            .run("home.columnWidth", json!({"cols": "A:A", "width": 300}))
            .unwrap();
        grid.keep_column_layout(snapshot).unwrap();
        assert!(grid.app.session.active().unwrap().wb.sheet(0).unwrap().cols[&1].hidden);
        assert!(
            grid.app
                .session
                .run("cell.set", json!({"cell": "A2", "input": "changed"}))
                .is_err()
        );
        grid.column_order.swap(0, 1);
        grid.sort = Some((1, true));
        grid.excluded[0].insert("First".into());
        grid.view_changed = true;
        let bytes = grid.export_xlsx(&rows).unwrap();
        let (export, _) = gridcraft_engine::io::open_bytes("export.xlsx", &bytes).unwrap();
        for sheet in [
            grid.app.session.active().unwrap().wb.sheet(0).unwrap(),
            export.sheet(0).unwrap(),
        ] {
            assert_eq!(
                sheet.value(CellRef::new(0, 0)).display(),
                "Foreign keys out"
            );
            assert_eq!(sheet.value(CellRef::new(0, 1)).display(), "Table Name");
            assert_eq!(sheet.value(CellRef::new(1, 0)), Value::Number(8.0));
            assert_eq!(sheet.value(CellRef::new(1, 1)).display(), "Second");
            assert_eq!(sheet.value(CellRef::new(2, 1)), Value::Empty);
            assert!(sheet.cols[&0].hidden);
            assert_eq!(sheet.cols[&1].size, Some(300.0));
        }
        grid.excluded[0].clear();
        grid.replace_rows(&rows).unwrap();
        let sheet = grid.app.session.active().unwrap().wb.sheet(0).unwrap();
        assert_eq!(sheet.value(CellRef::new(1, 1)).display(), "Second");
        assert_eq!(sheet.value(CellRef::new(2, 1)).display(), "First");
        assert!(sheet.cols[&0].hidden);
    }

    #[test]
    fn column_controls_reorder_hide_and_restore() {
        let mut grid = LogicalGrid::default();
        let ctx = egui::Context::default();
        let frame = |grid: &mut LogicalGrid, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900.0, 600.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        grid.column_controls(ui);
                        grid.show(ui, &[row("First")]).unwrap();
                    });
                },
            );
            output.textures_delta.clear();
            output
        };
        fn text(shape: &egui::Shape, value: &str) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == value => {
                    Some(t.pos + egui::vec2(2.0, 2.0))
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| text(s, value)),
                _ => None,
            }
        }
        let click = |grid: &mut LogicalGrid, pos| {
            let event = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let _ = frame(grid, vec![egui::Event::PointerMoved(pos), event(true)]);
            frame(grid, vec![event(false)])
        };
        let _ = frame(&mut grid, vec![]);
        let output = frame(&mut grid, vec![]);
        let columns = output
            .shapes
            .iter()
            .find_map(|s| text(&s.shape, "Columns"))
            .unwrap();
        let _ = click(&mut grid, columns);
        let output = frame(&mut grid, vec![]);
        let header = output
            .shapes
            .iter()
            .rev()
            .find_map(|s| text(&s.shape, "Table Name"))
            .unwrap();
        let _ = click(&mut grid, header);
        let _ = frame(&mut grid, vec![]);
        assert!(grid.column_layout[0].unwrap().hidden);
        assert!(grid.app.session.active().unwrap().wb.sheet(0).unwrap().cols[&0].hidden);
        let output = frame(&mut grid, vec![]);
        let right = output
            .shapes
            .iter()
            .find_map(|s| text(&s.shape, ">"))
            .unwrap();
        let _ = click(&mut grid, right);
        let _ = frame(&mut grid, vec![]);
        assert_eq!(&grid.column_order[..2], &[1, 0]);
        let sheet = grid.app.session.active().unwrap().wb.sheet(0).unwrap();
        assert!(sheet.cols[&1].hidden);
        let output = frame(&mut grid, vec![]);
        let header = output
            .shapes
            .iter()
            .rev()
            .find_map(|s| text(&s.shape, "Table Name"))
            .unwrap();
        let _ = click(&mut grid, header);
        let _ = frame(&mut grid, vec![]);
        assert!(!grid.app.session.active().unwrap().wb.sheet(0).unwrap().cols[&1].hidden);
    }

    #[test]
    fn excel_export_contains_current_view_and_is_editable() {
        let mut grid = LogicalGrid::default();
        let mut first = row("=literal");
        first.foreign_keys_out = 10;
        let mut second = row("Second");
        second.id = 2;
        second.foreign_keys_out = 2;
        let mut hidden = row("Hidden");
        hidden.id = 3;
        let rows = [first, second, hidden];
        grid.replace_rows(&rows).unwrap();
        grid.excluded[0].insert("Hidden".into());
        grid.sort = Some((1, false));
        grid.view_changed = true;
        let bytes = grid.export_xlsx(&rows).unwrap();
        let (workbook, warnings) = gridcraft_engine::io::open_bytes("export.xlsx", &bytes).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let sheet = workbook.sheet(0).unwrap();
        assert_eq!(sheet.name, "Logical grid");
        assert!(!sheet.is_protected());
        assert!(sheet.tables[0].filter_button);
        assert_eq!(sheet.tables[0].range.a1(), "A1:F3");
        for (column, header) in HEADERS.iter().enumerate() {
            assert_eq!(
                sheet.value(CellRef::new(0, column as u32)).display(),
                *header
            );
        }
        assert_eq!(sheet.freeze, Some((1, 0)));
        assert_eq!(sheet.value(CellRef::new(1, 0)).display(), "Second");
        assert_eq!(sheet.value(CellRef::new(2, 0)).display(), "=literal");
        assert!(sheet.cell(CellRef::new(2, 0)).unwrap().formula.is_none());
        assert_eq!(sheet.value(CellRef::new(2, 1)), Value::Number(10.0));
        assert_eq!(sheet.value(CellRef::new(2, 2)), Value::Number(3.0));
        assert_eq!(sheet.value(CellRef::new(2, 3)), Value::Number(4.0));
        assert_eq!(sheet.value(CellRef::new(1, 4)), Value::Number(0.0));
        assert_eq!(sheet.value(CellRef::new(3, 0)), Value::Empty);
        assert!(
            grid.app
                .session
                .active()
                .unwrap()
                .wb
                .sheet(0)
                .unwrap()
                .is_protected()
        );
        assert!(
            !grid
                .app
                .session
                .active()
                .unwrap()
                .wb
                .sheet(0)
                .unwrap()
                .tables[0]
                .filter_button
        );
    }

    #[test]
    fn grid_header_context_menu_hides_column_without_protection_warning() {
        let mut grid = LogicalGrid::default();
        let ctx = egui::Context::default();
        let frame = |grid: &mut LogicalGrid, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900.0, 600.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default()
                        .show(ui, |ui| grid.show(ui, &[row("First")]).unwrap());
                },
            );
            output.textures_delta.clear();
            output
        };
        let _ = frame(&mut grid, vec![]);
        let _ = frame(&mut grid, vec![]);
        let geo = grid.app.grid.geo.as_ref().unwrap();
        let sheet = grid.app.session.active().unwrap().wb.sheet(0).unwrap();
        let cell = geo.cell_rect(sheet, CellRef::new(0, 1));
        let pos = egui::pos2(cell.center().x, geo.cells.top() - geo.header_h / 2.0);
        let event = |pos, button, pressed| egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(
            &mut grid,
            vec![
                egui::Event::PointerMoved(pos),
                event(pos, egui::PointerButton::Secondary, true),
            ],
        );
        let _ = frame(
            &mut grid,
            vec![event(pos, egui::PointerButton::Secondary, false)],
        );
        let output = frame(&mut grid, vec![]);
        fn text(shape: &egui::Shape, value: &str) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == value => {
                    Some(t.pos + egui::vec2(2.0, 2.0))
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| text(s, value)),
                _ => None,
            }
        }
        let hide = output
            .shapes
            .iter()
            .rev()
            .find_map(|s| text(&s.shape, "Hide"))
            .expect("column context menu is open");
        let _ = frame(
            &mut grid,
            vec![
                egui::Event::PointerMoved(hide),
                event(hide, egui::PointerButton::Primary, true),
            ],
        );
        let _ = frame(
            &mut grid,
            vec![event(hide, egui::PointerButton::Primary, false)],
        );
        let _ = frame(&mut grid, vec![]);
        assert!(grid.app.message.is_none());
        assert!(grid.app.session.active().unwrap().wb.sheet(0).unwrap().cols[&1].hidden);
        assert!(grid.column_layout[1].unwrap().hidden);
    }

    #[test]
    fn empty_grid_exports_an_excel_workbook() {
        let mut grid = LogicalGrid::default();
        let bytes = grid.export_xlsx(&[]).unwrap();
        let (workbook, _) = gridcraft_engine::io::open_bytes("export.xlsx", &bytes).unwrap();
        let sheet = workbook.sheet(0).unwrap();
        assert_eq!(sheet.value(CellRef::new(0, 0)).display(), "Table Name");
        assert_eq!(sheet.value(CellRef::new(1, 0)), Value::Empty);
    }

    #[test]
    fn header_dropdown_filters_from_pointer_events() {
        let mut grid = LogicalGrid::default();
        let ctx = egui::Context::default();
        let mut other = row("Orders");
        other.id = 2;
        let rows = [row("Customers"), other];
        let frame = |grid: &mut LogicalGrid, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900.0, 600.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| grid.show(ui, &rows).unwrap());
                },
            );
            output.textures_delta.clear();
            output
        };
        let _ = frame(&mut grid, vec![]);
        let _ = frame(&mut grid, vec![]);
        let output = frame(&mut grid, vec![]);
        let rect = egui::containers::AreaState::load(
            &ctx,
            egui::Id::unique(("logical_grid_filter", 0_usize)),
        )
        .unwrap()
        .rect();
        let geo = grid.app.grid.geo.as_ref().unwrap();
        let sheet = grid.app.session.active().unwrap().wb.sheet(0).unwrap();
        let header = geo.cell_rect(sheet, CellRef::new(0, 0));
        assert!(rect.width() <= 17.0 && rect.height() <= 17.0);
        assert!(header.contains_rect(rect));
        fn icon(shape: &egui::Shape, bounds: egui::Rect, points: usize) -> bool {
            match shape {
                egui::Shape::Path(path) => {
                    path.fill != egui::Color32::TRANSPARENT
                        && path.points.len() == points
                        && path.points.iter().all(|point| bounds.contains(*point))
                }
                egui::Shape::Vec(shapes) => shapes.iter().any(|s| icon(s, bounds, points)),
                _ => false,
            }
        }
        assert!(output.shapes.iter().any(|s| icon(&s.shape, rect, 3)));
        let click = |grid: &mut LogicalGrid, pos| {
            let event = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let _ = frame(grid, vec![egui::Event::PointerMoved(pos), event(true)]);
            frame(grid, vec![event(false)])
        };
        let _ = click(&mut grid, rect.center());
        let output = frame(&mut grid, vec![]);
        fn text(shape: &egui::Shape, value: &str) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == value => {
                    Some(t.pos + egui::vec2(2.0, 2.0))
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| text(s, value)),
                _ => None,
            }
        }
        assert!(
            output
                .shapes
                .iter()
                .any(|s| text(&s.shape, "Sort A to Z").is_some())
        );
        assert!(output.shapes.iter().any(|s| text(&s.shape, "A").is_some()));
        assert!(output.shapes.iter().any(|s| text(&s.shape, "Z").is_some()));
        let target = output
            .shapes
            .iter()
            .rev()
            .find_map(|s| text(&s.shape, "Orders"))
            .expect("filter menu shows values");
        let _ = click(&mut grid, target);
        assert!(!grid.excluded[0].contains("Orders"));
        let output = frame(&mut grid, vec![]);
        let ok = output
            .shapes
            .iter()
            .rev()
            .find_map(|s| text(&s.shape, "OK"))
            .expect("filter menu has an OK button");
        let _ = click(&mut grid, ok);
        let output = frame(&mut grid, vec![]);
        assert!(grid.excluded[0].contains("Orders"));
        assert!(output.shapes.iter().any(|s| icon(&s.shape, rect, 4)));
        let sheet = grid.app.session.active().unwrap().wb.sheet(0).unwrap();
        assert_eq!(sheet.value(CellRef::new(1, 0)).display(), "Customers");
        assert_eq!(sheet.value(CellRef::new(2, 0)), Value::Empty);

        let _ = click(&mut grid, rect.center());
        let output = frame(&mut grid, vec![]);
        let search = output
            .shapes
            .iter()
            .rev()
            .find_map(|s| text(&s.shape, "Search"))
            .expect("filter menu has a search field");
        let _ = click(&mut grid, search);
        let output = frame(&mut grid, vec![egui::Event::Text("ord".into())]);
        assert_eq!(grid.filter_draft.as_ref().unwrap().search, "ord");
        let target = output
            .shapes
            .iter()
            .rev()
            .find_map(|s| text(&s.shape, "Orders"))
            .expect("matching value remains visible");
        let _ = click(&mut grid, target);
        let output = frame(&mut grid, vec![]);
        let cancel = output
            .shapes
            .iter()
            .rev()
            .find_map(|s| text(&s.shape, "Cancel"))
            .expect("filter menu has a Cancel button");
        let _ = click(&mut grid, cancel);
        let _ = frame(&mut grid, vec![]);
        assert!(grid.excluded[0].contains("Orders"));
        assert!(grid.filter_draft.is_none());

        let _ = click(&mut grid, rect.center());
        let output = frame(&mut grid, vec![]);
        let clear = output
            .shapes
            .iter()
            .find_map(|s| text(&s.shape, "Clear Filter From \"Table Name\""))
            .expect("clear filter action is visible");
        let _ = click(&mut grid, clear);
        let _ = frame(&mut grid, vec![]);
        assert!(grid.excluded[0].is_empty());
        let _ = click(&mut grid, rect.center());
        let output = frame(&mut grid, vec![]);
        let descending = output
            .shapes
            .iter()
            .find_map(|s| text(&s.shape, "Sort Z to A"))
            .expect("descending sort action is visible");
        let _ = click(&mut grid, descending);
        let _ = frame(&mut grid, vec![]);
        let sheet = grid.app.session.active().unwrap().wb.sheet(0).unwrap();
        assert_eq!(sheet.value(CellRef::new(1, 0)).display(), "Orders");

        let numeric_rect = egui::containers::AreaState::load(
            &ctx,
            egui::Id::unique(("logical_grid_filter", 1_usize)),
        )
        .unwrap()
        .rect();
        let _ = click(&mut grid, numeric_rect.center());
        let output = frame(&mut grid, vec![]);
        assert!(output.shapes.iter().any(|s| text(&s.shape, "1").is_some()));
        assert!(output.shapes.iter().any(|s| text(&s.shape, "9").is_some()));
        assert!(
            output
                .shapes
                .iter()
                .any(|s| text(&s.shape, "Sort Smallest to Largest").is_some())
        );
    }
}
