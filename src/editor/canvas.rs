use super::*;

pub const LOGICAL_BACKGROUND: Color32 = Color32::from_rgb(235, 245, 253);
pub const PHYSICAL_BACKGROUND: Color32 = Color32::from_rgb(236, 248, 236);

impl Editor {
    pub fn canvas(&mut self, ui: &mut egui::Ui) {
        if self.selected_column.is_some_and(|(table_id, column_id)| {
            self.selected != Some(table_id) || !self.diagram.tables.iter()
                .any(|table| table.id == table_id && table.columns.iter().any(|column| column.id == column_id))
        }) {
            self.clear_column_selection();
        }
        self.selected_columns.retain(|(table, column)| self.selected == Some(*table)
            && self.diagram.has_column(*table, *column));
        let original_positions = self.begin_columnar();
        if !ui.input(|input| input.pointer.any_down()) {
            self.columnar_drag_remainder = 0.0;
            self.route_cache.finish_selection_drag(&self.diagram);
        }
        self.route_cache.update(&self.diagram, ui.ctx());
        self.zoom.expand_canvas(&self.diagram, &self.route_cache);
        let scale = self.zoom.scale;
        let temporary_hand = !ui.ctx().egui_wants_keyboard_input()
            && ui.input(|input| input.key_down(egui::Key::Space));
        let hand = self.tool == Tool::Hand || temporary_hand;
        let tool = if hand { Tool::Hand } else { self.tool };
        if tool != Tool::ColumnSelect {
            self.column_drag = None;
        }
        let pointer = ui.input(|input| input.pointer.hover_pos());
        let pointer_over_canvas = pointer.is_some_and(|position| {
            self.zoom.viewport_rect.contains(position)
                && ui.clip_rect().contains(position)
                && ui.ctx().layer_id_at(position) == Some(ui.layer_id())
        });
        let over_canvas = hand && pointer_over_canvas;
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
        let requested_offset = self.zoom.requested_offset.take();
        let rubber_band = ui.style().spacing.scroll.kinetic.rubber_band;
        if let Some(offset) = requested_offset {
            // ScrollArea's spring uses the previous frame's bounds, which may be
            // smaller than the canvas after a zoom.
            ui.style_mut().spacing.scroll.kinetic.rubber_band = false;
            scroll = scroll.scroll_offset(offset);
        }
        let mut delete_column = None;
        let mut move_column = None;
        let mut paste_columns = None;
        let mut update_from_logical = None;
        let mut update_columns_from_logical = None;
        let mut update_logical_from_physical = None;
        let clipboard_columns = self.selected_column_clipboard();
        let output = scroll.show(ui, |ui| {
            let (canvas, canvas_response) = ui.allocate_exact_size(
                self.zoom.canvas_size * scale,
                match tool {
                    Tool::Select => Sense::click_and_drag(),
                    Tool::ColumnSelect => Sense::click(),
                    Tool::Hand => Sense::drag(),
                    Tool::Link => Sense::hover(),
                },
            );
            let painter = ui.painter_at(canvas);
            let background = if self.native_types { PHYSICAL_BACKGROUND } else { LOGICAL_BACKGROUND };
            painter.rect_filled(canvas, 0.0, background);
            if self.active_tab == DesignTab::Columnar {
                columnar::stripes(&painter, canvas, scale, self.native_types);
            }
            if self.route_cache.has_pending_paths(&self.diagram) {
                painter.text(
                    ui.clip_rect().min + Vec2::new(12.0, 12.0),
                    egui::Align2::LEFT_TOP,
                    "Routing connectors…",
                    egui::FontId::proportional(14.0),
                    Color32::from_gray(85),
                );
            }

            for relationship in self.diagram.relationships.iter().filter(|r| self.sql_join_ids.contains(&r.id))
                .filter(|_| self.relationship_display != view_diagram::RelationshipDisplay::Database) {
                if let Some(path) = self.route_cache.path(&self.diagram, relationship) {
                    let points: Vec<_> = path.iter().map(|p| canvas.min + p.to_vec2() * scale).collect();
                    notation::dashed_path(&painter, &points, scale, Stroke::new(4.0 * scale, Color32::from_rgb(156, 66, 196)));
                }
            }
            let connectors = notation::composite_connector_representatives(&self.diagram, &self.sql_join_ids);
            let styles: HashMap<_, _> = crate::diagram::composite_relationship_groups(&self.diagram.tables, &self.diagram.relationships)
                .into_iter().filter_map(|links| {
                    let representative = *connectors.get(&links[0].id)?;
                    notation::composite_link_style(&self.diagram, &links).map(|style| (representative, style))
                }).collect();
            let is_representative = |link: &Relationship| {
                connectors.get(&link.id).is_none_or(|representative| *representative == link.id)
            };
            let is_selected = |link: &Relationship| {
                self.selected_relationship == Some(link.id)
                    || self.selected_relationship
                        .and_then(|id| connectors.get(&id))
                        .is_some_and(|representative| *representative == link.id)
            };
            for relationship in self.diagram.relationships.iter().filter(|r| !self.sql_join_ids.contains(&r.id))
                .filter(|_| self.relationship_display != view_diagram::RelationshipDisplay::Sql)
                .filter(|r| is_representative(r) && !is_selected(r))
                .chain(self.diagram.relationships.iter().filter(|r| !self.sql_join_ids.contains(&r.id)
                    && self.relationship_display != view_diagram::RelationshipDisplay::Sql
                    && is_representative(r) && is_selected(r))) {
                let Some(path) = self.route_cache.path(&self.diagram, relationship) else {
                    continue;
                };
                let points: Vec<_> = path
                    .iter()
                    .map(|p| canvas.min + p.to_vec2() * scale)
                    .collect();
                if let Some(style) = styles.get(&relationship.id) {
                    notation::draw_route_with_style(&painter, &self.diagram, &points, scale, is_selected(relationship), *style);
                } else {
                    notation::draw_route(&painter, &self.diagram, relationship, &points, scale, is_selected(relationship));
                }
            }

            let mut clicked_table = None;
            let mut clicked_column = None;
            let mut preserve_column_selection = false;
            let mut clicked_column_space = false;
            let mut dragged_table = None;
            let mut dropped_table = false;
            let idef1x = self.diagram.notation == crate::diagram::Notation::Idef1x;
            let dependent: HashSet<_> = if self.sql_join_ids.is_empty() {
                notation::dependent_tables(&self.diagram)
            } else {
                self.diagram.relationships.iter()
                    .filter(|link| !self.sql_join_ids.contains(&link.id))
                    .filter(|link| notation::link_style(&self.diagram, link).is_some_and(|style| style.identifying))
                    .map(|link| link.from_table).collect()
            };
            let foreign_columns: HashSet<_> = self
                .diagram
                .relationships
                .iter()
                .filter(|r| !self.sql_join_ids.contains(&r.id))
                .map(|r| (r.from_table, r.from_column))
                .collect();
            for table in &self.diagram.tables {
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
                        Tool::ColumnSelect => Sense::click_and_drag(),
                        Tool::Link => Sense::click(),
                        Tool::Hand => Sense::hover(),
                    },
                );
                if matches!(tool, Tool::Select | Tool::ColumnSelect) && response.secondary_clicked() {
                    let header = Rect::from_min_size(rect.min, Vec2::new(TABLE_WIDTH, HEADER_HEIGHT) * scale);
                    let is_header = response.interact_pointer_pos().is_some_and(|position| header.contains(position));
                    ui.ctx().data_mut(|data| data.insert_temp(ui.make_persistent_id(("table_header_context", table.id)), is_header));
                }
                let header_context = ui.ctx().data(|data| data.get_temp::<bool>(
                    ui.make_persistent_id(("table_header_context", table.id))).unwrap_or(false));
                if matches!(tool, Tool::Select | Tool::ColumnSelect) && header_context {
                    response.context_menu(|ui| {
                        if self.native_types {
                            let targets = if self.selected_tables.len() > 1 && self.selected_tables.contains(&table.id) {
                                self.selected_tables.clone()
                            } else {
                                HashSet::from([table.id])
                            };
                            let mut skipped = 0;
                            let mut matched = 0;
                            let mut enabled = false;
                            for target in self.diagram.tables.iter().filter(|target| targets.contains(&target.id)) {
                                let (label, needs_update) = Editor::menu_label(
                                    target, &self.physical_logical_tables, self.physical_dbms,
                                    &self.registry, &self.physical_model_mapping_preset, &self.type_mapping_profiles,
                                    &self.physical_logical_table_sources,
                                );
                                enabled |= needs_update;
                                skipped += usize::from(label == "Update from logical (non)");
                                matched += usize::from(label == "Update from logical (match)");
                            }
                            let label = if enabled && skipped > 0 {
                                format!("Update from logical ({skipped} skipped)")
                            } else if enabled {
                                "Update from logical".into()
                            } else if matched > 0 {
                                "Update from logical (match)".into()
                            } else {
                                "Update from logical (non)".into()
                            };
                            if ui.add_enabled(enabled, egui::Button::new(label))
                                .on_hover_text("Updates selected tables with logical counterparts; tables without one are skipped.")
                                .clicked()
                            {
                                update_from_logical = Some(targets.clone());
                                ui.close();
                            }
                            let mut skipped = 0;
                            let mut matched = 0;
                            let mut enabled = false;
                            for target in self.diagram.tables.iter().filter(|target| targets.contains(&target.id)) {
                                let (label, needs_update) = super::logical_update::table_label(
                                    target, &self.physical_logical_tables, &self.physical_logical_table_sources,
                                    self.physical_dbms.map(|dbms| self.registry.get(dbms) as &dyn crate::dbms::Dialect),
                                );
                                enabled |= needs_update;
                                skipped += usize::from(label == "Update logical from physical (non)");
                                matched += usize::from(label == "Update logical from physical (match)");
                            }
                            let label = if enabled && skipped > 0 {
                                format!("Update logical from physical ({skipped} skipped)")
                            } else if enabled {
                                "Update logical from physical".into()
                            } else if matched > 0 {
                                "Update logical from physical (match)".into()
                            } else {
                                "Update logical from physical (non)".into()
                            };
                            if ui.add_enabled(enabled, egui::Button::new(label))
                                .on_hover_text("Updates logical tables from selected physical tables; tables without a logical counterpart are skipped.")
                                .clicked()
                            {
                                update_logical_from_physical = Some(super::logical_update::Scope::Tables(targets));
                                ui.close();
                            }
                        }
                        if ui.add_enabled(clipboard_columns.is_some(), egui::Button::new("Paste columns"))
                            .on_disabled_hover_text("Select a column item in Clipboard first.")
                            .clicked()
                        {
                            paste_columns = clipboard_columns.clone().map(|text| (table.id, text));
                            ui.close();
                        }
                    });
                }
                if response.clicked() || (tool == Tool::ColumnSelect && response.secondary_clicked()) {
                    if tool == Tool::ColumnSelect {
                        if let Some(position) = response.interact_pointer_pos() {
                            let header = Rect::from_min_size(rect.min, Vec2::new(TABLE_WIDTH, HEADER_HEIGHT) * scale);
                            if header.contains(position) {
                                if response.clicked() {
                                    clicked_table = Some(table.id);
                                }
                            } else {
                                clicked_column = column_at(table, rect, scale, position)
                                    .map(|column| (table.id, column));
                                if self.native_types && response.secondary_clicked()
                                    && clicked_column.is_some_and(|(table, column)| self.is_column_selected(table, column))
                                {
                                    preserve_column_selection = true;
                                }
                                if response.clicked() {
                                    clicked_column_space = clicked_column.is_none();
                                }
                            }
                        }
                    } else {
                        clicked_table = Some(table.id);
                    }
                }
                if tool == Tool::ColumnSelect {
                    if response.drag_started_by(egui::PointerButton::Primary) {
                        self.column_drag = ui.input(|input| input.pointer.press_origin())
                            .and_then(|position| column_at(table, rect, scale, position))
                            .map(|column| (table.id, column));
                        if let Some(column) = self.column_drag {
                            clicked_column = Some(column);
                            preserve_column_selection = true;
                        }
                    }
                    if response.drag_stopped_by(egui::PointerButton::Primary) {
                        if let Some((table_id, column)) = self.column_drag.take() {
                            if table_id == table.id {
                                let mut columns: HashSet<_> = self.selected_columns.iter()
                                    .filter_map(|(id, column)| (*id == table_id).then_some(*column)).collect();
                                columns.insert(column);
                                move_column = response.interact_pointer_pos()
                                    .and_then(|position| column_drop_target(table, rect, scale, &columns, position))
                                    .map(|(primary_key, before, _)| (table_id, columns, primary_key, before));
                            }
                        }
                    }
                    let menu_target = ui.make_persistent_id(("column_context", table.id));
                    if response.secondary_clicked() {
                        ui.ctx().data_mut(|data| {
                            if let Some((_, column)) = clicked_column {
                                data.insert_temp(menu_target, column);
                            } else {
                                data.remove::<u64>(menu_target);
                            }
                        });
                    }
                    let target = ui.ctx().data(|data| data.get_temp::<u64>(menu_target));
                    if !header_context {
                        if let Some(column) = target.and_then(|id| table.columns.iter().find(|column| column.id == id)) {
                            response.context_menu(|ui| {
                                if self.native_types {
                                    let targets: HashSet<_> = if self.is_column_selected(table.id, column.id) {
                                        self.selected_columns.iter().copied()
                                            .chain(self.selected_column)
                                            .filter(|(id, _)| *id == table.id)
                                            .collect()
                                    } else {
                                        HashSet::from([(table.id, column.id)])
                                    };
                                    let ids = targets.iter().map(|(_, column)| *column).collect();
                                    let (label, enabled) = Editor::column_menu_label(
                                        table, &ids, &self.physical_logical_tables, self.physical_dbms,
                                        &self.registry, &self.physical_model_mapping_preset, &self.type_mapping_profiles,
                                        &self.physical_logical_table_sources,
                                    );
                                    if ui.add_enabled(enabled, egui::Button::new(label))
                                        .on_hover_text("Updates selected columns with logical counterparts; columns without one are skipped.")
                                        .clicked()
                                    {
                                        update_columns_from_logical = Some(targets.clone());
                                        ui.close();
                                    }
                                    let (label, enabled) = super::logical_update::column_label(
                                        table, &ids, &self.physical_logical_tables, &self.physical_logical_table_sources,
                                        self.physical_dbms.map(|dbms| self.registry.get(dbms) as &dyn crate::dbms::Dialect),
                                    );
                                    if ui.add_enabled(enabled, egui::Button::new(label))
                                        .on_hover_text("Updates selected logical columns from their physical counterparts.")
                                        .clicked()
                                    {
                                        update_logical_from_physical = Some(super::logical_update::Scope::Columns(targets));
                                        ui.close();
                                    }
                                }
                                if ui.button(format!("Delete column {}", column.name)).clicked() {
                                    delete_column = Some((table.id, column.id));
                                    ui.close();
                                }
                            });
                        }
                    }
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
                let validation = self.physical_dbms.map(|dbms| super::table_type_cache::TableTypeCache::get(
                    ui.ctx(), ui.scope_id().with(("canvas_types", table.id)), &table.columns, self.registry.get(dbms)));
                let column_errors: Vec<_> = table.columns.iter().enumerate().map(|(index, _)| {
                    validation.as_ref().and_then(|cache| cache.errors[index].as_deref())
                }).collect();
                let invalid_type = column_errors.iter().any(Option::is_some);
                let type_errors: Vec<_> = column_errors.iter().zip(&table.columns).filter_map(|(error, column)|
                    error.map(|error| format!("{}: {error}", column.name))).collect();
                if !type_errors.is_empty() {
                    response.clone().on_hover_text(type_errors.join("\n"));
                }
                let border = if invalid_type {
                    Color32::from_rgb(190, 35, 35)
                } else if self.link_source == Some(table.id) {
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
                    if invalid_type { Color32::from_rgb(235, 115, 115) } else {
                        Color32::from_rgb(table.header_color[0], table.header_color[1], table.header_color[2])
                    },
                );
                painter.rect_stroke(
                    entity,
                    rounding,
                    Stroke::new(if invalid_type { 3.0_f32 * scale } else { 1.0_f32 * scale }, border),
                    egui::StrokeKind::Inside,
                );
                let title = if let Some(badge_label) = table.kind().badge_label() {
                    let badge_width = (badge_label.len() as f32 * 7.0 + 14.0).clamp(38.0, 70.0);
                    let badge = Rect::from_min_max(
                        Pos2::new(header.right() - badge_width * scale, header.top() + 5.0 * scale),
                        Pos2::new(header.right() - 4.0 * scale, header.bottom() - 5.0 * scale),
                    );
                    painter.rect_filled(badge, 3.0 * scale, Color32::from_gray(245));
                    painter.text(
                        badge.center(),
                        egui::Align2::CENTER_CENTER,
                        badge_label,
                        egui::FontId::proportional(10.0 * scale),
                        Color32::from_gray(45),
                    );
                    Rect::from_min_max(
                        header.min + Vec2::new(4.0 * scale, 0.0),
                        Pos2::new(badge.left() - 3.0 * scale, header.bottom()),
                    )
                } else {
                    header
                };
                let title_painter = if table.kind().badge_label().is_some() {
                    painter.with_clip_rect(title)
                } else {
                    painter.clone()
                };
                title_painter.text(
                    title.center(),
                    egui::Align2::CENTER_CENTER,
                    table.qualified_name(),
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
                    let column_error = table.columns.iter().position(|candidate| candidate.id == column.id)
                        .and_then(|index| column_errors[index]);
                    if self.selected_column == Some((table.id, column.id))
                        || self.selected_columns.contains(&(table.id, column.id)) {
                        painter.rect_filled(
                            Rect::from_min_max(
                                Pos2::new(rect.left() + scale, y - ROW_HEIGHT * scale / 2.0),
                                Pos2::new(rect.right() - scale, y + ROW_HEIGHT * scale / 2.0),
                            ),
                            0.0,
                            Color32::from_rgb(212, 233, 251),
                        );
                    }
                    if column_error.is_some() {
                        painter.rect_filled(
                            Rect::from_min_max(
                                Pos2::new(rect.left() + scale, y - ROW_HEIGHT * scale / 2.0),
                                Pos2::new(rect.right() - scale, y + ROW_HEIGHT * scale / 2.0),
                            ),
                            0.0,
                            Color32::from_rgb(255, 220, 220),
                        );
                    }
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
                        if column_error.is_some() { Color32::from_rgb(190, 35, 35) } else { Color32::from_gray(30) },
                    );
                    let type_clip = Rect::from_min_max(
                        Pos2::new(rect.left() + 134.0 * scale, y - ROW_HEIGHT / 2.0 * scale),
                        Pos2::new(rect.right() - 5.0 * scale, y + ROW_HEIGHT / 2.0 * scale),
                    );
                    let type_text = if let Some(length) = column.length {
                        format!("{}({length})", column.data_type)
                    } else {
                        column.data_type.clone()
                    };
                    let formatted_type = if self.native_types {
                        self.identifier_quoting.format_type(&type_text,
                            self.registry.get(self.physical_dbms.unwrap_or_default()))
                    } else {
                        Ok(type_text.clone())
                    };
                    painter.with_clip_rect(type_clip).text(
                        Pos2::new(rect.right() - 6.0 * scale, y),
                        egui::Align2::RIGHT_CENTER,
                        formatted_type.as_deref().unwrap_or(&type_text),
                        egui::FontId::proportional(11.0 * scale),
                        if formatted_type.is_err() || column_error.is_some() {
                            Color32::from_rgb(190, 35, 35)
                        } else { Color32::from_rgb(118, 144, 164) },
                    );
                }
                if let Some((table_id, column)) = self.column_drag {
                    if table_id == table.id {
                        let mut columns: HashSet<_> = self.selected_columns.iter()
                            .filter_map(|(id, column)| (*id == table_id).then_some(*column)).collect();
                        columns.insert(column);
                        if let Some((_, _, y)) = response.interact_pointer_pos()
                            .and_then(|position| column_drop_target(table, rect, scale, &columns, position))
                        {
                            painter.line_segment(
                                [Pos2::new(rect.left() + 4.0 * scale, y), Pos2::new(rect.right() - 4.0 * scale, y)],
                                Stroke::new(2.0 * scale, Color32::from_rgb(45, 114, 170)),
                            );
                        }
                    }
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
            if let Some((table_id, column_id)) = clicked_column {
                self.clear_explorer_selection();
                self.selected_relationship = None;
                let modifiers = if preserve_column_selection {
                    egui::Modifiers::NONE
                } else {
                    ui.input(|input| input.modifiers)
                };
                self.select_canvas_column(table_id, column_id, modifiers, preserve_column_selection);
                self.selected = Some(table_id);
                self.selected_tables = HashSet::from([table_id]);
                self.relationship_source = None;
            } else if clicked_column_space || (tool == Tool::ColumnSelect && clicked_table.is_none() && canvas_response.clicked()) {
                self.clear_explorer_selection();
                self.selected = None;
                self.selected_tables.clear();
                self.clear_column_selection();
                self.selected_relationship = None;
                self.relationship_source = None;
            }
            if let Some((table_id, delta)) = dragged_table {
                if !self.selected_tables.contains(&table_id) {
                    self.click_table(table_id);
                }
                self.route_cache.begin_selection_drag(&self.diagram, &self.selected_tables);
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
            if dropped_table {
                self.route_cache.finish_selection_drag(&self.diagram);
                ui.ctx().request_repaint();
            }
            if tool == Tool::Select && canvas_response.clicked() {
                self.clear_column_selection();
                self.selected_tables.clear();
                self.selected = None;
                self.relationship_source = None;
                self.clear_explorer_selection();
                self.selected_relationship = ui.input(|input| input.pointer.interact_pos())
                    .and_then(|position| {
                        let point = Pos2::ZERO + (position - canvas.min) / scale;
                        if self.diagram.tables.iter().any(|table| table_rect(table).contains(point)) {
                            return None;
                        }
                        if self.relationship_display == view_diagram::RelationshipDisplay::Sql {
                            None
                        } else if self.sql_join_ids.is_empty() {
                            relationship_at(&self.diagram, &self.route_cache, point, 7.0 / scale)
                        } else {
                            relationship_at_filtered(&self.diagram, &self.route_cache, point, 7.0 / scale, &self.sql_join_ids)
                        }
                    });
            }
            if tool == Tool::Select && canvas_response.drag_started() {
                self.clear_column_selection();
                self.selected_relationship = None;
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
            } else if tool == Tool::ColumnSelect && pointer_over_canvas {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        });
        if !ui.input(|input| input.pointer.primary_down()) {
            self.column_drag = None;
        }
        if requested_offset.is_some() {
            ui.style_mut().spacing.scroll.kinetic.rubber_band = rubber_band;
        }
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
        self.canvas_update_logical = update_logical_from_physical;
        if let Some(tables) = update_from_logical {
            match self.update_tables_from_logical(&tables) {
                Ok(()) => self.canvas_table_update_completed = true,
                Err(error) => self.error = Some(format!("Could not update from logical: {error}")),
            }
        }
        if let Some(columns) = update_columns_from_logical {
            match self.update_columns_from_logical(&columns) {
                Ok(()) => self.canvas_table_update_completed = true,
                Err(error) => self.error = Some(format!("Could not update from logical: {error}")),
            }
        }
        if let Some((table, column)) = delete_column {
            self.delete_column(table, column);
        }
        if let Some((table, text)) = paste_columns {
            self.record_history(None);
            self.clear_explorer_selection();
            self.clear_column_selection();
            self.selected = Some(table);
            self.selected_tables = HashSet::from([table]);
            self.selected_relationship = None;
            match self.paste_columns(&text) {
                Ok(()) => {
                    self.capture_toolbar_edit();
                    self.canvas_paste_completed = true;
                }
                Err(error) => self.error = Some(format!("Clipboard: {error}")),
            }
        }
        if let Some((table, columns, primary_key, before)) = move_column {
            let edit = table_details::TableEdit::MoveColumns { columns, primary_key, before };
            match edit.apply(&mut self.diagram, table, "TEXT") {
                Ok(()) => self.capture_toolbar_edit(),
                Err(error) => self.error = Some(format!("Could not move column: {error}")),
            }
        }
    }
}

fn column_at(table: &Table, rect: Rect, scale: f32, position: Pos2) -> Option<u64> {
    ordered_columns(table).enumerate().find_map(|(row, column)| {
        let y = rect.top() + column_row_y(row, column.primary_key) * scale;
        let bounds = Rect::from_min_max(
            Pos2::new(rect.left(), y - ROW_HEIGHT * scale / 2.0),
            Pos2::new(rect.right(), y + ROW_HEIGHT * scale / 2.0),
        );
        bounds.contains(position).then_some(column.id)
    })
}

fn column_drop_target(
    table: &Table, rect: Rect, scale: f32, columns: &HashSet<u64>, position: Pos2,
) -> Option<(bool, Option<u64>, f32)> {
    if !rect.contains(position) || position.y < rect.top() + HEADER_HEIGHT * scale {
        return None;
    }
    let key_count = table.columns.iter().filter(|item| item.primary_key).count();
    let divider_top = rect.top() + (HEADER_HEIGHT + key_count as f32 * ROW_HEIGHT) * scale;
    let primary_key = position.y < divider_top + KEY_DIVIDER_HEIGHT * scale / 2.0;
    let group: Vec<_> = ordered_columns(table).enumerate()
        .filter(|(_, item)| item.primary_key == primary_key && !columns.contains(&item.id))
        .map(|(row, item)| (item.id, rect.top() + column_row_y(row, primary_key) * scale))
        .collect();
    let next = group.iter().find(|(_, y)| position.y < *y);
    let line = next.map(|(_, y)| *y - ROW_HEIGHT * scale / 2.0)
        .or_else(|| group.last().map(|(_, y)| *y + ROW_HEIGHT * scale / 2.0))
        .unwrap_or(if primary_key { divider_top } else { divider_top + KEY_DIVIDER_HEIGHT * scale });
    Some((primary_key, next.map(|(id, _)| *id), line))
}

pub fn relationship_at(diagram: &Diagram, cache: &routing::RouteCache, point: Pos2, tolerance: f32) -> Option<u64> {
    relationship_at_filtered(diagram, cache, point, tolerance, &HashSet::new())
}

pub fn relationship_at_filtered(diagram: &Diagram, cache: &routing::RouteCache, point: Pos2, tolerance: f32, excluded: &HashSet<u64>) -> Option<u64> {
    let representatives = notation::composite_connector_representatives(diagram, excluded);
    diagram.relationships.iter().filter(|relationship| !excluded.contains(&relationship.id)
        && representatives.get(&relationship.id).is_none_or(|id| *id == relationship.id)).filter_map(|relationship| {
        let path = cache.path(diagram, relationship)?;
        let distance = path.windows(2).map(|pair| {
            let delta = pair[1] - pair[0];
            let length = delta.length_sq();
            let t = if length > 0.0 { ((point - pair[0]).dot(delta) / length).clamp(0.0, 1.0) } else { 0.0 };
            point.distance(pair[0] + delta * t)
        }).min_by(f32::total_cmp)?;
        (distance <= tolerance).then_some((relationship.id, distance))
    }).min_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)))
        .map(|(id, _)| id)
}

