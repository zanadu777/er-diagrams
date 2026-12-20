use sqlparser::{
    keywords::Keyword,
    parser::{Parser, ParserError},
    tokenizer::Token,
};

pub fn state(parser: &mut Parser<'_>) -> Option<Result<(), ParserError>> {
    if !matches!(parser.peek_token().token, Token::Word(ref word) if word.quote_style.is_none()
        && (word.value.eq_ignore_ascii_case("ENABLE") || word.value.eq_ignore_ascii_case("DISABLE")))
    {
        return None;
    }
    Some((|| {
        parser.next_token();
        parser.expect_keyword_is(Keyword::TRIGGER)?;
        if !parser.parse_keyword(Keyword::ALL) {
            parser.parse_comma_separated(|parser| parser.parse_object_name(false))?;
        }
        parser.expect_keyword_is(Keyword::ON)?;
        if !parser.parse_keyword(Keyword::DATABASE) {
            parser.parse_object_name(false)?;
        }
        Ok(())
    })())
}
