use sqlparser::{
    parser::{Parser, ParserError},
    tokenizer::Token,
};

fn word(parser: &mut Parser<'_>, expected: &str) -> bool {
    if matches!(parser.peek_token().token, Token::Word(ref word)
        if word.quote_style.is_none() && word.value.eq_ignore_ascii_case(expected))
    {
        parser.next_token();
        true
    } else {
        false
    }
}

fn expect(parser: &mut Parser<'_>, expected: &str) -> Result<(), ParserError> {
    if word(parser, expected) {
        Ok(())
    } else {
        parser.expected(expected, parser.peek_token())
    }
}

fn integer(parser: &mut Parser<'_>) -> Result<(), ParserError> {
    if !parser.consume_token(&Token::Minus) {
        let _ = parser.consume_token(&Token::Plus);
    }
    match parser.next_token().token {
        Token::Number(value, false) if value.bytes().all(|byte| byte.is_ascii_digit()) => Ok(()),
        _ => parser.expected("integer sequence value", parser.peek_token()),
    }
}

pub fn create(parser: &mut Parser<'_>) -> Option<Result<(), ParserError>> {
    if !matches!(parser.peek_token().token, Token::Word(ref word) if word.quote_style.is_none()
        && word.value.eq_ignore_ascii_case("CREATE"))
        || !matches!(parser.peek_nth_token(1).token, Token::Word(ref word) if word.quote_style.is_none()
            && word.value.eq_ignore_ascii_case("SEQUENCE"))
    {
        return None;
    }
    Some((|| {
        parser.next_token();
        parser.next_token();
        parser.parse_object_name(false)?;
        if word(parser, "AS") {
            parser.parse_data_type()?;
        }
        let mut seen = std::collections::HashSet::new();
        loop {
            let option = if word(parser, "START") {
                expect(parser, "WITH")?;
                integer(parser)?;
                "START"
            } else if word(parser, "INCREMENT") {
                expect(parser, "BY")?;
                integer(parser)?;
                "INCREMENT"
            } else if word(parser, "MINVALUE") {
                integer(parser)?;
                "MINVALUE"
            } else if word(parser, "MAXVALUE") {
                integer(parser)?;
                "MAXVALUE"
            } else if word(parser, "CYCLE") {
                "CYCLE"
            } else if word(parser, "CACHE") {
                if matches!(
                    parser.peek_token().token,
                    Token::Number(..) | Token::Minus | Token::Plus
                ) {
                    integer(parser)?;
                }
                "CACHE"
            } else if word(parser, "NO") {
                if word(parser, "MINVALUE") {
                    "MINVALUE"
                } else if word(parser, "MAXVALUE") {
                    "MAXVALUE"
                } else if word(parser, "CYCLE") {
                    "CYCLE"
                } else {
                    expect(parser, "CACHE")?;
                    "CACHE"
                }
            } else {
                break;
            };
            if !seen.insert(option) {
                return Err(ParserError::ParserError(format!(
                    "Duplicate sequence option {option}."
                )));
            }
        }
        Ok(())
    })())
}