pub fn table_rect(table: &Table) -> Rect {
    Rect::from_min_size(
        Pos2::new(table.x, table.y),
        Vec2::new(
            TABLE_WIDTH,
            HEADER_HEIGHT + table.columns.len() as f32 * ROW_HEIGHT + KEY_DIVIDER_HEIGHT + 8.0,
        ),
    )
}

pub fn ordered_columns(table: &Table) -> impl Iterator<Item = &Column> {
    table
        .columns
        .iter()
        .filter(|column| column.primary_key)
        .chain(table.columns.iter().filter(|column| !column.primary_key))
}

pub fn column_row_y(row: usize, primary_key: bool) -> f32 {
    HEADER_HEIGHT
        + (row as f32 + 0.5) * ROW_HEIGHT
        + if primary_key { 0.0 } else { KEY_DIVIDER_HEIGHT }
}

pub fn tables_in_rect(diagram: &Diagram, rect: Rect) -> HashSet<u64> {
    diagram
        .tables
        .iter()
        .filter(|table| rect.intersects(table_rect(table)))
        .map(|table| table.id)
        .collect()
}

pub fn selection_bounds(diagram: &Diagram, selected: &HashSet<u64>) -> Option<Rect> {
    diagram
        .tables
        .iter()
        .filter(|table| selected.contains(&table.id))
        .map(table_rect)
        .reduce(|a, b| a.union(b))
}

pub fn move_selection(diagram: &mut Diagram, selected: &HashSet<u64>, delta: Vec2) {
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

pub fn draw_marching_ants(painter: &egui::Painter, rect: Rect, time: f64) {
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

pub fn relationship_points(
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
