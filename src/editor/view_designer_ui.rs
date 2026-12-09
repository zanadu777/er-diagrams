use super::{query_editor, view_diagram::{RelationshipDisplay, ViewDiagram}};
use eframe::egui::{self, Rect, Sense, Vec2};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DesignerLayout {
    #[default]
    Horizontal,
    Vertical,
    DiagramOnly,
    SqlOnly,
}

#[derive(Default)]
pub struct DesignerAction {
    pub apply: bool,
    pub save: bool,
}

pub fn show(root: &mut egui::Ui, id: u64, view: &mut ViewDiagram, wrap: bool) -> DesignerAction {
    let mut action = DesignerAction::default();
    view.editor.capture_history(root.ctx());

    root.push_id(("view_designer", id), |root| {
        root.horizontal(|ui| {
            ui.label("Layout:");
            ui.selectable_value(
                &mut view.layout,
                DesignerLayout::Horizontal,
                "Side by side",
            )
            .on_hover_text("Show the diagram and SQL editor side by side.");
            ui.selectable_value(
                &mut view.layout,
                DesignerLayout::Vertical,
                "Top and bottom",
            )
            .on_hover_text("Show the diagram above the SQL editor.");
            ui.selectable_value(
                &mut view.layout,
                DesignerLayout::DiagramOnly,
                "Diagram only",
            )
            .on_hover_text("Expand the diagram to fill the designer.");
            ui.selectable_value(
                &mut view.layout,
                DesignerLayout::SqlOnly,
                "SQL only",
            )
            .on_hover_text("Expand the SQL editor to fill the designer.");

            ui.separator();
            if ui.button("Update diagram").on_hover_text("Rebuild the diagram from the edited SQL without saving.").clicked() {
                action.apply = true;
            }
            if ui.add_enabled(view.target.is_some(), egui::Button::new("Save to model"))
                .on_hover_text(if view.target.is_some() {
                    "Save the view definition to the model. Save the diagram file to retain it. The database is not changed."
                } else {
                    "A unique model save target is required. Open this view from the desired model."
                }).clicked() {
                action.save = true;
            }
            if view.sql != view.saved_sql {
                ui.label("Unsaved SQL");
            }
        });

        let available = root.available_size().max(Vec2::ZERO);
        let (bounds, _) = root.allocate_exact_size(available, Sense::hover());
        match view.layout {
            DesignerLayout::Horizontal => show_split(root, bounds, id, view, wrap, true),
            DesignerLayout::Vertical => show_split(root, bounds, id, view, wrap, false),
            DesignerLayout::DiagramOnly => {
                show_diagram(root, bounds, id, view);
            }
            DesignerLayout::SqlOnly => show_sql(root, bounds, id, view, wrap),
        }
    });

    view.editor.capture_history(root.ctx());
    view.editor.history_shortcuts(root.ctx());
    action
}

fn show_split(
    ui: &mut egui::Ui,
    bounds: Rect,
    id: u64,
    view: &mut ViewDiagram,
    wrap: bool,
    horizontal: bool,
) {
    let divider_size = 6.0_f32.min(if horizontal {
        bounds.width()
    } else {
        bounds.height()
    });
    let usable = (if horizontal {
        bounds.width()
    } else {
        bounds.height()
    } - divider_size)
        .max(0.0);
    let fraction = view.split_fraction.clamp(0.1, 0.9);
    let first_extent = usable * fraction;

    let (diagram_rect, divider_rect, sql_rect) = if horizontal {
        (
            Rect::from_min_size(bounds.min, Vec2::new(first_extent, bounds.height())),
            Rect::from_min_size(
                bounds.min + Vec2::new(first_extent, 0.0),
                Vec2::new(divider_size, bounds.height()),
            ),
            Rect::from_min_size(
                bounds.min + Vec2::new(first_extent + divider_size, 0.0),
                Vec2::new((usable - first_extent).max(0.0), bounds.height()),
            ),
        )
    } else {
        (
            Rect::from_min_size(bounds.min, Vec2::new(bounds.width(), first_extent)),
            Rect::from_min_size(
                bounds.min + Vec2::new(0.0, first_extent),
                Vec2::new(bounds.width(), divider_size),
            ),
            Rect::from_min_size(
                bounds.min + Vec2::new(0.0, first_extent + divider_size),
                Vec2::new(bounds.width(), (usable - first_extent).max(0.0)),
            ),
        )
    };

    show_diagram(ui, diagram_rect, id, view);

    let splitter_id = ui.make_persistent_id(("view_designer_splitter", id));
    let response = ui.interact(divider_rect, splitter_id, Sense::drag());
    let dragged = response.dragged();
    let color = if dragged || response.hovered() {
        ui.visuals().widgets.active.bg_fill
    } else {
        ui.visuals().widgets.noninteractive.bg_fill
    };
    ui.painter().rect_filled(divider_rect, 0.0, color);
    if dragged && usable > 0.0 {
        let delta = if horizontal {
            response.drag_delta().x
        } else {
            response.drag_delta().y
        };
        view.split_fraction = (fraction + delta / usable).clamp(0.1, 0.9);
        ui.ctx().request_repaint();
    }
    response
        .on_hover_cursor(if horizontal {
            egui::CursorIcon::ResizeHorizontal
        } else {
            egui::CursorIcon::ResizeVertical
        })
        .on_hover_text("Drag to resize the diagram and SQL panes.");

    show_sql(ui, sql_rect, id, view, wrap);
}

