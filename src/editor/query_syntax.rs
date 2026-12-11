pub use crate::dbms::syntax::{Diagnostic, one_edit};
use std::ops::Range;

pub struct QuickAction {
    pub title: String,
    pub range: Range<usize>,
    pub replacement: String,
}

pub fn actions_in(dialect: &dyn crate::dbms::Dialect, sql: &str, error: Option<&Diagnostic>) -> Vec<QuickAction> {
    if error.is_some_and(|error| error.tentative) { return Vec::new(); }
    let Some(error) = error else {
        let start = sql.chars().take_while(|ch| ch.is_whitespace()).count();
        let word: String = sql.chars().skip(start).take_while(|ch| ch.is_ascii_alphabetic()).collect();
        if ["SELECT", "UPDATE", "INSERT", "DELETE", "WITH"].contains(&word.to_uppercase().as_str())
            && word != word.to_uppercase()
        {
            return vec![QuickAction {
                title: format!("Use uppercase keyword '{}'", word.to_uppercase()),
                range: start..start + word.chars().count(),
                replacement: word.to_uppercase(),
            }];
        }
        return Vec::new();
    };
    let word: String = sql.chars().skip(error.range.start)
        .take(error.range.len()).collect();
    let mut actions = Vec::new();
    for keyword in ["SELECT", "FROM", "WHERE", "JOIN", "ORDER", "GROUP", "INSERT", "UPDATE", "DELETE", "VALUES", "HAVING", "INTO", "SET"] {
        if !one_edit(&word.to_uppercase(), keyword) { continue; }
        let action = QuickAction {
            title: format!("Replace '{word}' with '{keyword}'"),
            range: error.range.clone(),
            replacement: keyword.into(),
        };
        let mut corrected = sql.to_owned();
        apply(&mut corrected, &action);
        let errors = check_all_in(dialect, sql).len();
        let remaining = check_all_in(dialect, &corrected).len();
        if (errors == 1 && remaining == 0) || (errors > 1 && remaining < errors) {
            actions.push(action);
        }
    }
    actions
}

pub fn apply(sql: &mut String, action: &QuickAction) {
    let start = sql.char_indices().nth(action.range.start).map_or(sql.len(), |(i, _)| i);
    let end = sql.char_indices().nth(action.range.end).map_or(sql.len(), |(i, _)| i);
    sql.replace_range(start..end, &action.replacement);
}

pub fn check_all_in(dialect: &dyn crate::dbms::Dialect, sql: &str) -> Vec<Diagnostic> {
    dialect.check_syntax(sql)
}
