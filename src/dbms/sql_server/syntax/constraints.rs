use sqlparser::{
    keywords::Keyword,
    parser::{Parser, ParserError},
    tokenizer::Token,
};

fn word(token: &Token, expected: &str) -> bool {
    matches!(token, Token::Word(word) if word.quote_style.is_none() && word.value.eq_ignore_ascii_case(expected))
}

pub fn state(parser: &mut Parser<'_>) -> Option<Result<(), ParserError>> {
    if !word(&parser.peek_token().token, "ALTER") || !word(&parser.peek_nth_token(1).token, "TABLE")
    {
        return None;
    }
    let mut at = 2;
    if !matches!(parser.peek_nth_token(at).token, Token::Word(_)) {
        return None;
    }
    at += 1;
    while parser.peek_nth_token(at).token == Token::Period {
        at += 1;
        if !matches!(parser.peek_nth_token(at).token, Token::Word(_)) {
            return None;
        }
        at += 1;
    }
    if word(&parser.peek_nth_token(at).token, "ADD") {
        let mut check_at = at + 1;
        if word(&parser.peek_nth_token(check_at).token, "CONSTRAINT") {
            check_at += 2;
        }
        if word(&parser.peek_nth_token(check_at).token, "DEFAULT") {
            return Some((|| {
                parser.expect_keyword_is(Keyword::ALTER)?;
                parser.expect_keyword_is(Keyword::TABLE)?;
                parser.parse_object_name(false)?;
                parser.expect_keyword_is(Keyword::ADD)?;
                if parser.parse_keyword(Keyword::CONSTRAINT) {
                    parser.parse_identifier()?;
                }
                parser.expect_keyword_is(Keyword::DEFAULT)?;
                parser.parse_expr()?;
                parser.expect_keyword_is(Keyword::FOR)?;
                parser.parse_identifier()?;
                Ok(())
            })());
        }
        if word(&parser.peek_nth_token(check_at).token, "CHECK") {
            return Some((|| {
                parser.expect_keyword_is(Keyword::ALTER)?;
                parser.expect_keyword_is(Keyword::TABLE)?;
                parser.parse_object_name(false)?;
                parser.expect_keyword_is(Keyword::ADD)?;
                if parser.parse_keyword(Keyword::CONSTRAINT) {
                    parser.parse_identifier()?;
                }
                parser.expect_keyword_is(Keyword::CHECK)?;
                if parser.parse_keyword(Keyword::NOT) {
                    parser.expect_keyword_is(Keyword::FOR)?;
                    let token = parser.next_token();
                    if !word(&token.token, "REPLICATION") {
                        return parser.expected("REPLICATION", token);
                    }
                }
                parser.expect_token(&Token::LParen)?;
                parser.parse_expr()?;
                parser.expect_token(&Token::RParen)?;
                Ok(())
            })());
        }
        return None;
    }
    if word(&parser.peek_nth_token(at).token, "WITH") {
        at += 2;
    }
    if !word(&parser.peek_nth_token(at).token, "CHECK")
        && !word(&parser.peek_nth_token(at).token, "NOCHECK")
    {
        return None;
    }
    Some((|| {
        parser.expect_keyword_is(Keyword::ALTER)?;
        parser.expect_keyword_is(Keyword::TABLE)?;
        parser.parse_object_name(false)?;
        if parser.parse_keyword(Keyword::WITH) {
            let token = parser.next_token();
            if !word(&token.token, "CHECK") && !word(&token.token, "NOCHECK") {
                return parser.expected("CHECK or NOCHECK", token);
            }
        }
        let token = parser.next_token();
        if !word(&token.token, "CHECK") && !word(&token.token, "NOCHECK") {
            return parser.expected("CHECK or NOCHECK", token);
        }
        parser.expect_keyword_is(Keyword::CONSTRAINT)?;
        if !parser.parse_keyword(Keyword::ALL) {
            parser.parse_comma_separated(|parser| parser.parse_identifier())?;
        }
        Ok(())
    })())
}