fn show_diagram(ui: &mut egui::Ui, bounds: Rect, id: u64, view: &mut ViewDiagram) {
    ui.scope_builder(egui::UiBuilder::new().max_rect(bounds), |ui| {
        ui.set_clip_rect(ui.clip_rect().intersect(bounds));
        ui.push_id(("view_designer_diagram", id), |ui| {
            let child = &mut view.editor;
            ui.horizontal_wrapped(|ui| {
                ui.label("Relationships:");
                egui::ComboBox::from_id_salt(("view_relationships", id))
                    .selected_text(match child.relationship_display {
                        RelationshipDisplay::Database => "Database",
                        RelationshipDisplay::Sql => "SQL",
                        RelationshipDisplay::Both => "Both",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut child.relationship_display, RelationshipDisplay::Database, "Database");
                        ui.selectable_value(&mut child.relationship_display, RelationshipDisplay::Sql, "SQL");
                        ui.selectable_value(&mut child.relationship_display, RelationshipDisplay::Both, "Both");
                    });
                ui.colored_label(egui::Color32::from_rgb(156, 66, 196), "SQL join")
                    .on_hover_text("SQL lines show direct JOIN ... ON column equalities. WHERE clauses are not inspected.");
                ui.label("Database relationship");
                ui.separator();
                ui.label("Diagram zoom:");
                child.zoom_control(ui);
            });
            if !view.join_warnings.is_empty() && child.relationship_display != RelationshipDisplay::Database {
                ui.collapsing(format!("SQL relationship limitations ({})", view.join_warnings.len()), |ui| {
                    for warning in &view.join_warnings {
                        ui.colored_label(ui.visuals().warn_fg_color, warning);
                    }
                });
            }
            ui.separator();
            child.canvas(ui);
        });
    });

    let child = &mut view.editor;
    if view.fit_pending
        && bounds.width() > 0.0
        && bounds.height() > 0.0
        && child.zoom.viewport.x > 0.0
        && child.zoom.viewport.y > 0.0
    {
        child.fit_all();
        view.fit_pending = false;
        ui.ctx().request_repaint();
    }
}

fn show_sql(ui: &mut egui::Ui, bounds: Rect, id: u64, view: &mut ViewDiagram, wrap: bool) {
    ui.scope_builder(egui::UiBuilder::new().max_rect(bounds), |ui| {
        ui.set_clip_rect(ui.clip_rect().intersect(bounds));
        ui.push_id(("view_designer_sql", id), |ui| {
            ui.horizontal(|ui| {
                ui.label("SQL zoom:");
                egui::ComboBox::from_id_salt(("view_designer_sql_zoom", id))
                    .selected_text(format!("{}%", view.sql_zoom))
                    .width(72.0)
                    .show_ui(ui, |ui| {
                        for zoom in [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200] {
                            ui.selectable_value(&mut view.sql_zoom, zoom, format!("{zoom}%"));
                        }
                    });
            });
            ui.separator();
            let height = ui.available_height().max(0.0);
            query_editor::show(
                ui,
                id,
                &mut view.sql,
                &mut view.sql_editor,
                height,
                Some(&view.schema),
                view.database.as_deref().unwrap_or(""),
                &[],
                wrap,
                view.sql_zoom,
            );
        });
    });
}
