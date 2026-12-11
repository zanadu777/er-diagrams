use eframe::egui::{self, Color32, FontId, Pos2, Sense, Vec2, text::LayoutJob};
use std::sync::LazyLock;
use syntect::{
    easy::HighlightLines, highlighting::ThemeSet, parsing::SyntaxSet, util::LinesWithEndings,
};

pub static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_newlines);
pub static THEMES: LazyLock<ThemeSet> = LazyLock::new(ThemeSet::load_defaults);

#[derive(Default)]
pub struct State {
    pub backend_choice: super::query_editor_backend::BackendChoice,
    pub backend: Option<Box<dyn super::query_editor_backend::TextEditorBackend>>,
    pub execute_requested: bool,
    pub text: String,
    pub dark: bool,
    pub font: Option<FontId>,
    pub job: Option<LayoutJob>,
    pub error: Option<String>,
    pub syntax_text: String,
    pub syntax: Vec<super::query_syntax::Diagnostic>,
    pub action_cache: Option<super::query_action_cache::QueryActionCache>,
    pub analysis_worker: Option<super::query_analysis_worker::AnalysisWorker>,
    pub analysis_error: Option<String>,
    pub reference_text: String,
    pub referenced_databases: Vec<String>,
    /// Dialect of the tab's database; `None` falls back to the default DBMS.
    pub dialect: Option<std::sync::Arc<dyn crate::dbms::Dialect>>,
}

impl State {
    pub fn dialect(&self) -> std::sync::Arc<dyn crate::dbms::Dialect> {
        self.dialect.clone().unwrap_or_else(|| crate::dbms::Registry::builtin().shared(crate::diagram::models::Dbms::default()).clone())
    }

    pub fn update_analysis(&mut self, ctx: &egui::Context, sql: &str, schemas: &[(&str, &str, &crate::diagram::models::Schema)], database: &str) {
        use std::sync::mpsc::TryRecvError;
        if self.action_cache.as_ref().is_some_and(|cache| cache.matches(sql, schemas, database)) {
            return;
        }
        self.syntax.clear();
        self.action_cache = None;
        self.analysis_error = None;
        if let Some(worker) = &self.analysis_worker {
            match worker.receiver.try_recv() {
                Err(TryRecvError::Empty) => return,
                result => {
                    let mut worker = self.analysis_worker.take().expect("active SQL analysis");
                    if worker.key.matches(sql, schemas, database) {
                        match result {
                            Ok((syntax, actions)) => {
                                self.syntax = syntax;
                                worker.key.actions = actions;
                            }
                            Err(_) => self.analysis_error = Some("SQL analysis worker stopped before returning results.".into()),
                        }
                        self.syntax_text = sql.to_owned();
                        self.action_cache = Some(worker.key);
                        return;
                    }
                }
            }
        }
        match super::query_analysis_worker::AnalysisWorker::start(ctx, self.dialect(), sql, schemas, database) {
            Ok(worker) => self.analysis_worker = Some(worker),
            Err(error) => {
                self.analysis_error = Some(error);
                self.action_cache = Some(super::query_action_cache::QueryActionCache::new(sql, schemas, database, Vec::new()));
            }
        }
    }

    pub fn update_references(&mut self, sql: &str) -> bool {
        if self.reference_text == sql { return false; }
        self.referenced_databases = super::query_completion::referenced_databases(sql);
        self.reference_text = sql.to_owned();
        true
    }

    pub fn update_actions(&mut self, sql: &str, schemas: &[(&str, &str, &crate::diagram::models::Schema)], database: &str) -> bool {
        if self.action_cache.as_ref().is_some_and(|cache| cache.matches(sql, schemas, database)) {
            return false;
        }
        self.syntax_status(sql);
        let dialect = self.dialect();
        let mut actions = if self.syntax.is_empty() {
            super::query_syntax::actions_in(&*dialect, sql, None)
        } else {
            self.syntax.iter().flat_map(|error| super::query_syntax::actions_in(&*dialect, sql, Some(error))).collect()
        };
        if self.syntax.is_empty() && !schemas.is_empty() {
            actions.extend(super::query_completion::casing_actions_in(&*dialect, sql, schemas, database));
        }
        self.action_cache = Some(super::query_action_cache::QueryActionCache::new(sql, schemas, database, actions));
        true
    }

