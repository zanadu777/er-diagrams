use super::{DesignTab, Editor};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};

#[derive(Clone, Copy)]
pub enum TabKind {
    Logical,
    Physical,
    Query,
}

pub const TAB_PADDING: f32 = 8.0;
pub const TAB_BUTTON: f32 = 16.0;
pub const TAB_BUTTON_GAP: f32 = 4.0;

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

pub struct TabResponse {
    pub response: egui::Response,
    pub close: bool,
    pub pin: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabCommand {
    Close { tabs: Vec<DesignTab>, activate: Option<DesignTab> },
    TogglePin(DesignTab),
}

pub fn close_button_center(rect: Rect) -> Pos2 {
    Pos2::new(rect.right() - TAB_BUTTON_GAP - TAB_BUTTON / 2.0, rect.center().y)
}

pub fn pin_button_center(rect: Rect) -> Pos2 {
    close_button_center(rect) - Vec2::new(TAB_BUTTON, 0.0)
}

pub fn icon_color(dark: bool) -> Color32 {
    Color32::from_gray(if dark { 170 } else { 105 })
}

fn rotate_45(center: Pos2, points: &[(f32, f32)]) -> Vec<Pos2> {
    let (sin, cos) = std::f32::consts::FRAC_PI_4.sin_cos();
    points.iter().map(|&(x, y)| center + Vec2::new(x * cos - y * sin, x * sin + y * cos)).collect()
}

/// Push-pin tilted 45? with the needle towards the lower left: hollow when unpinned, filled when pinned.
fn draw_pin(painter: &egui::Painter, center: Pos2, pinned: bool, color: Color32) {
    let stroke = Stroke::new(1.1, color);
    let fill = if pinned { color } else { Color32::TRANSPARENT };
    let head = rotate_45(center, &[(-2.0, -6.5), (2.0, -6.5), (2.0, -1.5), (-2.0, -1.5)]);
    let collar = rotate_45(center, &[(-4.0, -1.5), (4.0, -1.5), (4.0, 0.5), (-4.0, 0.5)]);
    for shape in [head, collar] {
        painter.add(egui::Shape::convex_polygon(shape, fill, stroke));
    }
    let needle = rotate_45(center, &[(0.0, 0.5), (0.0, 6.5)]);
    painter.line_segment([needle[0], needle[1]], stroke);
}

pub(super) fn pin_button(ui: &mut egui::Ui, pinned: bool, description: &str) -> egui::Response {
    let response = ui.add(egui::Button::new("").min_size(Vec2::splat(20.0)));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), description));
    if ui.is_rect_visible(response.rect) {
        draw_pin(ui.painter(), response.rect.center(), pinned, icon_color(ui.visuals().dark_mode));
    }
    response.on_hover_text(description)
}

/// SSMS-style tab: pinned tabs always show their pin; close and pin appear on the active or hovered tab.
pub fn tab(ui: &mut egui::Ui, title: &str, active: bool, pinned: bool, kind: TabKind) -> TabResponse {
    tab_with_status(ui, title, active, pinned, kind, None)
}

