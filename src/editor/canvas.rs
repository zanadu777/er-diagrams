use super::*;

impl Editor {
    pub(super) fn canvas(&mut self, ui: &mut egui::Ui) {
        let original_positions = self.begin_columnar();
        if !ui.input(|input| input.pointer.any_down()) {
            self.columnar_drag_remainder = 0.0;
        }
        self.route_cache.update(&self.diagram, ui.ctx());
        self.zoom.expand_canvas(&self.diagram, &self.route_cache);
        let scale = self.zoom.scale;
        let temporary_hand = !ui.ctx().egui_wants_keyboard_input()
            && ui.input(|input| input.key_down(egui::Key::Space));
        let hand = self.tool == Tool::Hand || temporary_hand;
        let tool = if hand { Tool::Hand } else { self.tool };
        let pointer = ui.input(|input| input.pointer.hover_pos());
        let over_canvas = hand
            && pointer.is_some_and(|position| {
                self.zoom.viewport_rect.contains(position)
                    && ui.clip_rect().contains(position)
                    && ui.ctx().layer_id_at(position) == Some(ui.layer_id())
            });
        let wheel = if over_canvas {
            let line_scroll_speed = ui
                .ctx()
                .options(|options| options.input_options.line_scroll_speed);
            ui.input_mut(|input| {
                let delta = input
                    .events
                    .iter()
                    .filter_map(|event| {
                        if let egui::Event::MouseWheel { unit, delta, .. } = event {
                            Some(
                                delta.y
                                    * match unit {
                                        egui::MouseWheelUnit::Point => 1.0,
                                        egui::MouseWheelUnit::Line => line_scroll_speed,
                                        egui::MouseWheelUnit::Page => input.viewport_rect().height(),
                                    },
                            )
                        } else {
                            None
                        }
                    })
                    .sum();
                input.smooth_scroll_delta = Vec2::ZERO;
                delta
            })
        } else {
            0.0
        };
        if hand && self.hand_dragging {
            let delta = ui.input(|input| input.pointer.delta());
            if delta != Vec2::ZERO {
                self.zoom.pan(delta);
            }
        }
        let mut scroll = egui::ScrollArea::both()
            .id_salt("diagram_canvas")
            .scroll_source(egui::scroll_area::ScrollSource {
                drag: egui::scroll_area::DragScroll::Never,
                mouse_wheel: !over_canvas,
                ..Default::default()
            });
        if let Some(offset) = self.zoom.requested_offset.take() {
            scroll = scroll.scroll_offset(offset);
        }
        let output = scroll.show(ui, |ui| {
            let (canvas, canvas_response) = ui.allocate_exact_size(
                self.zoom.canvas_size * scale,
                match tool {
                    Tool::Select => Sense::click_and_drag(),
                    Tool::Hand => Sense::drag(),
                    Tool::Link => Sense::hover(),
                },
            );
            let painter = ui.painter_at(canvas);
            painter.rect_filled(canvas, 0.0, Color32::from_rgb(250, 251, 252));
            if self.active_tab == DesignTab::Columnar {
                columnar::stripes(&painter, canvas, scale);
            }

            for relationship in &self.diagram.relationships {
                let Some(path) = self.route_cache.path(&self.diagram, relationship) else {
                    continue;
                };
                let points: Vec<_> = path
                    .iter()
                    .map(|p| canvas.min + p.to_vec2() * scale)
                    .collect();
                notation::draw_route(&painter, &self.diagram, relationship, &points, scale);
            }

            let mut clicked_table = None;
            let mut dragged_table = None;
            let mut dropped_table = false;
            let idef1x = self.diagram.notation == crate::diagram::Notation::Idef1x;
            let dependent = notation::dependent_tables(&self.diagram);
            let foreign_columns: HashSet<_> = self
                .diagram
                .relationships
                .iter()
                .map(|r| (r.from_table, r.from_column))
                .collect();
            for table in &mut self.diagram.tables {
                let model_rect = table_rect(table);
                let rect = Rect::from_min_max(
                    canvas.min + model_rect.min.to_vec2() * scale,
                    canvas.min + model_rect.max.to_vec2() * scale,
                );
                let response = ui.interact(
                    rect,
                    egui::Id::unique(("table", table.id)),
                    match tool {
                        Tool::Select => Sense::click_and_drag(),
                        Tool::Link => Sense::click(),
                        Tool::Hand => Sense::hover(),
                    },
                );
                if response.clicked() {
                    clicked_table = Some(table.id);
                }
                if tool == Tool::Select && response.dragged() {
                    dragged_table = Some((table.id, response.drag_delta() / scale));
                }
                if tool == Tool::Select && response.drag_stopped() {
                    dropped_table = true;
                }
                if !ui.clip_rect().intersects(rect.expand(4.0 * scale)) {
                    continue;
                }
                let border = if self.link_source == Some(table.id) {
                    Color32::from_rgb(210, 135, 35)
                } else if self.selected_tables.contains(&table.id) {
                    Color32::from_rgb(45, 114, 170)
                } else {
                    Color32::from_gray(170)
                };
                let rounding = if idef1x {
                    if dependent.contains(&table.id) {
                        10.0
                    } else {
                        0.0
                    }
                } else {
                    4.0
                } * scale;
                let entity = if idef1x {
                    Rect::from_min_max(rect.min + Vec2::new(0.0, HEADER_HEIGHT * scale), rect.max)
                } else {
                    rect
                };
                painter.rect_filled(
                    entity.translate(Vec2::new(2.0, 3.0) * scale),
                    rounding,
                    Color32::from_gray(220),
                );
                painter.rect_filled(entity, rounding, Color32::WHITE);
                let header =
                    Rect::from_min_size(rect.min, Vec2::new(TABLE_WIDTH, HEADER_HEIGHT) * scale);
                painter.rect_filled(
                    header,
                    if idef1x { 0.0 } else { 4.0 * scale },
                    Color32::from_rgb(
                        table.header_color[0],
                        table.header_color[1],
                        table.header_color[2],
                    ),
                );
                painter.rect_stroke(
                    entity,
                    rounding,
                    Stroke::new(1.0_f32 * scale, border),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    header.center(),
                    egui::Align2::CENTER_CENTER,
                    &table.name,
                    egui::FontId::proportional(14.0 * scale),
                    Color32::from_gray(30),
                );
                let divider_y = rect.top()
                    + (HEADER_HEIGHT
                        + table
                            .columns
                            .iter()
                            .filter(|column| column.primary_key)
                            .count() as f32
                            * ROW_HEIGHT
                        + KEY_DIVIDER_HEIGHT / 2.0)
                        * scale;
                painter.line_segment(
                    [
                        Pos2::new(rect.left() + scale, divider_y),
                        Pos2::new(rect.right() - scale, divider_y),
                    ],
                    Stroke::new(1.0_f32 * scale, Color32::from_gray(180)),
                );
                for (row, column) in ordered_columns(table).enumerate() {
                    let y = rect.top() + column_row_y(row, column.primary_key) * scale;
                    let is_foreign = foreign_columns.contains(&(table.id, column.id));
                    keys::draw_marker(
                        &painter,
                        Pos2::new(rect.left() + 5.0 * scale, y),
                        scale,
                        self.key_style,
                        column.primary_key,
                        is_foreign,
                    );
                    let name_clip = Rect::from_min_max(
                        Pos2::new(rect.left() + 42.0 * scale, y - ROW_HEIGHT / 2.0 * scale),
                        Pos2::new(rect.left() + 130.0 * scale, y + ROW_HEIGHT / 2.0 * scale),
                    );
                    painter.with_clip_rect(name_clip).text(
                        Pos2::new(rect.left() + 42.0 * scale, y),
                        egui::Align2::LEFT_CENTER,
                        &column.name,
                        egui::FontId::proportional(12.0 * scale),
                        Color32::from_gray(30),
                    );
                    let type_clip = Rect::from_min_max(
                        Pos2::new(rect.left() + 134.0 * scale, y - ROW_HEIGHT / 2.0 * scale),
                        Pos2::new(rect.right() - 5.0 * scale, y + ROW_HEIGHT / 2.0 * scale),
                    );
                    painter.with_clip_rect(type_clip).text(
                        Pos2::new(rect.right() - 6.0 * scale, y),
                        egui::Align2::RIGHT_CENTER,
                        if let Some(length) = column.length {
                            format!("{}({length})", column.data_type)
                        } else {
                            column.data_type.clone()
                        },
                        egui::FontId::proportional(11.0 * scale),
                        Color32::from_rgb(118, 144, 164),
                    );
                }
            }
            if let Some(table_id) = clicked_table {
                if tool != Tool::Select
                    || !self.selected_tables.contains(&table_id)
                    || self.selected_tables.len() <= 1
                {
                    self.click_table(table_id);
                }
            }
            if let Some((table_id, delta)) = dragged_table {
                if !self.selected_tables.contains(&table_id) {
                    self.click_table(table_id);
                }
                if self.active_tab == DesignTab::Columnar {
                    self.move_columnar(delta);
                } else {
                    move_selection(&mut self.diagram, &self.selected_tables, delta);
                }
                ui.ctx().request_repaint();
            }
            if dropped_table && self.active_tab == DesignTab::Columnar {
                columnar::make_room(&mut self.diagram, &self.selected_tables);
            }
            if tool == Tool::Select && canvas_response.clicked() {
                self.selected_tables.clear();
                self.selected = None;
                self.relationship_source = None;
            }
            if tool == Tool::Select && canvas_response.drag_started() {
                self.selection_start = ui
                    .input(|input| input.pointer.press_origin())
                    .map(|pos| Pos2::ZERO + (pos - canvas.min) / scale);
            }
            let pointer = ui
                .input(|input| input.pointer.interact_pos())
                .map(|pos| Pos2::ZERO + (pos - canvas.min) / scale);
            let selection_rect = self
                .selection_start
                .zip(pointer)
                .map(|(start, end)| Rect::from_two_pos(start, end));
            if tool == Tool::Select && canvas_response.drag_stopped() {
                if let Some(rect) = selection_rect {
                    self.selected_tables = tables_in_rect(&self.diagram, rect);
                    self.selected = if self.selected_tables.len() == 1 {
                        self.selected_tables.iter().next().copied()
                    } else {
                        None
                    };
                    self.relationship_source = None;
                }
                self.selection_start = None;
            }
            let outline = if self.selection_start.is_some() {
                selection_rect
            } else if self.selected_tables.len() > 1 {
                selection_bounds(&self.diagram, &self.selected_tables)
            } else {
                None
            };
            if let Some(rect) = outline {
                let rect = Rect::from_min_max(
                    canvas.min + rect.min.to_vec2() * scale,
                    canvas.min + rect.max.to_vec2() * scale,
                );
                if self.selection_start.is_some() {
                    painter.rect_filled(
                        rect,
                        0.0,
                        Color32::from_rgba_unmultiplied(55, 125, 185, 25),
                    );
                }
                draw_marching_ants(&painter, rect, ui.input(|input| input.time));
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(80));
            }
            self.hand_dragging = hand && canvas_response.dragged();
            if hand && (over_canvas || canvas_response.dragged()) {
                if let Some(position) = ui.input(|input| input.pointer.hover_pos()) {
                    cursor::pan_cursor(ui.ctx(), position);
                }
            }
        });
        self.zoom.viewport = output.inner_rect.size();
        self.zoom.offset = output.state.clamped_offset();
        self.zoom.viewport_rect = output.inner_rect;
        if wheel != 0.0 {
            if let Some(position) = pointer {
                let pointer = position - output.inner_rect.min;
                self.zoom
                    .zoom_at(self.zoom.scale * (wheel * 0.002).exp(), pointer);
                ui.ctx().request_repaint();
            }
        }
        self.end_columnar(original_positions);
    }
}

