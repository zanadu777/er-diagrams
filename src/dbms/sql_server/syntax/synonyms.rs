use sqlparser::{
    parser::{Parser, ParserError},
    tokenizer::Token,
};

fn is_word(token: &Token, expected: &str) -> bool {
    matches!(token, Token::Word(word) if word.quote_style.is_none() && word.value.eq_ignore_ascii_case(expected))
}

/// A synonym target: up to four parts, where inner parts may be empty (`db..object`).
fn target(parser: &mut Parser<'_>) -> Result<(), ParserError> {
    parser.parse_identifier()?;
    let mut parts = 1;
    while parser.consume_token(&Token::Period) {
        parts += 1;
        if parts > 4 {
            return Err(ParserError::ParserError(
                "A synonym target has at most four name parts.".into(),
            ));
        }
        if parser.peek_token().token == Token::Period {
            continue;
        }
        parser.parse_identifier()?;
    }
    Ok(())
}

pub fn create(parser: &mut Parser<'_>) -> Option<Result<(), ParserError>> {
    if !is_word(&parser.peek_token().token, "CREATE")
        || !is_word(&parser.peek_nth_token(1).token, "SYNONYM")
    {
        return None;
    }
    Some((|| {
        parser.next_token();
        parser.next_token();
        let name = parser.parse_object_name(false)?;
        if name.0.len() > 2 {
            return Err(ParserError::ParserError(
                "A synonym name is at most schema.name.".into(),
            ));
        }
        if !is_word(&parser.peek_token().token, "FOR") {
            return parser.expected("FOR", parser.peek_token());
        }
        parser.next_token();
        target(parser)
    })())
}
