use crate::diagram::models::Schema;
use eframe::egui;
use super::query_editor::State;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum BackendChoice {
    #[default]
    Egui,
    #[cfg(windows)]
    Scintilla,
}

pub struct EditorInput<'a> {
    pub id: u64,
    pub sql: &'a mut String,
    pub height: f32,
    pub schema: Option<&'a Schema>,
    pub database: &'a str,
    pub other_schemas: &'a [(&'a str, &'a str, &'a Schema)],
    pub wrap_names: bool,
    pub zoom_percent: u32,
}

/// Document synchronization and one viewport render, never per-character dispatch.
pub trait TextEditorBackend {
    fn synchronize(&mut self, sql: &mut String) -> Result<(), String>;
    fn show(&mut self, ui: &mut egui::Ui, input: EditorInput<'_>, shared: &mut State) -> Result<(), String>;
    fn hide(&self);
}

pub struct EguiBackend;

impl TextEditorBackend for EguiBackend {
    fn synchronize(&mut self, _sql: &mut String) -> Result<(), String> { Ok(()) }
    fn hide(&self) {}
    fn show(&mut self, ui: &mut egui::Ui, input: EditorInput<'_>, shared: &mut State) -> Result<(), String> {
        super::query_editor::show_legacy(ui, input.id, input.sql, shared, input.height,
            input.schema, input.database, input.other_schemas, input.wrap_names, input.zoom_percent);
        Ok(())
    }
}

pub fn synchronize(sql: &mut String, state: &mut State) -> Result<(), String> {
    if let Some(backend) = &mut state.backend { backend.synchronize(sql)?; }
    Ok(())
}

pub fn hide(state: &State) {
    if let Some(backend) = &state.backend { backend.hide(); }
}

pub fn obscured(ctx: &egui::Context) -> bool {
    ctx.any_popup_open() || ctx.memory(|memory| memory.layer_ids().any(|layer|
        matches!(layer.order, egui::Order::Middle | egui::Order::Foreground)
            && memory.areas().is_visible(&layer)))
}

pub fn switch(choice: BackendChoice, sql: &mut String, state: &mut State) -> Result<(), String> {
    if choice != state.backend_choice {
        synchronize(sql, state)?;
        hide(state);
        state.backend = None;
        state.backend_choice = choice;
        state.error = None;
    }
    Ok(())
}

pub fn show(ui: &mut egui::Ui, input: EditorInput<'_>, state: &mut State) {
    let backend = state.backend.take().map(Ok).unwrap_or_else(|| create(ui.ctx(), state.backend_choice, &*state.dialect()));
    match backend {
        Ok(mut backend) => {
            let result = backend.show(ui, input, state);
            if let Err(error) = result {
                backend.hide();
                state.error = Some(error);
            }
            state.backend = Some(backend);
        }
        Err(error) => state.error = Some(error),
    }
    if state.backend_choice != BackendChoice::Egui {
        if let Some(error) = &state.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        if let Some(error) = &state.analysis_error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
    }
}

fn create(_ctx: &egui::Context, choice: BackendChoice, _dialect: &dyn crate::dbms::Dialect) -> Result<Box<dyn TextEditorBackend>, String> {
    match choice {
        BackendChoice::Egui => Ok(Box::new(EguiBackend)),
        #[cfg(windows)]
        BackendChoice::Scintilla => {
            let parent = _ctx.data(|data| data.get_temp::<usize>(host_id()))
                .ok_or("The native SQL editor is not attached to an application window.")?;
            Ok(Box::new(super::query_editor_scintilla::ScintillaBackend::new(parent, _ctx, _dialect)?))
        }
    }
}

#[cfg(windows)]
fn host_id() -> egui::Id { egui::Id::unique("sql_native_host") }

#[cfg(windows)]
pub fn set_host(frame: &eframe::Frame, ctx: &egui::Context) -> Result<(), String> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = frame.window_handle().map_err(|error| format!("Cannot access SQL editor host: {error}"))?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return Err("The native SQL editor requires a Windows host.".into());
    };
    ctx.data_mut(|data| data.insert_temp(host_id(), handle.hwnd.get() as usize));
    Ok(())
}

pub fn picker(_ui: &mut egui::Ui, _sql: &mut String, _state: &mut State) {
    #[cfg(windows)]
    {
        let mut choice = _state.backend_choice;
        egui::ComboBox::from_id_salt("sql_editor_backend")
            .selected_text(match choice { BackendChoice::Egui => "egui editor", BackendChoice::Scintilla => "Scintilla (trial)" })
            .show_ui(_ui, |ui| {
                ui.selectable_value(&mut choice, BackendChoice::Egui, "egui editor");
                ui.selectable_value(&mut choice, BackendChoice::Scintilla, "Scintilla (trial)");
            }).response.on_hover_text("Switching editors preserves SQL text but resets undo history. Scintilla is a Windows-only trial.");
        if choice != _state.backend_choice {
            if let Err(error) = switch(choice, _sql, _state) { _state.error = Some(error); }
        }
    }
}
