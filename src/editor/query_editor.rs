use eframe::egui::{self, Color32, FontId, Pos2, Sense, Vec2, text::LayoutJob};
use std::sync::LazyLock;
use syntect::{
    easy::HighlightLines, highlighting::ThemeSet, parsing::SyntaxSet, util::LinesWithEndings,
};

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_newlines);
static THEMES: LazyLock<ThemeSet> = LazyLock::new(ThemeSet::load_defaults);

#[derive(Default)]
pub(super) struct State {
    text: String,
    dark: bool,
    font: Option<FontId>,
    job: Option<LayoutJob>,
    error: Option<String>,
}

fn highlight(text: &str, font: &FontId, dark: bool) -> Result<LayoutJob, String> {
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

pub(super) fn show(ui: &mut egui::Ui, id: u64, sql: &mut String, state: &mut State, height: f32) {
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let line_height = ui.text_style_height(&egui::TextStyle::Monospace);
    let digits = (sql.bytes().filter(|c| *c == b'\n').count() + 1)
        .to_string()
        .len()
        .max(2);
    let gutter_width = ui.fonts_mut(|f| f.glyph_width(&font, '0')) * digits as f32 + 14.0;
    let width = ui.available_width();
    let dark = ui.visuals().dark_mode;
    let font_for_layout = font.clone();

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
                                            match highlight(text, &font_for_layout, dark) {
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
                                let output = egui::TextEdit::multiline(sql)
                                    .id_salt(("sql_text", id))
                                    .code_editor()
                                    .frame(egui::Frame::NONE)
                                    .margin(egui::Margin::symmetric(4, 4))
                                    .desired_width(f32::INFINITY)
                                    .min_size(Vec2::new(
                                        (width - gutter_width - 8.0).max(0.0),
                                        height - 2.0,
                                    ))
                                    .layouter(&mut layouter)
                                    .show(ui);
                                output
                            })
                            .inner;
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_highlighting_preserves_text_and_colors_tokens() {
        let text = "SELECT [Name], 'hello'\n-- comment\nFROM [Person]";
        for dark in [false, true] {
            let job = highlight(text, &FontId::monospace(14.0), dark).unwrap();
            assert_eq!(job.text, text);
            let color = |word: &str| {
                let offset = text.find(word).unwrap();
                job.sections
                    .iter()
                    .find(|s| s.byte_range.start.0 <= offset && offset < s.byte_range.end.0)
                    .unwrap()
                    .format
                    .color
            };
            assert_ne!(color("SELECT"), color("hello"));
            assert_ne!(color("SELECT"), color("--"));
        }
    }

    fn text_position(shapes: &[egui::epaint::ClippedShape], text: &str) -> Option<Pos2> {
        fn find(shape: &egui::Shape, text: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == text => Some(t.pos),
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, text)),
                _ => None,
            }
        }
        shapes.iter().find_map(|s| find(&s.shape, text))
    }

    #[test]
    fn editor_shows_line_numbers_and_accepts_input() {
        let ctx = egui::Context::default();
        let mut sql = "SELECT 1\nFROM table_name\n".to_owned();
        let mut state = State::default();
        let frame = |sql: &mut String, state: &mut State, events| {
            crate::editor::test_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        Pos2::ZERO,
                        Vec2::new(700.0, 500.0),
                    )),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| show(ui, 1, sql, state, 200.0));
                },
            )
        };
        let output = frame(&mut sql, &mut state, vec![]);
        let one = text_position(&output.shapes, "1").unwrap();
        let two = text_position(&output.shapes, "2").unwrap();
        let three = text_position(&output.shapes, "3").unwrap();
        assert!(one.y < two.y && two.y < three.y);
        let sql_pos = text_position(&output.shapes, &sql).unwrap();
        assert!((sql_pos.y - one.y).abs() < 2.0);
        let pos = sql_pos + Vec2::new(3.0, 3.0);
        let pointer = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(
            &mut sql,
            &mut state,
            vec![egui::Event::PointerMoved(pos), pointer(true)],
        );
        let _ = frame(&mut sql, &mut state, vec![pointer(false)]);
        let _ = frame(&mut sql, &mut state, vec![egui::Event::Text("X".into())]);
        assert!(sql.contains("XSELECT"), "{sql}");
        assert!(state.error.is_none());
    }

    #[test]
    fn gutter_scrolls_with_sql_lines() {
        let ctx = egui::Context::default();
        let mut sql = (1..=100)
            .map(|i| format!("SELECT {i};\n"))
            .collect::<String>();
        let mut state = State::default();
        let frame = |sql: &mut String, state: &mut State, events| {
            crate::editor::test_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        Pos2::ZERO,
                        Vec2::new(700.0, 500.0),
                    )),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| show(ui, 1, sql, state, 150.0));
                },
            )
        };
        let before = frame(&mut sql, &mut state, vec![]);
        let sql_y = text_position(&before.shapes, &sql).unwrap().y;
        let scroll = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, -180.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(
            &mut sql,
            &mut state,
            vec![egui::Event::PointerMoved(Pos2::new(100.0, 70.0)), scroll],
        );
        let after = frame(&mut sql, &mut state, vec![]);
        let after_y = text_position(&after.shapes, &sql).unwrap().y;
        assert!(after_y < sql_y, "SQL did not scroll");
        let number = (2..=100)
            .find_map(|i| text_position(&after.shapes, &i.to_string()).map(|pos| (i, pos)))
            .unwrap();
        let expected = after_y
            + (number.0 - 1) as f32 * ctx.fonts_mut(|f| f.row_height(state.font.as_ref().unwrap()));
        assert!(
            (number.1.y - expected).abs() < 3.0,
            "line number and SQL are misaligned"
        );
    }
}