pub(super) fn table_rect(table: &Table) -> Rect {
    Rect::from_min_size(
        Pos2::new(table.x, table.y),
        Vec2::new(
            TABLE_WIDTH,
            HEADER_HEIGHT + table.columns.len() as f32 * ROW_HEIGHT + KEY_DIVIDER_HEIGHT + 8.0,
        ),
    )
}

pub(super) fn ordered_columns(table: &Table) -> impl Iterator<Item = &Column> {
    table
        .columns
        .iter()
        .filter(|column| column.primary_key)
        .chain(table.columns.iter().filter(|column| !column.primary_key))
}

pub(super) fn column_row_y(row: usize, primary_key: bool) -> f32 {
    HEADER_HEIGHT
        + (row as f32 + 0.5) * ROW_HEIGHT
        + if primary_key { 0.0 } else { KEY_DIVIDER_HEIGHT }
}

pub(super) fn tables_in_rect(diagram: &Diagram, rect: Rect) -> HashSet<u64> {
    diagram
        .tables
        .iter()
        .filter(|table| rect.intersects(table_rect(table)))
        .map(|table| table.id)
        .collect()
}

pub(super) fn selection_bounds(diagram: &Diagram, selected: &HashSet<u64>) -> Option<Rect> {
    diagram
        .tables
        .iter()
        .filter(|table| selected.contains(&table.id))
        .map(table_rect)
        .reduce(|a, b| a.union(b))
}

