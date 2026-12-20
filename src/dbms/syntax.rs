//! Dialect-neutral syntax-check plumbing shared by the per-database checkers.

use sqlparser::{
    parser::{Parser, ParserError},
    tokenizer::{Location, Token, Tokenizer},
};
use std::ops::Range;

#[derive(Debug)]
pub struct Diagnostic {
    pub message: String,
    pub range: Range<usize>,
    pub tentative: bool,
}

/// Statement-by-statement check with a stock sqlparser dialect; a failed
/// statement is skipped up to its terminating semicolon so later statements
/// are still checked.
pub fn check_statements(dialect: &dyn sqlparser::dialect::Dialect, sql: &str) -> Vec<Diagnostic> {
    let tokens = match Tokenizer::new(dialect, sql).tokenize_with_location() {
        Ok(tokens) => tokens,
        Err(error) => return vec![diagnostic(sql, error.message, error.location)],
    };
    let mut parser = Parser::new(dialect)
        .with_recursion_limit(50)
        .with_tokens_with_locations(tokens);
    let mut diagnostics = Vec::new();
    loop {
        while parser.consume_token(&Token::SemiColon) {}
        if parser.peek_token().token == Token::EOF {
            break;
        }
        let result = parser
            .parse_statement()
            .and_then(|_| match parser.peek_token().token {
                Token::EOF | Token::SemiColon => Ok(()),
                _ => parser.expected("end of statement", parser.peek_token()),
            });
        if let Err(error) = result {
            diagnostics.push(parser_diagnostic(sql, &error, &parser));
            loop {
                match parser.next_token().token {
                    Token::EOF => return diagnostics,
                    Token::SemiColon => break,
                    _ => {}
                }
            }
        }
    }
    diagnostics
}

pub fn diagnostic(sql: &str, message: String, location: Location) -> Diagnostic {
    let mut line = 1;
    let mut column = 1;
    let start = sql
        .chars()
        .position(|ch| {
            if line == location.line && column == location.column {
                return true;
            }
            if ch == '\n' {
                line += 1;
                column = 1;
            } else {
                column += 1;
            }
            false
        })
        .unwrap_or_else(|| sql.chars().count());
    let length = sql
        .chars()
        .skip(start)
        .take_while(|ch| ch.is_alphanumeric() || *ch == '_')
        .count()
        .max(1);
    Diagnostic {
        message,
        range: start..(start + length).min(sql.chars().count()),
        tentative: false,
    }
}

pub fn parser_diagnostic(sql: &str, error: &ParserError, parser: &Parser<'_>) -> Diagnostic {
    let message = error.to_string();
    // sqlparser exposes parser locations in diagnostic text, unlike tokenizer errors.
    let location = message
        .rsplit_once(" at Line: ")
        .and_then(|(_, position)| {
            let (line, column) = position.split_once(", Column: ")?;
            Some(Location::new(line.parse().ok()?, column.parse().ok()?))
        })
        .unwrap_or_else(|| parser.peek_token().span.start);
    diagnostic(sql, message, location)
}

/// True when `a` and `b` differ by exactly one insertion, deletion or substitution.
pub fn one_edit(a: &str, b: &str) -> bool {
    let a: Vec<_> = a.chars().collect();
    let b: Vec<_> = b.chars().collect();
    if a.len().abs_diff(b.len()) > 1 || a == b {
        return false;
    }
    let (mut i, mut j, mut edits) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            i += 1;
            j += 1;
            continue;
        }
        edits += 1;
        if edits > 1 {
            return false;
        }
        if a.len() >= b.len() {
            i += 1;
        }
        if b.len() >= a.len() {
            j += 1;
        }
    }
    edits + usize::from(i < a.len() || j < b.len()) == 1
}
