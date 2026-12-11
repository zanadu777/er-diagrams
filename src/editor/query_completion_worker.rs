use crate::diagram::models::Schema;
use eframe::egui;
use std::sync::mpsc;
use super::query_action_cache::QueryActionCache;

pub struct CompletionWorker {
    pub revision: u64,
    pub at: usize,
    pub wrap_names: bool,
    pub key: QueryActionCache,
    pub receiver: mpsc::Receiver<Result<(usize, Vec<String>), String>>,
}

pub fn query_at(text: &str, at: usize) -> Result<egui::CompletionQuery<'_>, String> {
    let before = text.get(..at).ok_or("SQL completion cursor is not on a UTF-8 document boundary.")?;
    let start = before.char_indices().rev()
        .take_while(|(_, ch)| !super::query_completion::boundary(*ch))
        .last().map_or(at, |(index, _)| index);
    let chars = before[..start].chars().count();
    Ok(egui::CompletionQuery {
        text,
        word: &text[start..at],
        word_range: egui::text::CharIndex(chars)..egui::text::CharIndex(chars + text[start..at].chars().count()),
    })
}

impl CompletionWorker {
    #[allow(clippy::too_many_arguments)]
    pub fn start_in(ctx: &egui::Context, dialect: std::sync::Arc<dyn crate::dbms::Dialect>, sql: &str, schema: &Schema,
        database: &str, wrap_names: bool, revision: u64, at: usize) -> Result<Self, String> {
        let key = QueryActionCache::new(sql, &[(database, database, schema)], database, Vec::new());
        let sql = sql.to_owned();
        let schema = super::query_analysis_worker::schema_names(schema);
        let database = database.to_owned();
        let ctx = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::Builder::new().name("sql-completion".into()).spawn(move || {
            let result = query_at(&sql, at).map(|query| {
                let bytes = query.word.len();
                let items = super::query_completion::suggestions_in(&*dialect, &query, &schema, &database, wrap_names)
                    .into_iter().map(|item| item.insert).collect();
                (bytes, items)
            });
            let _ = sender.send(result);
            ctx.request_repaint();
        }).map_err(|error| format!("Could not start SQL completion: {error}"))?;
        Ok(Self { revision, at, wrap_names, key, receiver })
    }
}