pub(super) fn move_selection(diagram: &mut Diagram, selected: &HashSet<u64>, delta: Vec2) {
    let Some(bounds) = selection_bounds(diagram, selected) else {
        return;
    };
    let delta = Vec2::new(delta.x.max(-bounds.left()), delta.y.max(-bounds.top()));
    for table in &mut diagram.tables {
        if selected.contains(&table.id) {
            table.x += delta.x;
            table.y += delta.y;
        }
    }
}

fn draw_marching_ants(painter: &egui::Painter, rect: Rect, time: f64) {
    let stroke = Stroke::new(1.0_f32, Color32::from_rgb(35, 95, 155));
    let phase = (time as f32 * 25.0) % 12.0;
    for (start, end) in [
        (rect.left_top(), rect.right_top()),
        (rect.right_top(), rect.right_bottom()),
        (rect.right_bottom(), rect.left_bottom()),
        (rect.left_bottom(), rect.left_top()),
    ] {
        let length = start.distance(end);
        if length == 0.0 {
            continue;
        }
        let direction = (end - start) / length;
        let Some((visible_start, visible_end)) =
            notation::visible_segment_offsets(start, end, painter.clip_rect().expand(stroke.width))
        else {
            continue;
        };
        let mut offset = ((visible_start + phase) / 12.0).floor() * 12.0 - phase;
        while offset < visible_end {
            let from = offset.max(0.0);
            let to = (offset + 6.0).min(length);
            if to > from {
                painter.line_segment([start + direction * from, start + direction * to], stroke);
            }
            offset += 12.0;
        }
    }
}

pub(super) fn relationship_points(
    diagram: &Diagram,
    r: &Relationship,
    origin: Pos2,
) -> Option<(Pos2, Pos2)> {
    let from = diagram
        .tables
        .iter()
        .find(|table| table.id == r.from_table)?;
    let to = diagram.tables.iter().find(|table| table.id == r.to_table)?;
    let (from_row, from_column) = ordered_columns(from)
        .enumerate()
        .find(|(_, column)| column.id == r.from_column)?;
    let (to_row, to_column) = ordered_columns(to)
        .enumerate()
        .find(|(_, column)| column.id == r.to_column)?;
    let rightward = from.x <= to.x;
    let from_x = from.x + if rightward { TABLE_WIDTH } else { 0.0 };
    let to_x = to.x
        + if r.from_table == r.to_table || !rightward {
            TABLE_WIDTH
        } else {
            0.0
        };
    Some((
        origin
            + Vec2::new(
                from_x,
                from.y + column_row_y(from_row, from_column.primary_key),
            ),
        origin + Vec2::new(to_x, to.y + column_row_y(to_row, to_column.primary_key)),
    ))
}