fn tab_with_status(
    ui: &mut egui::Ui,
    title: &str,
    active: bool,
    pinned: bool,
    kind: TabKind,
    status: Option<&str>,
) -> TabResponse {
    let text_style = egui::TextStyle::Button.resolve(ui.style());
    let error = status.is_some();
    let error_color = ui.visuals().error_fg_color;
    let text_color = if error { error_color } else { ui.visuals().strong_text_color() };
    let text = ui.painter().layout_no_wrap(title.to_owned(), text_style, text_color);
    let size = Vec2::new(
        TAB_PADDING + text.size().x + TAB_BUTTON_GAP + TAB_BUTTON * 2.0 + TAB_BUTTON_GAP,
        text.size().y + 8.0,
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = ui.rect_contains_pointer(rect);
    let painter = ui.painter().clone();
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
    if active {
        let fill = if error {
            if ui.visuals().dark_mode {
                Color32::from_rgb(92, 40, 42)
            } else {
                Color32::from_rgb(255, 190, 190)
            }
        } else {
            kind.selected_color(ui.visuals().dark_mode)
        };
        painter.add(egui::Shape::convex_polygon(outline.clone(), fill, Stroke::NONE));
        painter.add(egui::Shape::line(
            outline,
            if error { Stroke::new(1.5, error_color) } else { border },
        ));
        painter.line_segment(
            [rect.left_bottom() + Vec2::new(1.0, 0.0), rect.right_bottom() - Vec2::new(1.0, 0.0)],
            Stroke::new(2.0_f32, kind.surface_color(ui.visuals().panel_fill)),
        );
    } else if error {
        painter.rect_filled(
            rect.shrink2(Vec2::new(0.0, 1.0)),
            3.0,
            if ui.visuals().dark_mode {
                Color32::from_rgb(92, 40, 42)
            } else {
                Color32::from_rgb(255, 220, 220)
            },
        );
    } else if hovered {
        painter.rect_filled(rect.shrink2(Vec2::new(0.0, 1.0)), 3.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    let text_color = if error {
        error_color
    } else if active {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().text_color()
    };
    painter.galley(Pos2::new(rect.left() + TAB_PADDING, rect.center().y - text.size().y / 2.0), text, text_color);
    let icon_color = icon_color(ui.visuals().dark_mode);
    let icon = Stroke::new(1.3, icon_color);
    let button = |center: Pos2, salt: &str, tip: &str| {
        let button_rect = Rect::from_center_size(center, Vec2::splat(TAB_BUTTON));
        let button = ui.interact(button_rect, response.id.with(salt), Sense::click()).on_hover_text(tip);
        if button.hovered() {
            painter.rect_filled(button_rect, 3.0, ui.visuals().widgets.hovered.bg_fill);
        }
        button.clicked()
    };
    let mut pin = false;
    if pinned || active || hovered {
        let center = pin_button_center(rect);
        pin = button(center, "pin", if pinned { "Unpin tab" } else { "Pin tab" });
        draw_pin(&painter, center, pinned, icon_color);
    }
    let mut close = false;
    if active || hovered {
        let center = close_button_center(rect);
        close = button(center, "close", &format!("Close {title}"));
        painter.line_segment([center + Vec2::new(-3.5, -3.5), center + Vec2::new(3.5, 3.5)], icon);
        painter.line_segment([center + Vec2::new(-3.5, 3.5), center + Vec2::new(3.5, -3.5)], icon);
    }
    close |= response.middle_clicked();
    let response = if let Some(status) = status {
        response.on_hover_text(status)
    } else {
        response
    };
    TabResponse { response, close, pin }
}

fn menu_item(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
    let clicked = ui.add_enabled(enabled, egui::Button::new(label)).clicked();
    if clicked { ui.close(); }
    clicked
}

#[derive(Debug, PartialEq, Eq)]
pub struct CloseTargets {
    pub others: Vec<DesignTab>,
    pub right: Vec<DesignTab>,
    pub unpinned: Vec<DesignTab>,
}

/// Pinned tabs survive "Close Other Tabs" and "Close Tabs to the Right", as in Visual Studio/SSMS.
pub fn close_targets(order: &[DesignTab], pinned: &[DesignTab], index: usize) -> CloseTargets {
    let unpinned = |tab: &&DesignTab| !pinned.contains(tab);
    CloseTargets {
        others: order.iter().enumerate().filter(|(i, _)| *i != index).map(|(_, tab)| tab).filter(unpinned).copied().collect(),
        right: order.iter().skip(index + 1).filter(unpinned).copied().collect(),
        unpinned: order.iter().filter(unpinned).copied().collect(),
    }
}

pub fn ordered_tabs(mut tabs: Vec<DesignTab>, pinned: &[DesignTab]) -> Vec<DesignTab> {
    tabs.sort_by_key(|id| pinned.iter().position(|pin| pin == id).unwrap_or(usize::MAX));
    tabs
}

pub fn tab_strip(
    ui: &mut egui::Ui,
    active: &mut super::DesignTab,
    open_design_tabs: &[bool; 3],
    queries: &super::query::QueryState,
    physical_tabs: &[(DesignTab, String)],
    view_tabs: &[(u64, String, bool)],
    pinned: &[DesignTab],
) -> Option<TabCommand> {
    tab_strip_with_errors(
        ui,
        active,
        open_design_tabs,
        queries,
        physical_tabs,
        view_tabs,
        pinned,
        &[],
    )
}

pub fn tab_strip_with_errors(
    ui: &mut egui::Ui,
    active: &mut super::DesignTab,
    open_design_tabs: &[bool; 3],
    queries: &super::query::QueryState,
    physical_tabs: &[(DesignTab, String)],
    view_tabs: &[(u64, String, bool)],
    pinned: &[DesignTab],
    physical_errors: &[(DesignTab, String)],
) -> Option<TabCommand> {
    let active_id = egui::Id::unique("last_visible_design_tab");
    let changed = ui.ctx().data_mut(|data| {
        let changed = data.get_temp::<super::DesignTab>(active_id) != Some(*active);
        data.insert_temp(active_id, *active);
        changed
    });
    let mut entries: Vec<(DesignTab, String, TabKind, Option<String>)> = Vec::new();
    for (index, (id, name)) in DESIGN_TABS.iter().enumerate() {
        if open_design_tabs[index] { entries.push((*id, (*name).to_owned(), TabKind::Logical, None)); }
    }
    for (tab, name) in physical_tabs {
        let status = physical_errors.iter().find(|(candidate, _)| candidate == tab).map(|(_, error)| error.clone());
        entries.push((*tab, name.clone(), TabKind::Physical, status));
    }
    for (id, name, native) in view_tabs {
        entries.push((DesignTab::ViewDiagram(*id), name.clone(), if *native { TabKind::Physical } else { TabKind::Logical }, None));
    }
    for (id, name) in queries.tabs() {
        entries.push((DesignTab::Query(id), name, TabKind::Query, None));
    }
    let order = ordered_tabs(entries.iter().map(|(id, _, _, _)| *id).collect(), pinned);
    entries.sort_by_key(|(id, _, _, _)| order.iter().position(|tab| tab == id));
    let is_pinned = |id: &DesignTab| pinned.contains(id);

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
    let mut command = None;
    ui.scope_builder(egui::UiBuilder::new().max_rect(tab_rect), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let mut scroll = egui::style::ScrollStyle::floating();
        scroll.bar_width = 4.0;
        scroll.floating_allocated_width = 0.0;
        ui.spacing_mut().scroll = scroll;
        egui::ScrollArea::horizontal()
            .id_salt("design_tab_scroll")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (position, (id, name, kind, status)) in entries.iter().enumerate() {
                        let id = *id;
                        let output = tab_with_status(ui, name, *active == id, is_pinned(&id), *kind, status.as_deref());
                        if changed && *active == id {
                            output.response.scroll_to_me(Some(if matches!(id, DesignTab::Query(_)) { egui::Align::RIGHT } else { egui::Align::LEFT }));
                        }
                        if output.close {
                            command = Some(TabCommand::Close { tabs: vec![id], activate: None });
                        } else if output.pin {
                            command = Some(TabCommand::TogglePin(id));
                        } else if output.response.clicked() {
                            *active = id;
                        }
                        output.response.context_menu(|ui| {
                            let targets = close_targets(&order, pinned, position);
                            if menu_item(ui, "Close", true) {
                                command = Some(TabCommand::Close { tabs: vec![id], activate: None });
                            }
                            if menu_item(ui, "Close Other Tabs", !targets.others.is_empty()) {
                                command = Some(TabCommand::Close { tabs: targets.others.clone(), activate: Some(id) });
                            }
                            if menu_item(ui, "Close Tabs to the Right", !targets.right.is_empty()) {
                                command = Some(TabCommand::Close { tabs: targets.right.clone(), activate: Some(id) });
                            }
                            if menu_item(ui, "Close Unpinned Tabs", !targets.unpinned.is_empty()) {
                                command = Some(TabCommand::Close { tabs: targets.unpinned.clone(), activate: None });
                            }
                            if menu_item(ui, "Close All Tabs", true) {
                                command = Some(TabCommand::Close { tabs: order.clone(), activate: None });
                            }
                            ui.separator();
                            if menu_item(ui, if is_pinned(&id) { "Unpin Tab" } else { "Pin Tab" }, true) {
                                command = Some(TabCommand::TogglePin(id));
                            }
                        });
                    }
                });
            });
    });
    command
}
pub const DESIGN_TABS: [(DesignTab, &str); 3] = [
    (DesignTab::Logical, "Logical Model"),
    (DesignTab::Columnar, "Columnar"),
    (DesignTab::Grid, "Logical grid"),
];

