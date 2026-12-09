use std::collections::BTreeSet;

use gridcraft_engine::Session;

#[path = "cell_paint.rs"]
pub mod cell_paint;
#[path = "fonts.rs"]
pub mod fonts;
#[path = "geometry.rs"]
pub mod geometry;
#[path = "headings.rs"]
pub mod headings;
#[path = "viewport.rs"]
pub mod viewport;
#[path = "workbook.rs"]
pub mod workbook;

/// Installs the font families used by the grid and the diagram inspector.
pub fn install_fonts(ctx: &egui::Context) {
    ctx.set_fonts(fonts::definitions());
}

/// Returns the bold proportional font family, with system font fallbacks.
pub fn bold_font_family() -> egui::FontFamily {
    fonts::cell_family("", true, false)
}

pub const HEADERS: [&str; 6] = [
    "Table Name",
    "Foreign keys out",
    "Foreign keys in",
    "Number of columns",
    "Key tables",
    "Articulation level",
];
pub const COLUMN_WIDTHS: [u32; 6] = [230, 180, 180, 210, 200, 200];
pub const DISPLAY_SCALE: f32 = 0.8;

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
    pub session: Session,
    pub scroll: egui::Vec2,
    pub rows: Option<Vec<Row>>,
    pub fonts_installed: bool,
    pub excluded: [BTreeSet<String>; 6],
    pub sort: Option<(usize, bool)>,
    pub view_changed: bool,
    pub filter_draft: Option<FilterDraft>,
    pub column_order: [usize; 6],
    pub column_layout: [Option<gridcraft_engine::model::LineInfo>; 6],
    pub dragging: bool,
}

pub struct FilterDraft {
    pub column: usize,
    pub excluded: BTreeSet<String>,
    pub search: String,
}

