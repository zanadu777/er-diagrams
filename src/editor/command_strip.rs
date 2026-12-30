use super::*;

const STRIP_WIDTH: f32 = 52.0;

#[derive(Clone, Copy)]
enum Command {
    Select,
    ColumnSelect,
    Link,
    Hand,
    AddTable,
}

impl Command {
    fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::ColumnSelect => "Select column",
            Self::Link => "Link",
            Self::Hand => "Hand",
            Self::AddTable => "Add table",
        }
    }

    fn tool(self) -> Option<Tool> {
        match self {
            Self::Select => Some(Tool::Select),
            Self::ColumnSelect => Some(Tool::ColumnSelect),
            Self::Link => Some(Tool::Link),
            Self::Hand => Some(Tool::Hand),
            Self::AddTable => None,
        }
    }
}

impl Editor {
    pub fn show_command_strip(&mut self, root: &mut egui::Ui) {
        egui::Panel::left("command_strip")
            .exact_size(STRIP_WIDTH)
            .resizable(false)
            .show(root, |ui| {
                if let Some((model, physical, columnar)) = self.active_tab.physical() {
                    self.ensure_physical_editor(model, physical, columnar);
                    if let Some(child) = self.physical_editor_mut(model, physical, columnar) {
                        if controls(ui, child, true, true, true) {
                            self.sync_physical_editor(model, physical, columnar);
                        }
                    } else {
                        controls(ui, self, false, false, false);
                    }
                } else if let DesignTab::ViewDiagram(id) = self.active_tab {
                    if let Some(view) = self.view_diagrams.get_mut(&id) {
                        controls(ui, &mut view.editor, true, false, false);
                    } else {
                        controls(ui, self, false, false, false);
                    }
                } else {
                    controls(ui, self, self.active_tab != DesignTab::None, true, false);
                }
            });
        self.capture_toolbar_edit();
    }
}

// Returns whether a physical table was added and must be synchronized to the parent.
fn controls(ui: &mut egui::Ui, editor: &mut Editor, enabled: bool, can_edit: bool, physical: bool) -> bool {
    let mut added = false;
    ui.vertical_centered(|ui| {
        for command in [Command::Select, Command::ColumnSelect, Command::Link, Command::Hand, Command::AddTable] {
            if matches!(command, Command::AddTable) {
                ui.add_space(5.0);
            }
            let available = enabled && (can_edit || !matches!(command, Command::ColumnSelect | Command::Link | Command::AddTable));
            let selected = command.tool().is_some_and(|tool| editor.tool == tool);
            if command_button(ui, command, available, selected).clicked() {
                if let Some(tool) = command.tool() {
                    editor.set_tool(tool);
                } else {
                    editor.set_tool(Tool::Select);
                    let id = editor.diagram.add_table();
                    if physical {
                        if let Some(native) = editor.physical_dbms.and_then(|dbms| editor.registry.get(dbms).default_key_type()) {
                            if let Some(table) = editor.diagram.tables.iter_mut().find(|table| table.id == id) {
                                table.columns[0].data_type = native.into();
                            }
                        }
                    }
                    editor.click_table(id);
                    added = true;
                }
            }
        }
    });
    added
}

fn command_button(ui: &mut egui::Ui, command: Command, enabled: bool, selected: bool) -> egui::Response {
    let mut button = egui::Button::new("").min_size(Vec2::splat(34.0));
    if command.tool().is_some() {
        button = button.selected(selected);
    }
    let response = ui.add_enabled(enabled, button);
    response.widget_info(|| {
        if command.tool().is_some() {
            egui::WidgetInfo::selected(egui::Role::RadioButton, response.enabled(), selected, command.label())
        } else {
            egui::WidgetInfo::labeled(egui::Role::Button, response.enabled(), command.label())
        }
    });
    if ui.is_rect_visible(response.rect) {
        draw_icon(ui, response.rect, command, response.enabled());
    }
    response.on_hover_text(command.label())
}

fn draw_icon(ui: &egui::Ui, rect: Rect, command: Command, enabled: bool) {
    let painter = ui.painter_at(rect);
    let color = if enabled {
        ui.visuals().widgets.inactive.fg_stroke.color
    } else {
        ui.visuals().weak_text_color()
    };
    let stroke = Stroke::new(1.5, color);
    let center = rect.center();
    let p = |x, y| center + Vec2::new(x, y);
    match command {
        Command::Select => {
            painter.add(egui::Shape::closed_line(vec![
                p(-6.0, -9.0), p(-6.0, 7.0), p(-2.0, 3.0),
                p(1.0, 9.0), p(4.0, 7.0), p(1.0, 2.0), p(6.0, 2.0),
            ], stroke));
        }
        Command::ColumnSelect => {
            painter.add(egui::Shape::closed_line(vec![
                p(-5.0, 8.0), p(-8.0, 2.0), p(-8.0, 0.0), p(-6.0, -1.0),
                p(-3.0, 2.0), p(-3.0, -8.0), p(-1.0, -9.0), p(1.0, -8.0),
                p(1.0, -3.0), p(3.0, -4.0), p(5.0, -3.0), p(7.0, -2.0),
                p(7.0, 3.0), p(5.0, 8.0),
            ], stroke));
        }
        Command::Link => {
            painter.add(egui::Shape::line(vec![
                p(-2.0, -5.0), p(1.0, -8.0), p(4.0, -8.0), p(7.0, -5.0),
                p(7.0, -2.0), p(3.0, 2.0), p(0.0, 2.0),
            ], stroke));
            painter.add(egui::Shape::line(vec![
                p(2.0, 5.0), p(-1.0, 8.0), p(-4.0, 8.0), p(-7.0, 5.0),
                p(-7.0, 2.0), p(-3.0, -2.0), p(0.0, -2.0),
            ], stroke));
        }
        Command::Hand => {
            painter.add(egui::Shape::closed_line(vec![
                p(-4.0, 10.0), p(-6.0, 7.0), p(-10.0, 3.0), p(-11.0, 1.0),
                p(-10.0, 0.0), p(-9.0, 0.0), p(-5.0, 3.0),
                p(-9.0, -6.0), p(-9.0, -7.0), p(-8.0, -8.0), p(-7.0, -7.0), p(-3.0, -2.0),
                p(-5.0, -9.0), p(-4.0, -10.0), p(-3.0, -10.0), p(-2.0, -9.0), p(-1.0, -3.0),
                p(0.0, -10.0), p(1.0, -11.0), p(2.0, -10.0), p(2.0, -3.0),
                p(5.0, -8.0), p(6.0, -8.0), p(7.0, -7.0), p(6.0, -2.0),
                p(7.0, 2.0), p(6.0, 6.0), p(4.0, 10.0),
            ], Stroke::new(1.2, color)));
        }
        Command::AddTable => {
            painter.rect_stroke(Rect::from_min_max(p(-9.0, -8.0), p(5.0, 7.0)), 1.0, stroke, egui::StrokeKind::Inside);
            painter.line_segment([p(-9.0, -3.0), p(5.0, -3.0)], stroke);
            painter.line_segment([p(-4.0, -3.0), p(-4.0, 7.0)], stroke);
            painter.line_segment([p(4.0, 4.0), p(10.0, 4.0)], stroke);
            painter.line_segment([p(7.0, 1.0), p(7.0, 7.0)], stroke);
        }
    }
}
