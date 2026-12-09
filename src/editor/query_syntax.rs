use sqlparser::{dialect::MsSqlDialect, keywords::Keyword, parser::{Parser, ParserError}, tokenizer::{Location, Token, TokenWithSpan}};
use std::ops::Range;
#[path = "query_syntax_indexes.rs"]
mod indexes;
#[path = "query_syntax_recovery.rs"]
mod recovery;

#[derive(Debug)]
pub struct Diagnostic {
    pub message: String,
    pub range: Range<usize>,
    pub tentative: bool,
}

pub struct QuickAction {
    pub title: String,
    pub range: Range<usize>,
    pub replacement: String,
}

pub fn actions(sql: &str, error: Option<&Diagnostic>) -> Vec<QuickAction> {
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
        let errors = check_all(sql).len();
        if (errors == 1 && check(&corrected).is_none())
            || (errors > 1 && check_all(&corrected).len() < errors) {
            actions.push(action);
        }
    }
    actions
}

pub fn one_edit(a: &str, b: &str) -> bool {
    let a: Vec<_> = a.chars().collect();
    let b: Vec<_> = b.chars().collect();
    if a.len().abs_diff(b.len()) > 1 || a == b { return false; }
    let (mut i, mut j, mut edits) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] { i += 1; j += 1; continue; }
        edits += 1;
        if edits > 1 { return false; }
        if a.len() >= b.len() { i += 1; }
        if b.len() >= a.len() { j += 1; }
    }
    edits + usize::from(i < a.len() || j < b.len()) == 1
}

pub fn apply(sql: &mut String, action: &QuickAction) {
    let start = sql.char_indices().nth(action.range.start).map_or(sql.len(), |(i, _)| i);
    let end = sql.char_indices().nth(action.range.end).map_or(sql.len(), |(i, _)| i);
    sql.replace_range(start..end, &action.replacement);
}

pub fn diagnostic(sql: &str, message: String, location: Location) -> Diagnostic {
    let mut line = 1;
    let mut column = 1;
    let start = sql.chars().position(|ch| {
        if line == location.line && column == location.column {
            return true;
        }
        if ch == '\n' { line += 1; column = 1; } else { column += 1; }
        false
    }).unwrap_or_else(|| sql.chars().count());
    let length = sql.chars().skip(start)
        .take_while(|ch| ch.is_alphanumeric() || *ch == '_').count().max(1);
    Diagnostic { message, range: start..start + length, tentative: false }
}

pub fn check(sql: &str) -> Option<Diagnostic> {
    check_all(sql).into_iter().next()
}

pub fn check_all(sql: &str) -> Vec<Diagnostic> {
    let (segments, mut diagnostics) = recovery::tokenize(sql);
    for (tokens, tentative, truncated) in segments {
        check_tokens(sql, tokens, tentative, truncated, &mut diagnostics);
    }
    diagnostics.sort_by_key(|error| error.range.start);
    diagnostics
}

fn check_tokens(sql: &str, tokens: Vec<TokenWithSpan>, tentative: bool, truncated: bool, diagnostics: &mut Vec<Diagnostic>) {
    let cutoff = tokens.last().map(|token| diagnostic(sql, String::new(), token.span.start).range.start);
    let dialect = MsSqlDialect {};
    let mut parser = Parser::new(&dialect).with_recursion_limit(50).with_tokens_with_locations(checked_constraint_tokens(tokens));
    let mut recovered = tentative;
    loop {
        while parser.consume_token(&Token::SemiColon) { recovered = tentative; }
        if parser.peek_token().token == Token::EOF { break; }
        let statement_start = diagnostic(sql, String::new(), parser.peek_token().span.start).range.start;
        let mut failure = None;
        let result = parser.try_parse(|parser| {
            let result = check_statement(parser, 0).and_then(|_| {
                if parser.peek_token().token == Token::EOF {
                    Ok(())
                } else if parser.consume_token(&Token::SemiColon) {
                    recovered = tentative;
                    Ok(())
                } else if recovery::starts_statement(&parser.peek_token()) {
                    Ok(())
                } else {
                    parser.expected("end of statement", parser.peek_token())
                }
            });
            if let Err(error) = &result {
                let mut issue = parser_diagnostic(sql, error, parser);
                issue.tentative = recovered;
                failure = Some(issue);
            }
            result
        });
        if result.is_err() {
            // try_parse rewinds to the failed statement so an error that consumed
            // a later statement's first token does not hide that statement.
            let boundary = recovery::recover(&mut parser, sql);
            let valid_prefix = boundary.is_some_and(|(next, _)| {
                let end = diagnostic(sql, String::new(), next).range.start;
                let prefix = sql.chars().skip(statement_start).take(end - statement_start).collect::<String>();
                check_all(&prefix).is_empty()
            });
            if let Some(mut error) = failure {
                if let Some((next, previous)) = boundary {
                    if error.range.start >= diagnostic(sql, String::new(), next).range.start {
                        error.range = diagnostic(sql, String::new(), previous).range;
                        error.message = format!("Incomplete or invalid statement before the next SQL-looking line: {}", error.message);
                    }
                }
                // A missing token at a lexical failure is a consequence of the
                // broken comment/literal, not a second independent problem.
                if !valid_prefix && (!truncated || Some(error.range.start) != cutoff) {
                    diagnostics.push(error);
                }
            }
            recovered = boundary.is_some() || tentative;
        }
    }
}

