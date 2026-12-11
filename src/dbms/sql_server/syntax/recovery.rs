use crate::dbms::syntax::{Diagnostic, diagnostic, one_edit};
use sqlparser::{
    dialect::MsSqlDialect,
    tokenizer::{Location, Token, TokenWithSpan, Tokenizer},
};

type Segment = (Vec<TokenWithSpan>, bool, bool);

pub fn tokenize(sql: &str) -> (Vec<Segment>, Vec<Diagnostic>) {
    let mut segments = Vec::new();
    let mut errors = Vec::new();
    let mut offset = 0;
    let mut base = Location::new(1, 1);
    let mut tentative = false;
    loop {
        let remaining = &sql[offset..];
        let mut tokens = Vec::new();
        let result = Tokenizer::new(&MsSqlDialect {}, remaining)
            .tokenize_with_location_into_buf(&mut tokens);
        let start = tokens
            .last()
            .map_or(Location::new(1, 1), |token| token.span.end);
        for token in &mut tokens {
            token.span.start = shifted(token.span.start, base);
            token.span.end = shifted(token.span.end, base);
        }
        let end = match &result {
            Ok(()) => location_after(base, remaining),
            Err(_) => shifted(start, base),
        };
        tokens.push(TokenWithSpan {
            token: Token::EOF,
            span: end.span_to(end),
        });
        segments.push((tokens, tentative, result.is_err()));
        let Err(error) = result else { break };
        let comment = error.message.contains("multi-line comment");
        let mut issue = diagnostic(
            sql,
            error.to_string(),
            if comment {
                shifted(start, base)
            } else {
                shifted(error.location, base)
            },
        );
        issue.tentative = tentative;
        if comment {
            issue.range.end = issue.range.start + 2;
            issue.message = "Unterminated block comment: missing '*/'. Later SQL-looking lines are checked tentatively; the SQL itself is unchanged.".into();
        }
        errors.push(issue);
        let local_start = diagnostic(remaining, String::new(), start).range.start;
        let byte_start = remaining
            .char_indices()
            .nth(local_start)
            .map_or(remaining.len(), |(byte, _)| byte);
        let Some(resume) =
            next_statement_line(&remaining[byte_start..]).map(|resume| byte_start + resume)
        else {
            break;
        };
        base = location_after(base, &remaining[..resume]);
        offset += resume;
        tentative = true;
    }
    (segments, errors)
}

fn shifted(location: Location, base: Location) -> Location {
    Location::new(
        base.line + location.line - 1,
        if location.line == 1 {
            base.column + location.column - 1
        } else {
            location.column
        },
    )
}

fn location_after(mut base: Location, text: &str) -> Location {
    for ch in text.chars() {
        if ch == '\n' {
            base.line += 1;
            base.column = 1;
        } else {
            base.column += 1;
        }
    }
    base
}

pub fn statement_word(word: &str, allow_typo: bool) -> bool {
    let word = word.to_ascii_uppercase();
    [
        "SELECT",
        "INSERT",
        "UPDATE",
        "DELETE",
        "MERGE",
        "WITH",
        "CREATE",
        "ALTER",
        "ENABLE",
        "DISABLE",
        "DROP",
        "EXEC",
        "EXECUTE",
        "DECLARE",
        "SET",
        "IF",
        "BEGIN",
        "COMMIT",
        "ROLLBACK",
        "TRUNCATE",
        "GRANT",
        "REVOKE",
        "DENY",
        "USE",
        "PRINT",
        "RETURN",
        "THROW",
        "RAISERROR",
    ]
    .iter()
    .any(|keyword| word == *keyword || (allow_typo && word.len() >= 4 && one_edit(&word, keyword)))
}

pub fn starts_statement(token: &TokenWithSpan) -> bool {
    matches!(&token.token, Token::Word(word) if word.quote_style.is_none() && statement_word(&word.value, false))
}

pub fn recover(
    parser: &mut sqlparser::parser::Parser<'_>,
    sql: &str,
) -> Option<(Location, Location)> {
    let first = parser.next_token();
    let mut previous = first.span.start;
    loop {
        let next = parser.peek_token();
        if next.token == Token::EOF {
            return None;
        }
        if next.token == Token::SemiColon {
            parser.next_token();
            return None;
        }
        if next.span.start.line > first.span.start.line
            && matches!(&next.token, Token::Word(word) if word.quote_style.is_none() && statement_word(&word.value, true))
            && sql
                .lines()
                .nth((next.span.start.line - 1) as usize)
                .is_some_and(|line| {
                    line.chars()
                        .take((next.span.start.column - 1) as usize)
                        .all(char::is_whitespace)
                })
        {
            return Some((next.span.start, previous));
        }
        previous = parser.next_token().span.start;
    }
}

fn next_statement_line(text: &str) -> Option<usize> {
    let mut lines = text.split_inclusive('\n');
    let mut offset = lines.next()?.len();
    for line in lines {
        let trimmed = line.trim_start_matches([' ', '\t', '\r']);
        let word = trimmed
            .chars()
            .take_while(|ch| ch.is_ascii_alphabetic())
            .collect::<String>()
            .to_ascii_uppercase();
        if statement_word(&word, true) {
            return Some(offset);
        }
        offset += line.len();
    }
    None
}
