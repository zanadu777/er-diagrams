use eframe::egui;
use scintilla_editor::{Event, NativeEditor, Palette};
use std::{cell::Cell, ops::Range, sync::mpsc::TryRecvError};
use super::{
    query_completion_worker::CompletionWorker,
    query_editor::State,
    query_editor_backend::{EditorInput, TextEditorBackend},
};

pub struct ScintillaBackend {
    editor: NativeEditor,
    document: String,
    initialized: bool,
    revision: u64,
    style: Option<(bool, u32, u32, u32)>,
    decorations: Option<(u64, bool)>,
    offsets: Vec<usize>,
    lines: Vec<usize>,
    findings: Vec<(Range<usize>, String)>,
    completion: Option<CompletionWorker>,
    pending_completion: Option<(u64, usize)>,
    completion_allowed: Cell<bool>,
}

impl ScintillaBackend {
    pub fn new(parent: usize, ctx: &egui::Context, dialect: &dyn crate::dbms::Dialect) -> Result<Self, String> {
        let ctx = ctx.clone();
        let editor = NativeEditor::new(parent, move || ctx.request_repaint())?;
        let functions = dialect.highlight_functions();
        let mut words = sqlparser::keywords::ALL_KEYWORDS.iter()
            .filter(|word| !functions.contains(word)).copied().collect::<Vec<_>>();
        words.extend(dialect.highlight_keywords().iter().copied());
        editor.keywords(&words.join(" ").to_ascii_lowercase())?;
        Ok(Self {
            editor, document: String::new(), initialized: false, revision: 0,
            style: None, decorations: None, offsets: Vec::new(), lines: vec![0],
            findings: Vec::new(), completion: None, pending_completion: None,
            completion_allowed: Cell::new(false),
        })
    }

    fn changed(&mut self) -> Result<(), String> {
        self.revision = self.editor.revision()?;
        self.lines = std::iter::once(0).chain(self.document.match_indices('\n').map(|(index, _)| index + 1)).collect();
        self.decorations = None;
        self.findings.clear();
        self.offsets.clear();
        Ok(())
    }

    fn line(&self, byte: usize) -> usize {
        self.lines.partition_point(|start| *start <= byte).saturating_sub(1)
    }

    fn decorate(&mut self, shared: &State) -> Result<(), String> {
        let ready = shared.action_cache.is_some();
        let key = (self.revision, ready);
        if self.decorations == Some(key) { return Ok(()); }
        self.offsets.clear();
        if !shared.syntax.is_empty() || shared.action_cache.as_ref().is_some_and(|cache| !cache.actions.is_empty()) {
            self.offsets.extend(self.document.char_indices().map(|(index, _)| index)
                .chain(std::iter::once(self.document.len())));
        }
        self.findings.clear();
        let mut ranges = Vec::new();
        let mut markers = Vec::new();
        for error in &shared.syntax {
            let range = self.bytes(&error.range)?;
            let line = self.line(range.start);
            let has_fix = shared.action_cache.as_ref().is_some_and(|cache| cache.actions.iter().any(|action|
                self.offsets.get(action.range.start).is_some_and(|byte| self.line(*byte) == line)));
            markers.push((line, !has_fix));
            ranges.push(range.clone());
            let mut message = if error.tentative {
                format!("Tentative finding after syntax recovery: {}", error.message)
            } else { error.message.clone() };
            if !has_fix { message.push_str("\n\nNo automatic fix available."); }
            self.findings.push((range, message));
        }
        if shared.syntax.is_empty() {
            if let Some(cache) = &shared.action_cache {
                for action in &cache.actions {
                    let range = self.bytes(&action.range)?;
                    markers.push((self.line(range.start), false));
                }
            }
        }
        markers.sort_unstable();
        markers.dedup();
        self.editor.decorations(&ranges, &markers)?;
        self.decorations = Some(key);
        Ok(())
    }

    fn bytes(&self, range: &Range<usize>) -> Result<Range<usize>, String> {
        let start = self.offsets.get(range.start).copied();
        let end = self.offsets.get(range.end).copied();
        match (start, end) {
            (Some(start), Some(end)) if start <= end => Ok(start..end),
            _ => Err("SQL assistance returned a range outside the current document.".into()),
        }
    }

    fn actions(&mut self, at: usize, shared: &State) -> Result<(), String> {
        if at > self.document.len() { return Err("SQL action cursor exceeds the current document.".into()); }
        let line = self.line(at);
        let mut actions = Vec::new();
        if let Some(cache) = &shared.action_cache {
            for action in &cache.actions {
                let range = self.bytes(&action.range)?;
                if self.line(range.start) == line { actions.push((action, range)); }
            }
        }
        if actions.is_empty() {
            let message = self.findings.iter().find(|(range, _)| self.line(range.start) == line)
                .map(|(_, message)| message.as_str())
                .unwrap_or(if shared.analysis_worker.is_some() { "Checking SQL..." } else { "No automatic fix available on this line." });
            return self.editor.tooltip(at, message);
        }
        let titles = actions.iter().map(|(action, _)| action.title.clone()).collect::<Vec<_>>();
        if let Some(chosen) = self.editor.popup(&titles)? {
            let (action, range) = &actions[chosen];
            self.editor.replace(range.clone(), &action.replacement)?;
        }
        Ok(())
    }

