//! T-SQL syntax checking: sqlparser's MsSqlDialect plus SQL Server grammar it
//! lacks (rowstore index options, constraint/trigger state, sequences, ...).

use crate::dbms::syntax::{Diagnostic, diagnostic, parser_diagnostic};
use sqlparser::{
    dialect::MsSqlDialect,
    keywords::Keyword,
    parser::{Parser, ParserError},
    tokenizer::{Token, TokenWithSpan},
};

mod catalog;
mod constraints;
mod indexes;
mod recovery;
mod sequences;
mod synonyms;
mod triggers;

pub fn check_all(sql: &str) -> Vec<Diagnostic> {
    let (segments, mut diagnostics) = recovery::tokenize(sql);
    for (tokens, tentative, truncated) in segments {
        check_tokens(sql, tokens, tentative, truncated, &mut diagnostics);
    }
    diagnostics.sort_by_key(|error| error.range.start);
    diagnostics
}

fn check_tokens(
    sql: &str,
    tokens: Vec<TokenWithSpan>,
    tentative: bool,
    truncated: bool,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let cutoff = tokens
        .last()
        .map(|token| diagnostic(sql, String::new(), token.span.start).range.start);
    let dialect = MsSqlDialect {};
    let tokens = indexes::inline_constraint_options(checked_constraint_tokens(tokens));
    let mut parser = Parser::new(&dialect)
        .with_recursion_limit(50)
        .with_tokens_with_locations(tokens);
    let mut recovered = tentative;
    loop {
        while parser.consume_token(&Token::SemiColon) {
            recovered = tentative;
        }
        if parser.peek_token().token == Token::EOF {
            break;
        }
        let statement_start = diagnostic(sql, String::new(), parser.peek_token().span.start)
            .range
            .start;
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
                let prefix = sql
                    .chars()
                    .skip(statement_start)
                    .take(end - statement_start)
                    .collect::<String>();
                check_all(&prefix).is_empty()
            });
            if let Some(mut error) = failure {
                if let Some((next, previous)) = boundary {
                    if error.range.start >= diagnostic(sql, String::new(), next).range.start {
                        error.range = diagnostic(sql, String::new(), previous).range;
                        error.message = format!(
                            "Incomplete or invalid statement before the next SQL-looking line: {}",
                            error.message
                        );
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

pub fn checked_constraint_tokens(tokens: Vec<TokenWithSpan>) -> Vec<TokenWithSpan> {
    let significant: Vec<_> = tokens
        .iter()
        .enumerate()
        .filter(|(_, token)| !matches!(token.token, Token::Whitespace(_)))
        .map(|(index, _)| index)
        .collect();
    let keyword = |position: usize, expected: Keyword| {
        significant.get(position)
        .is_some_and(|index| matches!(&tokens[*index].token, Token::Word(word) if word.keyword == expected && word.quote_style.is_none()))
    };
    let mut omitted = std::collections::HashSet::new();
    for start in 0..significant.len() {
        if !keyword(start, Keyword::ALTER) || !keyword(start + 1, Keyword::TABLE) {
            continue;
        }
        let mut cursor = start + 2;
        loop {
            if !significant
                .get(cursor)
                .is_some_and(|index| matches!(tokens[*index].token, Token::Word(_)))
            {
                break;
            }
            cursor += 1;
            if significant
                .get(cursor)
                .is_some_and(|index| tokens[*index].token == Token::Period)
            {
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
    tokens
        .into_iter()
        .enumerate()
        .filter_map(|(index, token)| (!omitted.contains(&index)).then_some(token))
        .collect()
}

pub fn check_statement(parser: &mut Parser<'_>, depth: usize) -> Result<(), ParserError> {
    if depth >= 50 {
        return Err(ParserError::ParserError(
            "Statement nesting limit exceeded.".into(),
        ));
    }
    if parser.parse_keyword(Keyword::IF) {
        // sqlparser's IF grammar uses THEN/END IF, not SQL Server's condition + statement.
        parser.parse_expr()?;
        check_statement(parser, depth + 1)?;
        if parser.parse_keyword(Keyword::ELSE) {
            check_statement(parser, depth + 1)?;
        }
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
    if let Some(result) = indexes::create_rowstore(parser) {
        return result;
    }
    if let Some(result) = indexes::disable(parser) {
        return result;
    }
    if let Some(result) = constraints::state(parser) {
        return result;
    }
    if let Some(result) = triggers::state(parser) {
        return result;
    }
    if let Some(result) = sequences::create(parser) {
        return result;
    }
    if let Some(result) = synonyms::create(parser) {
        return result;
    }
    if let Some(result) = catalog::create(parser) {
        return result;
    }
    let statement = parser.parse_statement()?;
    indexes::constraint_suffix(parser, &statement)
}