    pub fn syntax_status(&mut self, sql: &str) -> Option<&str> {
        if self.syntax_text != sql {
            self.syntax = super::query_syntax::check_all_in(&*self.dialect(), sql);
            self.syntax_text = sql.to_owned();
        }
        self.syntax.first().map(|error| error.message.as_str())
    }
}

pub fn highlight(text: &str, font: &FontId, dark: bool, dialect: &dyn crate::dbms::Dialect) -> Result<LayoutJob, String> {
    if !dark {
        return Ok(highlight_ssms(text, font, dialect));
    }
    let syntax = SYNTAXES
        .find_syntax_by_extension("sql")
        .ok_or("Syntect's SQL syntax definition is unavailable.")?;
    let theme_name = if dark {
        "base16-ocean.dark"
    } else {
        "InspiredGitHub"
    };
    let theme = THEMES
        .themes
        .get(theme_name)
        .ok_or("SQL editor color theme is unavailable.")?;
    let mut highlighter = HighlightLines::new(syntax, theme);
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    job.keep_trailing_whitespace = true;
    for line in LinesWithEndings::from(text) {
        for (style, part) in highlighter
            .highlight_line(line, &SYNTAXES)
            .map_err(|e| e.to_string())?
        {
            let color = style.foreground;
            job.append(
                part,
                0.0,
                egui::TextFormat {
                    font_id: font.clone(),
                    color: Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a),
                    ..Default::default()
                },
            );
        }
    }
    Ok(job)
}

pub fn highlight_ssms(text: &str, font: &FontId, dialect: &dyn crate::dbms::Dialect) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    job.keep_trailing_whitespace = true;
    let mut offset = 0;
    while offset < text.len() {
        let start = offset;
        let rest = &text[offset..];
        let first = rest.chars().next().expect("remaining text");
        let color;
        if rest.starts_with("--") {
            offset += rest.find('\n').unwrap_or(rest.len());
            color = Color32::from_rgb(0, 128, 0);
        } else if rest.starts_with("/*") {
            offset += 2;
            let mut depth = 1;
            while offset < text.len() && depth > 0 {
                if text[offset..].starts_with("/*") { depth += 1; offset += 2; }
                else if text[offset..].starts_with("*/") { depth -= 1; offset += 2; }
                else { offset += text[offset..].chars().next().unwrap().len_utf8(); }
            }
            color = Color32::from_rgb(0, 128, 0);
        } else if first == '\'' || rest.starts_with("N'") || rest.starts_with("n'") {
            if first != '\'' { offset += 1; }
            offset = quoted_end(text, offset, '\'');
            color = Color32::from_rgb(255, 0, 0);
        } else if first == '[' || first == '"' {
            offset = quoted_end(text, offset, if first == '[' { ']' } else { '"' });
            color = Color32::BLACK;
        } else if first.is_alphabetic() || matches!(first, '_' | '@' | '#') {
            offset += first.len_utf8();
            while offset < text.len() {
                let ch = text[offset..].chars().next().unwrap();
                if !ch.is_alphanumeric() && !matches!(ch, '_' | '@' | '#' | '$') { break; }
                offset += ch.len_utf8();
            }
            let word = text[start..offset].to_ascii_uppercase();
            color = if matches!(word.as_str(), "NULL" | "NOT" | "AND" | "OR" | "LIKE" | "IN" | "IS" | "BETWEEN" | "EXISTS" | "ALL" | "ANY" | "SOME") {
                Color32::from_rgb(128, 128, 128)
            } else if dialect.highlight_functions().contains(&word.as_str()) {
                Color32::from_rgb(255, 0, 255)
            } else if sqlparser::keywords::ALL_KEYWORDS.contains(&word.as_str())
                || dialect.highlight_keywords().contains(&word.as_str())
            {
                Color32::BLUE
            } else {
                Color32::BLACK
            };
        } else {
            offset += first.len_utf8();
            color = if first.is_ascii_punctuation() {
                Color32::from_rgb(128, 128, 128)
            } else {
                Color32::BLACK
            };
        }
        job.append(&text[start..offset], 0.0, egui::TextFormat {
            font_id: font.clone(), color, ..Default::default()
        });
    }
    job
}