fn parser_diagnostic(sql: &str, error: &ParserError, parser: &Parser<'_>) -> Diagnostic {
    let message = error.to_string();
    // sqlparser exposes parser locations in diagnostic text, unlike tokenizer errors.
    let location = message.rsplit_once(" at Line: ").and_then(|(_, position)| {
        let (line, column) = position.split_once(", Column: ")?;
        Some(Location::new(line.parse().ok()?, column.parse().ok()?))
    }).unwrap_or_else(|| parser.peek_token().span.start);
    diagnostic(sql, message, location)
}

pub fn checked_constraint_tokens(tokens: Vec<TokenWithSpan>) -> Vec<TokenWithSpan> {
    let significant: Vec<_> = tokens.iter().enumerate()
        .filter(|(_, token)| !matches!(token.token, Token::Whitespace(_)))
        .map(|(index, _)| index).collect();
    let keyword = |position: usize, expected: Keyword| significant.get(position)
        .is_some_and(|index| matches!(&tokens[*index].token, Token::Word(word) if word.keyword == expected && word.quote_style.is_none()));
    let mut omitted = std::collections::HashSet::new();
    for start in 0..significant.len() {
        if !keyword(start, Keyword::ALTER) || !keyword(start + 1, Keyword::TABLE) { continue; }
        let mut cursor = start + 2;
        loop {
            if !significant.get(cursor).is_some_and(|index| matches!(tokens[*index].token, Token::Word(_))) { break; }
            cursor += 1;
            if significant.get(cursor).is_some_and(|index| tokens[*index].token == Token::Period) {
                cursor += 1;
                continue;
            }
            // This validation-only adaptation leaves the actual SQL and source spans
            // unchanged. sqlparser supports ADD constraints but not T-SQL WITH CHECK.
            if keyword(cursor, Keyword::WITH)
                && (keyword(cursor + 1, Keyword::CHECK) || significant.get(cursor + 1)
                    .is_some_and(|index| matches!(&tokens[*index].token, Token::Word(word) if word.quote_style.is_none() && word.value.eq_ignore_ascii_case("NOCHECK"))))
                && keyword(cursor + 2, Keyword::ADD)
            {
                omitted.insert(significant[cursor]);
                omitted.insert(significant[cursor + 1]);
            }
            break;
        }
    }
    tokens.into_iter().enumerate().filter_map(|(index, token)| (!omitted.contains(&index)).then_some(token)).collect()
}

pub fn check_statement(parser: &mut Parser<'_>, depth: usize) -> Result<(), ParserError> {
    if depth >= 50 { return Err(ParserError::ParserError("Statement nesting limit exceeded.".into())); }
    if parser.parse_keyword(Keyword::IF) {
        // sqlparser's IF grammar uses THEN/END IF, not SQL Server's condition + statement.
        parser.parse_expr()?;
        check_statement(parser, depth + 1)?;
        if parser.parse_keyword(Keyword::ELSE) { check_statement(parser, depth + 1)?; }
        return Ok(());
    }
    let dynamic_execute = matches!(parser.peek_token().token,
        Token::Word(ref word) if matches!(word.keyword, Keyword::EXEC | Keyword::EXECUTE))
        && parser.peek_nth_token(1).token == Token::LParen;
    if dynamic_execute {
        // Dynamic SQL is a runtime string expression, not a stored procedure name.
        parser.next_token();
        parser.expect_token(&Token::LParen)?;
        parser.parse_expr()?;
        parser.expect_token(&Token::RParen)?;
        return Ok(());
    }
    if let Some(result) = indexes::create_rowstore(parser) { return result; }
    if let Some(result) = indexes::disable(parser) { return result; }
    let statement = parser.parse_statement()?;
    indexes::constraint_suffix(parser, &statement)
}