impl Editor {
    pub fn design_tab_open(&self, tab: DesignTab) -> bool {
        DESIGN_TABS.iter().position(|(id, _)| *id == tab)
            .is_some_and(|index| self.open_design_tabs[index])
    }

    pub fn tab_exists(&self, tab: DesignTab) -> bool {
        match tab {
            DesignTab::Physical(model, physical) => self.physical_editors.contains_key(&(model, physical)),
            DesignTab::PhysicalColumnar(model, physical) => self.physical_columnar_editors.contains_key(&(model, physical)),
            DesignTab::ViewDiagram(id) => self.view_diagrams.contains_key(&id),
            DesignTab::Query(id) => self.queries.tabs().any(|(query, _)| query == id),
            other => self.design_tab_open(other),
        }
    }

    pub fn apply_tab_command(&mut self, command: TabCommand) {
        match command {
            TabCommand::TogglePin(tab) => {
                if let Some(index) = self.pinned_tabs.iter().position(|pinned| *pinned == tab) {
                    self.pinned_tabs.remove(index);
                } else {
                    self.pinned_tabs.push(tab);
                }
            }
            TabCommand::Close { tabs, activate } => {
                if let Some(tab) = activate {
                    self.active_tab = tab;
                }
                for tab in tabs {
                    match tab {
                        DesignTab::Query(id) => self.close_query(id),
                        other => self.close_design_tab(other),
                    }
                }
                self.prune_pinned_tabs();
            }
        }
    }

    pub fn prune_pinned_tabs(&mut self) {
        let pinned = std::mem::take(&mut self.pinned_tabs);
        self.pinned_tabs = pinned.into_iter().filter(|tab| self.tab_exists(*tab)).collect();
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
            .or_else(|| self.physical_columnar_editors.keys().next().map(|&(m, p)| DesignTab::PhysicalColumnar(m, p)))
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
        if let DesignTab::PhysicalColumnar(model, physical) = tab {
            self.ensure_physical_columnar(model, physical);
            self.sync_physical_columnar(model, physical);
            self.physical_columnar_editors.remove(&(model, physical));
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