impl Default for LogicalGrid {
    fn default() -> Self {
        let mut session = Session::new();
        session.new_workbook();
        Self {
            session,
            scroll: egui::Vec2::ZERO,
            rows: None,
            fonts_installed: false,
            excluded: Default::default(),
            sort: None,
            view_changed: false,
            filter_draft: None,
            column_order: [0, 1, 2, 3, 4, 5],
            column_layout: Default::default(),
            dragging: false,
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
        workbook::export(&self.session)
    }

    pub fn show(&mut self, ui: &mut egui::Ui, rows: &[Row]) -> Result<(), String> {
        if self.rows.as_deref() != Some(rows) || self.view_changed {
            self.replace_rows(rows)?;
            self.view_changed = false;
        }

        if !self.fonts_installed {
            install_fonts(ui.ctx());
            ui.ctx().request_repaint();
            self.fonts_installed = true;
            return Ok(());
        }
        let visible_width = (ui.available_width() - 42.0).max(0.0) / DISPLAY_SCALE;
        let sheet = self
            .session
            .active()
            .and_then(|doc| doc.wb.sheet(0))
            .ok_or("GridCraft lost the worksheet.")?;
        let sheet_width: f32 = (0..HEADERS.len())
            .map(|column| sheet.col_width(column as u32))
            .sum();
        let max_scroll = (sheet_width - visible_width).max(0.0);
        if max_scroll > 0.0 {
            ui.add(
                egui::Slider::new(&mut self.scroll.x, 0.0..=max_scroll).text("Horizontal scroll"),
            );
        } else {
            self.scroll.x = 0.0;
        }
        self.show_grid(ui, rows, max_scroll)
    }

    pub fn show_grid(
        &mut self,
        ui: &mut egui::Ui,
        rows: &[Row],
        max_scroll: f32,
    ) -> Result<(), String> {
        let doc = self
            .session
            .active()
            .ok_or("GridCraft lost the workbook.")?;
        let workbook = doc.wb.clone();
        let sheet = workbook.sheet(0).ok_or("GridCraft lost the worksheet.")?;
        let available = ui.available_rect_before_wrap();
        let bar_width = 14.0_f32.min(available.width().max(0.0));
        let rect = egui::Rect::from_min_max(
            available.min,
            egui::pos2(
                (available.right() - bar_width).max(available.left()),
                available.bottom(),
            ),
        );
        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        let scale = (sheet.zoom as f32 / 100.0).clamp(0.1, 4.0) * DISPLAY_SCALE;
        let zoom = scale / DISPLAY_SCALE;
        let mut scroll = self.scroll;
        if response.hovered() {
            let (delta, shift) =
                ui.input(|input| (input.smooth_scroll_delta, input.modifiers.shift));
            let delta = if shift && delta.x == 0.0 {
                egui::vec2(delta.y, 0.0)
            } else {
                delta
            };
            scroll = (scroll - delta / scale).max(egui::Vec2::ZERO);
        }
        scroll.x = scroll.x.clamp(0.0, max_scroll);
        let last_row = gridcraft_engine::model::LineIndex::new(
            &sheet.rows,
            sheet.default_row_height,
            gridcraft_engine::core::MAX_ROWS,
        )
        .at((scroll.y + rect.height() / scale) as f64 + 200.0)
        .saturating_add(1);
        let digits = (last_row.max(1) as f32).log10().floor() as i32 + 1;
        let header_width = ((digits.max(2) as f32 * 7.0 + 14.0) * zoom.max(0.75)).round();
        let header_height = (21.0 * zoom.max(0.75)).round();
        let cells = egui::Rect::from_min_max(
            egui::pos2(
                (rect.left() + header_width).min(rect.right()),
                (rect.top() + header_height).min(rect.bottom()),
            ),
            rect.max,
        );
        let used_rows = sheet.tables.first().map_or(0, |table| table.range.end.row);
        let scroll_limit = ((used_rows.saturating_add(10).max(100) as f32
            * sheet.default_row_height)
            - cells.height() / scale)
            .max(0.0);
        scroll.y = scroll.y.clamp(0.0, scroll_limit);
        let bar_rect = egui::Rect::from_min_max(
            egui::pos2(rect.right(), cells.top()),
            egui::pos2(available.right(), cells.bottom()),
        );
        if bar_rect.is_positive() && scroll_limit > 0.0 {
            ui.scope_builder(egui::UiBuilder::new().max_rect(bar_rect), |ui| {
                ui.add_sized(
                    bar_rect.size(),
                    egui::Slider::new(&mut scroll.y, 0.0..=scroll_limit)
                        .vertical()
                        .show_value(false),
                );
            });
        }
        let mut viewport = viewport::Viewport::new(sheet, cells, scale, scroll);
        let pressed = ui.input(|input| input.pointer.button_pressed(egui::PointerButton::Primary));
        if pressed && response.is_pointer_button_down_on() {
            if let Some(cell) = ui
                .input(|input| input.pointer.press_origin())
                .and_then(|pos| viewport.cell_at(pos))
            {
                let doc = self
                    .session
                    .active_mut()
                    .ok_or("GridCraft lost the workbook.")?;
                if ui.input(|input| input.modifiers.shift) {
                    doc.selection.extend_to(cell);
                } else {
                    doc.selection = gridcraft_engine::Selection::at(cell);
                }
                self.dragging = true;
                response.request_focus();
            }
        }
        if self.dragging && response.dragged_by(egui::PointerButton::Primary) {
            if let Some(cell) = ui
                .input(|input| input.pointer.interact_pos())
                .and_then(|pos| viewport.cell_at(pos))
            {
                self.session
                    .active_mut()
                    .ok_or("GridCraft lost the workbook.")?
                    .selection
                    .extend_to(cell);
            }
        }
        if ui.input(|input| input.pointer.button_released(egui::PointerButton::Primary)) {
            self.dragging = false;
        }
        let mut moved_with_keyboard = None;
        if response.has_focus() {
            ui.memory_mut(|memory| {
                memory.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                );
            });
            for (key, dr, dc) in [
                (egui::Key::ArrowUp, -1, 0),
                (egui::Key::ArrowDown, 1, 0),
                (egui::Key::ArrowLeft, 0, -1),
                (egui::Key::ArrowRight, 0, 1),
            ] {
                if ui.input_mut(|input| input.consume_key(egui::Modifiers::SHIFT, key)) {
                    self.session
                        .run(
                            "selection.move",
                            serde_json::json!({"dr": dr, "dc": dc, "extend": true}),
                        )
                        .map_err(|error| format!("Could not extend grid selection: {error}"))?;
                    moved_with_keyboard = Some(true);
                } else if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, key)) {
                    self.session
                        .run("selection.move", serde_json::json!({"dr": dr, "dc": dc}))
                        .map_err(|error| format!("Could not move grid selection: {error}"))?;
                    moved_with_keyboard = Some(false);
                }
            }
        }
        let selection = self
            .session
            .active()
            .ok_or("GridCraft lost the workbook.")?
            .selection
            .clone();
        if let Some(extended) = moved_with_keyboard {
            let target = if extended {
                selection.moving_end()
            } else {
                selection.active
            };
            let target_rect = viewport.cell_rect(sheet, target);
            let pane = viewport.pane_clip(target);
            if target_rect.left() < pane.left() {
                scroll.x -= (pane.left() - target_rect.left()) / scale;
            } else if target_rect.right() > pane.right() {
                scroll.x += (target_rect.right() - pane.right()) / scale;
            }
            if target_rect.top() < pane.top() {
                scroll.y -= (pane.top() - target_rect.top()) / scale;
            } else if target_rect.bottom() > pane.bottom() {
                scroll.y += (target_rect.bottom() - pane.bottom()) / scale;
            }
            scroll.x = scroll.x.clamp(0.0, max_scroll);
            scroll.y = scroll.y.clamp(0.0, scroll_limit);
            viewport = viewport::Viewport::new(sheet, cells, scale, scroll);
        }
        self.scroll = scroll;
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, egui::Color32::WHITE);
        cell_paint::paint_gridlines(&painter, &viewport, sheet);
        cell_paint::paint_table_backgrounds(&painter, &viewport, &workbook, sheet, 0);
        cell_paint::paint_table_text(&painter, &viewport, &workbook, sheet, 0, fonts::cell_family);
        cell_paint::paint_selection(
            &painter,
            &viewport,
            sheet,
            &selection,
            ui.visuals().dark_mode,
        );
        if sheet.freeze.is_some_and(|(rows, _)| rows > 0) {
            let bottom = viewport
                .cell_rect(sheet, gridcraft_engine::core::CellRef::new(0, 0))
                .bottom();
            painter.line_segment(
                [
                    egui::pos2(cells.left(), bottom),
                    egui::pos2(cells.right(), bottom),
                ],
                egui::Stroke::new(1.0, egui::Color32::from_gray(150)),
            );
        }
        headings::paint(
            &painter,
            &viewport,
            sheet,
            &selection,
            rect,
            fonts::ui_font((11.5 * zoom).max(8.5)),
            ui.visuals().dark_mode,
        );
        let geometry = geometry::HeaderGeometry {
            cells,
            scale,
            horizontal_scroll: scroll.x,
            row_height: sheet.row_height(0),
            column_widths: std::array::from_fn(|column| sheet.col_width(column as u32)),
        };
        self.filter_headers(ui, rows, &geometry);
        Ok(())
    }

    pub fn replace_rows(&mut self, rows: &[Row]) -> Result<(), String> {
        self.session = self.build_session(rows)?;
        self.dragging = false;
        self.rows = Some(rows.to_vec());
        Ok(())
    }

    pub fn build_session(&mut self, rows: &[Row]) -> Result<Session, String> {
        workbook::build(
            rows,
            &self.excluded,
            self.sort,
            &self.column_order,
            &mut self.column_layout,
        )
    }

    pub fn filter_headers(
        &mut self,
        ui: &mut egui::Ui,
        rows: &[Row],
        geometry: &geometry::HeaderGeometry,
    ) {
        let buttons: Vec<_> = self
            .column_order
            .iter()
            .enumerate()
            .map(|(position, &column)| {
                let cell = geometry.cell_rect(position);
                let size = (cell.height() - 4.0).clamp(0.0, 17.0);
                (
                    column,
                    geometry.column_widths[position],
                    egui::Rect::from_min_size(
                        egui::pos2(cell.right() - size - 2.0, cell.center().y - size / 2.0),
                        egui::vec2(size, size),
                    ),
                )
            })
            .collect();
        for (column, width, rect) in buttons {
            if width <= 0.0 || rect.width() < 4.0 || !geometry.cells.contains_rect(rect) {
                continue;
            }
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
                            let values: BTreeSet<_> = rows
                                .iter()
                                .filter(|row| {
                                    (0..HEADERS.len()).all(|other| {
                                        other == column || !self.excluded[other].contains(&value(row, other))
                                    })
                                })
                                .map(|row| value(row, column))
                                .collect();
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
    }
}

pub enum FilterIcon {
    Sort { descending: bool, numeric: bool },
    Clear,
}

pub fn filter_menu_action(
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

pub fn value(row: &Row, column: usize) -> String {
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

pub fn is_numeric(column: usize) -> bool {
    matches!(column, 1..=5)
}
