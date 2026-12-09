use super::{DesignTab, Editor};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};

#[derive(Clone, Copy)]
pub enum TabKind {
    Logical,
    Physical,
    Query,
}

pub fn strip_color(dark: bool) -> Color32 {
    Color32::from_gray(if dark { 48 } else { 215 })
}

impl TabKind {
    pub fn selected_color(self, dark: bool) -> Color32 {
        match (self, dark) {
            (Self::Logical, false) => Color32::from_rgb(195, 223, 245),
            (Self::Physical, false) => Color32::from_rgb(198, 232, 199),
            (Self::Query, false) => Color32::WHITE,
            (Self::Logical, true) => Color32::from_rgb(40, 78, 111),
            (Self::Physical, true) => Color32::from_rgb(43, 85, 55),
            (Self::Query, true) => Color32::from_gray(75),
        }
    }

    pub fn surface_color(self, frame: Color32) -> Color32 {
        match self {
            Self::Logical => super::canvas::LOGICAL_BACKGROUND,
            Self::Physical => super::canvas::PHYSICAL_BACKGROUND,
            Self::Query => frame,
        }
    }
}

pub fn tab(ui: &mut egui::Ui, title: &str, active: bool, close: bool, kind: TabKind) -> (egui::Response, bool) {
    let close = close && active;
    let text_style = egui::TextStyle::Button.resolve(ui.style());
    let text = ui.painter().layout_no_wrap(
        title.to_owned(),
        text_style,
        ui.visuals().strong_text_color(),
    );
    let size = Vec2::new(
        text.size().x + 20.0 + if close { 20.0 } else { 0.0 },
        text.size().y + 8.0,
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let frame = ui.visuals().panel_fill;
    let fill = if active {
        kind.selected_color(ui.visuals().dark_mode)
    } else if response.hovered() {
        ui.visuals().widgets.hovered.bg_fill
    } else {
        strip_color(ui.visuals().dark_mode)
    };
    let border = Stroke::new(1.0_f32, ui.visuals().widgets.noninteractive.bg_stroke.color);
    let top = rect.top() + 0.5;
    let outline = vec![
        Pos2::new(rect.left() + 0.5, rect.bottom()),
        Pos2::new(rect.left() + 0.5, top + 5.0),
        Pos2::new(rect.left() + 5.0, top),
        Pos2::new(rect.right() - 5.0, top),
        Pos2::new(rect.right() - 0.5, top + 5.0),
        Pos2::new(rect.right() - 0.5, rect.bottom()),
    ];
    ui.painter().add(egui::Shape::convex_polygon(
        outline.clone(),
        fill,
        Stroke::NONE,
    ));
    if active || response.hovered() {
        ui.painter().add(egui::Shape::line(outline, border));
    }
    if active {
        ui.painter().line_segment(
            [
                rect.left_bottom() + Vec2::new(1.0, 0.0),
                rect.right_bottom() - Vec2::new(1.0, 0.0),
            ],
            Stroke::new(2.0_f32, kind.surface_color(frame)),
        );
    }
    ui.painter().galley(
        rect.center() - text.size() / 2.0 - Vec2::new(if close { 10.0 } else { 0.0 }, 0.0),
        text,
        ui.visuals().strong_text_color(),
    );
    let mut closed = false;
    if close {
        let close_rect = Rect::from_center_size(
            Pos2::new(rect.right() - 13.0, rect.center().y),
            Vec2::splat(16.0),
        );
        let close_response = ui
            .interact(close_rect, response.id.with("close"), Sense::click())
            .on_hover_text(format!("Close {title}"));
        if close_response.hovered() {
            ui.painter()
                .rect_filled(close_rect, 3.0, ui.visuals().widgets.hovered.bg_fill);
        }
        let stroke = Stroke::new(1.3, ui.visuals().strong_text_color());
        let center = close_rect.center();
        ui.painter().line_segment(
            [center + Vec2::new(-3.5, -3.5), center + Vec2::new(3.5, 3.5)],
            stroke,
        );
        ui.painter().line_segment(
            [center + Vec2::new(-3.5, 3.5), center + Vec2::new(3.5, -3.5)],
            stroke,
        );
        closed = close_response.clicked();
    }
    (response, closed)
}

pub fn tab_strip(
    ui: &mut egui::Ui,
    active: &mut super::DesignTab,
    open_design_tabs: &[bool; 3],
    queries: &super::query::QueryState,
    physical_tabs: &[(usize, usize, String)],
    view_tabs: &[(u64, String, bool)],
) -> Option<DesignTab> {
    let active_id = egui::Id::unique("last_visible_design_tab");
    let changed = ui.ctx().data_mut(|data| {
        let changed = data.get_temp::<super::DesignTab>(active_id) != Some(*active);
        data.insert_temp(active_id, *active);
        changed
    });
    let height = ui.text_style_height(&egui::TextStyle::Button) + 10.0;
    let (strip, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let fill = strip_color(ui.visuals().dark_mode);
    ui.painter().rect_filled(strip, 0.0, fill);
    ui.painter().line_segment(
        [strip.left_bottom(), strip.right_bottom()],
        Stroke::new(1.0_f32, ui.visuals().widgets.noninteractive.bg_stroke.color),
    );
    let tab_rect = Rect::from_min_max(strip.min + Vec2::new(2.0, 2.0), strip.max);
    let mut close_tab = None;
    ui.scope_builder(egui::UiBuilder::new().max_rect(tab_rect), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.spacing_mut().scroll = egui::style::ScrollStyle::floating();
        egui::ScrollArea::horizontal()
            .id_salt("design_tab_scroll")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (index, (id, name)) in DESIGN_TABS.iter().enumerate() {
                        if !open_design_tabs[index] { continue; }
                        let (response, close) = tab(ui, name, *active == *id, true, TabKind::Logical);
                        if changed && *active == *id {
                            response.scroll_to_me(Some(egui::Align::LEFT));
                        }
                        if close {
                            close_tab = Some(*id);
                        } else if response.clicked() {
                            *active = *id;
                        }
                    }
                    for (model, physical, name) in physical_tabs {
                        let id = DesignTab::Physical(*model, *physical);
                        let (response, close) = tab(ui, name, *active == id, true, TabKind::Physical);
                        if changed && *active == id { response.scroll_to_me(Some(egui::Align::LEFT)); }
                        if close { close_tab = Some(id); }
                        else if response.clicked() { *active = id; }
                    }
                    for (id, name, native) in view_tabs {
                        let id = DesignTab::ViewDiagram(*id);
                        let kind = if *native { TabKind::Physical } else { TabKind::Logical };
                        let (response, close) = tab(ui, name, *active == id, true, kind);
                        if changed && *active == id { response.scroll_to_me(Some(egui::Align::LEFT)); }
                        if close { close_tab = Some(id); }
                        else if response.clicked() { *active = id; }
                    }
                    for (id, name) in queries.tabs() {
                        let selected = *active == super::DesignTab::Query(id);
                        let (response, close) = tab(ui, &name, selected, true, TabKind::Query);
                        if changed && selected {
                            response.scroll_to_me(Some(egui::Align::RIGHT));
                        }
                        if close {
                            close_tab = Some(DesignTab::Query(id));
                        } else if response.clicked() {
                            *active = super::DesignTab::Query(id);
                        }
                    }
                });
            });
    });
    close_tab
}