    fn completion(&mut self, ui: &egui::Ui, input: &EditorInput<'_>, dialect: std::sync::Arc<dyn crate::dbms::Dialect>) -> Result<(), String> {
        if let Some(worker) = &self.completion {
            match worker.receiver.try_recv() {
                Err(TryRecvError::Empty) => return Ok(()),
                result => {
                    let worker = self.completion.take().expect("active SQL completion");
                    let (prefix, items) = result.map_err(|_| "SQL completion worker stopped before returning results.")??;
                    if self.completion_allowed.get() && worker.revision == self.revision && worker.wrap_names == input.wrap_names
                        && self.editor.selection()? == (worker.at..worker.at)
                        && input.schema.is_some_and(|schema|
                            worker.key.matches(input.sql, &[(input.database, input.database, schema)], input.database))
                    {
                        self.editor.completions(prefix, &items)?;
                    }
                }
            }
        }
        if let Some((revision, at)) = self.pending_completion.take() {
            if self.completion_allowed.get() && revision == self.revision {
                if let Some(schema) = input.schema {
                    self.completion = Some(CompletionWorker::start_in(ui.ctx(), dialect, input.sql, schema,
                        input.database, input.wrap_names, revision, at)?);
                }
            }
        }
        Ok(())
    }
}

impl TextEditorBackend for ScintillaBackend {
    fn synchronize(&mut self, sql: &mut String) -> Result<(), String> {
        if !self.initialized {
            self.editor.load(sql)?;
            self.document = sql.clone();
            self.initialized = true;
            self.changed()?;
        } else if self.editor.revision()? != self.revision {
            let current = self.editor.text()?;
            if *sql != self.document && *sql != current {
                return Err("SQL changed both in the native editor and outside it; neither version was overwritten. Switch back only after resolving the conflicting edit.".into());
            }
            if *sql != current { *sql = current.clone(); }
            self.document = current;
            self.changed()?;
        } else if *sql != self.document {
            self.editor.replace(0..self.document.len(), sql)?;
            self.document = sql.clone();
            self.changed()?;
        }
        Ok(())
    }

    fn hide(&self) {
        self.completion_allowed.set(false);
        self.editor.hide();
    }

    fn show(&mut self, ui: &mut egui::Ui, input: EditorInput<'_>, shared: &mut State) -> Result<(), String> {
        self.synchronize(input.sql)?;
        let mut schemas = input.other_schemas.to_vec();
        if let Some(schema) = input.schema { schemas.push((input.database, input.database, schema)); }
        shared.update_analysis(ui.ctx(), input.sql, &schemas, input.database);
        self.decorate(shared)?;
        for event in self.editor.events()? {
            match event {
                Event::Execute => shared.execute_requested = true,
                Event::Complete(at) => {
                    self.completion_allowed.set(true);
                    self.pending_completion = Some((self.revision, at));
                }
                Event::CancelCompletion => {
                    self.completion_allowed.set(false);
                    self.pending_completion = None;
                }
                Event::Actions(at) => self.actions(at, shared)?,
                Event::Hover(at) => {
                    if let Some((_, message)) = self.findings.iter().find(|(range, _)| range.contains(&at)) {
                        self.editor.tooltip(at, message)?;
                    }
                }
            }
        }
        let previous = self.revision;
        self.synchronize(input.sql)?;
        if self.revision != previous {
            shared.update_analysis(ui.ctx(), input.sql, &schemas, input.database);
            self.decorate(shared)?;
        }
        self.completion(ui, &input, shared.dialect())?;
        let dark = ui.visuals().dark_mode;
        let mut font = egui::TextStyle::Monospace.resolve(ui.style());
        font.size *= input.zoom_percent as f32 / 100.0;
        let scale = ui.ctx().pixels_per_point();
        let style = (dark, input.zoom_percent, font.size.to_bits(), scale.to_bits());
        if self.style != Some(style) {
            let color = |c: egui::Color32| { let [r, g, b, _] = c.to_array(); r as u32 | ((g as u32) << 8) | ((b as u32) << 16) };
            let palette = Palette {
                background: color(ui.visuals().extreme_bg_color),
                foreground: color(ui.visuals().text_color()),
                gutter: color(ui.visuals().extreme_bg_color),
                muted: color(ui.visuals().weak_text_color()),
                selection: color(ui.visuals().selection.bg_fill),
                keyword: if dark { 0xc98b56 } else { 0xff0000 },
                string: if dark { 0x789dd6 } else { 0x0000ff },
                comment: if dark { 0x6a996a } else { 0x008000 },
                function: if dark { 0xb0dcdc } else { 0xff00ff },
                error: color(ui.visuals().error_fg_color),
            };
            self.editor.configure(&palette, font.size, scale)?;
            self.style = Some(style);
        }
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), input.height.max(0.0)), egui::Sense::hover());
        let rect = rect.intersect(ui.clip_rect());
        if !rect.is_positive() || super::query_editor_backend::obscured(ui.ctx()) {
            self.hide();
            if rect.is_positive() {
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER,
                    "Native editor hidden while a menu or floating window is open.",
                    egui::TextStyle::Body.resolve(ui.style()), ui.visuals().weak_text_color());
            }
        } else {
            self.editor.layout([(rect.left() * scale).round() as i32, (rect.top() * scale).round() as i32,
                (rect.width() * scale).round() as i32, (rect.height() * scale).round() as i32])?;
        }
        Ok(())
    }
}