pub fn quoted_end(text: &str, start: usize, closing: char) -> usize {
    let mut offset = start + text[start..].chars().next().unwrap().len_utf8();
    while offset < text.len() {
        let ch = text[offset..].chars().next().unwrap();
        offset += ch.len_utf8();
        if ch == closing {
            if text[offset..].starts_with(closing) {
                offset += closing.len_utf8();
            } else {
                break;
            }
        }
    }
    offset
}

pub fn show(
    ui: &mut egui::Ui,
    id: u64,
    sql: &mut String,
    state: &mut State,
    height: f32,
    schema: Option<&crate::diagram::models::Schema>,
    database: &str,
    other_schemas: &[(&str, &str, &crate::diagram::models::Schema)],
    wrap_names: bool,
    zoom_percent: u32,
) {
    super::query_editor_backend::show(ui, super::query_editor_backend::EditorInput {
        id, sql, height, schema, database, other_schemas, wrap_names, zoom_percent,
    }, state);
}

pub fn show_legacy(
    ui: &mut egui::Ui,
    id: u64,
    sql: &mut String,
    state: &mut State,
    height: f32,
    schema: Option<&crate::diagram::models::Schema>,
    database: &str,
    other_schemas: &[(&str, &str, &crate::diagram::models::Schema)],
    wrap_names: bool,
    zoom_percent: u32,
) {
    let mut font = egui::TextStyle::Monospace.resolve(ui.style());
    font.size *= zoom_percent as f32 / 100.0;
    let line_height = ui.fonts_mut(|f| f.row_height(&font));
    let digits = (sql.bytes().filter(|c| *c == b'\n').count() + 1)
        .to_string()
        .len()
        .max(2);
    let gutter_width = ui.fonts_mut(|f| f.glyph_width(&font, '0')) * digits as f32 + 38.0;
    let width = ui.available_width();
    let dark = ui.visuals().dark_mode;
    let font_for_layout = font.clone();
    let dialect = state.dialect();
    let mut schemas = other_schemas.to_vec();
    if let Some(schema) = schema { schemas.push((database, database, schema)); }
    state.update_analysis(ui.ctx(), sql, &schemas, database);

    egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("sql_vertical", id))
                .max_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let (gutter, _) =
                            ui.allocate_exact_size(Vec2::new(gutter_width, height), Sense::hover());
                        let output = egui::ScrollArea::horizontal()
                            .id_salt(("sql_horizontal", id))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let mut layouter =
                                    |ui: &egui::Ui, text: &dyn egui::TextBuffer, _width: f32| {
                                        let text = text.as_str();
                                        if state.job.is_none()
                                            || state.text != text
                                            || state.dark != dark
                                            || state.font.as_ref() != Some(&font_for_layout)
                                        {
                                            match highlight(text, &font_for_layout, dark, &*dialect) {
                                                Ok(job) => {
                                                    state.job = Some(job);
                                                    state.error = None;
                                                }
                                                Err(error) => {
                                                    state.job = Some(LayoutJob::simple(
                                                        text.to_owned(),
                                                        font_for_layout.clone(),
                                                        ui.visuals().text_color(),
                                                        f32::INFINITY,
                                                    ));
                                                    state.error = Some(format!(
                                                        "SQL highlighting unavailable: {error}"
                                                    ));
                                                }
                                            }
                                            state.text = text.to_owned();
                                            state.dark = dark;
                                            state.font = Some(font_for_layout.clone());
                                        }
                                        ui.fonts_mut(|f| {
                                            f.layout_job(state.job.as_ref().unwrap().clone())
                                        })
                                    };
                                let text_edit = egui::TextEdit::multiline(sql)
                                    .code_editor()
                                    .font(font.clone())
                                    .frame(egui::Frame::NONE)
                                    .margin(egui::Margin::symmetric(4, 4))
                                    .desired_width((width - gutter_width - 8.0).max(0.0))
                                    .min_size(Vec2::new(
                                        (width - gutter_width - 8.0).max(0.0),
                                        (height - 2.0).max(0.0),
                                    ))
                                    .layouter(&mut layouter);
                                let output = egui::CompletionPopup::new(ui.make_persistent_id(("sql_text", id)))
                                    .word_boundary(super::query_completion::boundary)
                                    .show(ui, text_edit, |query| {
                                        schema.map_or_else(Vec::new, |schema| {
                                            super::query_completion::suggestions_in(&*dialect, query, schema, database, wrap_names)
                                        })
                                    })
                                    .text_edit;
                                state.update_analysis(ui.ctx(), sql, &schemas, database);
                                for error in &state.syntax {
                                    let start = output.galley.pos_from_cursor(egui::text::CCursor::new(error.range.start));
                                    let end = output.galley.pos_from_cursor(egui::text::CCursor::new(error.range.end));
                                    let left = output.galley_pos.x + start.left();
                                    let right = (output.galley_pos.x + end.left()).max(left + 8.0);
                                    let y = output.galley_pos.y + start.bottom() - 1.0;
                                    let points = (0..=((right - left) / 2.0).ceil() as usize)
                                        .map(|i| Pos2::new((left + i as f32 * 2.0).min(right), y + if i % 2 == 0 { 0.0 } else { 2.0 }))
                                        .collect();
                                    ui.painter().add(egui::Shape::line(points, egui::Stroke::new(1.0, ui.visuals().error_fg_color)));
                                    let rect = egui::Rect::from_min_max(
                                        Pos2::new(left, output.galley_pos.y + start.top()),
                                        Pos2::new(right, y + 3.0),
                                    );
                                    ui.interact(rect, ui.scope_id().with(("sql_syntax_error", error.range.start)), Sense::hover())
                                        .on_hover_text(if error.tentative {
                                            format!("Tentative finding after syntax recovery: {}", error.message)
                                        } else { error.message.clone() });
                                }
                                output
                            })
                            .inner;
                        let actions = state.action_cache.as_ref().map_or(&[][..], |cache| cache.actions.as_slice());
                        let markers: Vec<_> = if state.syntax.is_empty() {
                            actions.iter().map(|action| (action.range.start, None)).collect()
                        } else {
                            state.syntax.iter().map(|error| (error.range.start, Some(error))).collect()
                        };
                        let mut marked_rows = std::collections::HashSet::new();
                        let mut chosen = None;
                        for (index, error) in markers {
                            let cursor = output.galley.pos_from_cursor(egui::text::CCursor::new(index));
                            let y = output.galley_pos.y + cursor.top();
                            if !marked_rows.insert(y.to_bits()) { continue; }
                            let rect = egui::Rect::from_min_size(
                                Pos2::new(gutter.left() + 2.0, y), Vec2::new(20.0, line_height),
                            );
                            if rect.intersects(ui.clip_rect()) {
                                let response = ui.interact(rect, ui.scope_id().with(("sql_lightbulb", id, index)), Sense::click());
                                let color = if error.is_some() { Color32::from_rgb(220, 55, 55) }
                                    else { Color32::from_rgb(205, 139, 30) };
                                let center = rect.center();
                                let painter = ui.painter();
                                let visuals = ui.style().interact(&response);
                                painter.rect(
                                    rect.expand2(Vec2::new(1.0, 2.0)), 5,
                                    visuals.bg_fill, visuals.bg_stroke, egui::StrokeKind::Inside,
                                );
                                let glass = center - Vec2::new(0.0, 3.0);
                                painter.circle_filled(glass, 5.0, color.gamma_multiply(0.10));
                                painter.circle_stroke(glass, 5.0, egui::Stroke::new(1.0, color));
                                painter.add(egui::Shape::line(
                                    vec![
                                        glass + Vec2::new(-2.0, 0.0),
                                        glass + Vec2::new(-0.8, 2.0),
                                        glass + Vec2::new(0.8, 2.0),
                                        glass + Vec2::new(2.0, 0.0),
                                    ],
                                    egui::Stroke::new(0.8, color),
                                ));
                                painter.line_segment(
                                    [glass + Vec2::new(0.0, 2.0), center + Vec2::new(0.0, 3.0)],
                                    egui::Stroke::new(0.8, color),
                                );
                                let base = ui.visuals().text_color();
                                for (y, half_width) in [(2.5, 2.5), (4.5, 2.5), (6.5, 1.5)] {
                                    painter.line_segment(
                                        [center + Vec2::new(-half_width, y), center + Vec2::new(half_width, y)],
                                        egui::Stroke::new(1.0, base),
                                    );
                                }
                                egui::Popup::menu(&response).show(|ui| {
                                    if let Some(error) = error {
                                        if error.tentative {
                                            ui.label("Tentative finding after syntax recovery");
                                        }
                                        ui.label(&error.message);
                                        ui.separator();
                                    }
                                    let local_actions = actions.iter().enumerate().filter(|(_, action)|
                                        error.map_or(action.range.start == index, |error| action.range == error.range)).collect::<Vec<_>>();
                                    if local_actions.is_empty() { ui.label("No automatic fix available."); }
                                    for (index, action) in local_actions {
                                        if ui.button(&action.title).clicked() {
                                            chosen = Some(index);
                                            ui.close();
                                        }
                                    }
                                });
                                response.on_hover_text(if error.is_some_and(|error| error.tentative) {
                                    "Tentative syntax finding: show details"
                                } else if error.is_some() { "Syntax error: show fixes" } else { "Suggestion: show actions" });
                            }
                        }
                        if let Some(index) = chosen {
                            super::query_syntax::apply(sql, &actions[index]);
                            state.update_analysis(ui.ctx(), sql, &schemas, database);
                            output.response.request_focus();
                            ui.ctx().request_repaint();
                        }
                        let gutter_painter = ui.painter();
                        let mut line = 1;
                        let mut at_start = true;
                        for row in &output.galley.rows {
                            let y = output.galley_pos.y + row.pos.y;
                            if at_start
                                && y + line_height >= gutter_painter.clip_rect().top()
                                && y <= gutter_painter.clip_rect().bottom()
                            {
                                gutter_painter.text(
                                    Pos2::new(gutter.right() - 6.0, y),
                                    egui::Align2::RIGHT_TOP,
                                    line.to_string(),
                                    font.clone(),
                                    ui.visuals().weak_text_color(),
                                );
                            }
                            at_start = row.ends_with_newline;
                            if at_start {
                                line += 1;
                            }
                        }
                        if output.galley.rows.is_empty() {
                            gutter_painter.text(
                                Pos2::new(gutter.right() - 6.0, output.galley_pos.y),
                                egui::Align2::RIGHT_TOP,
                                "1",
                                font.clone(),
                                ui.visuals().weak_text_color(),
                            );
                        }
                        ui.painter().line_segment(
                            [
                                gutter.right_top(),
                                Pos2::new(gutter.right(), ui.min_rect().bottom()),
                            ],
                            ui.visuals().widgets.noninteractive.bg_stroke,
                        );
                    });
                });
        });
    if let Some(error) = &state.error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
    if let Some(error) = &state.analysis_error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
}
