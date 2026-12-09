use super::query_result_layout::QueryResultLayout;
use super::query_session::ResultSet;
use eframe::egui;

pub fn show(
    ui: &mut egui::Ui,
    id: u64,
    sets: &[ResultSet],
) -> egui::scroll_area::ScrollAreaOutput<()> {
    let row_height = ui.text_style_height(&egui::TextStyle::Body);
    let spacing = ui.spacing().item_spacing.y;
    let layout =
        QueryResultLayout::get(ui.ctx(), ui.make_persistent_id(("result_layout", id)), sets);
    let total = layout.offset(layout.records.len(), row_height, spacing) - spacing;
    egui::ScrollArea::both()
        .id_salt(("query_results", id))
        .show_viewport(ui, |ui, viewport| {
            ui.set_height(total.max(0.0));
            let visible = layout.visible(viewport, row_height, spacing);
            let top = ui.max_rect().top();
            let rect = egui::Rect::from_x_y_ranges(
                ui.max_rect().x_range(),
                top + layout.offset(visible.start, row_height, spacing)
                    ..=top + layout.offset(visible.end, row_height, spacing),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                ui.skip_ahead_auto_ids(visible.start);
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                let mut cursor = visible.start;
                while cursor < visible.end {
                    let (index, row) = layout.records[cursor];
                    let set = &sets[index];
                    if row == 0 {
                        ui.label(format!(
                            "Result {}{}",
                            index + 1,
                            if set.truncated {
                                " (display limit reached)"
                            } else {
                                ""
                            }
                        ));
                        cursor += 1;
                        continue;
                    }
                    egui::Grid::new(("query_set", id, index))
                        .striped(true)
                        .start_row(row - 1)
                        .min_row_height(row_height)
                        .show(ui, |ui| {
                            while cursor < visible.end && layout.records[cursor].0 == index {
                                let row = layout.records[cursor].1;
                                if row == 1 {
                                    ui.strong("#");
                                    for column in &set.columns {
                                        ui.strong(column);
                                    }
                                } else {
                                    let row_index = row - 2;
                                    ui.label((row_index + 1).to_string());
                                    for value in &set.rows[row_index] {
                                        ui.label(value);
                                    }
                                }
                                ui.end_row();
                                cursor += 1;
                            }
                        });
                }
            });
        })
}