pub const DESIGN_TABS: [(DesignTab, &str); 3] = [
    (DesignTab::Logical, "Logical design"),
    (DesignTab::Columnar, "Columnar"),
    (DesignTab::Grid, "Logical grid"),
];

impl Editor {
    pub fn design_tab_open(&self, tab: DesignTab) -> bool {
        DESIGN_TABS.iter().position(|(id, _)| *id == tab)
            .is_some_and(|index| self.open_design_tabs[index])
    }

    pub fn reopen_design_tab(&mut self, tab: DesignTab) {
        if let Some(index) = DESIGN_TABS.iter().position(|(id, _)| *id == tab) {
            self.open_design_tabs[index] = true;
            self.active_tab = tab;
        }
    }

    pub fn select_open_tab(&mut self) {
        self.active_tab = DESIGN_TABS.iter().enumerate()
            .find(|(index, _)| self.open_design_tabs[*index])
            .map(|(_, (tab, _))| *tab)
            .or_else(|| self.physical_editors.keys().next().map(|&(m, p)| DesignTab::Physical(m, p)))
            .or_else(|| self.view_diagrams.keys().next().map(|id| DesignTab::ViewDiagram(*id)))
            .or_else(|| self.queries.tabs().next().map(|(id, _)| DesignTab::Query(id)))
            .unwrap_or(DesignTab::None);
    }

    pub fn close_design_tab(&mut self, tab: DesignTab) {
        if let DesignTab::ViewDiagram(id) = tab {
            self.close_view_designer_with_confirmation(id, || {
                rfd::MessageDialog::new()
                    .set_title("Close view designer")
                    .set_description("The edited view SQL has not been saved to the model. Discard it?")
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show() == rfd::MessageDialogResult::Yes
            });
            return;
        }
        if let DesignTab::Physical(model, physical) = tab {
            self.ensure_physical(model, physical);
            self.sync_physical(model, physical, true);
            self.physical_editors.remove(&(model, physical));
            if self.active_tab == tab { self.select_open_tab(); }
            return;
        }
        if let Some(index) = DESIGN_TABS.iter().position(|(id, _)| *id == tab) {
            self.open_design_tabs[index] = false;
            if self.active_tab == tab { self.select_open_tab(); }
        }
    }

    pub fn close_view_designer_with_confirmation(&mut self, id: u64, confirm: impl FnOnce() -> bool) {
        if let Some(view) = self.view_diagrams.get(&id) {
            if view.sql != view.saved_sql && !confirm() {
                return;
            }
            self.view_diagrams.remove(&id);
            if self.active_tab == DesignTab::ViewDiagram(id) { self.select_open_tab(); }
        }
    }

    pub fn design_view_menu(&mut self, ui: &mut egui::Ui) {
        for (tab, name) in DESIGN_TABS {
            if ui.add_enabled(!self.design_tab_open(tab), egui::Button::new(name)).clicked() {
                self.reopen_design_tab(tab);
                ui.close();
            }
        }
    }
}
