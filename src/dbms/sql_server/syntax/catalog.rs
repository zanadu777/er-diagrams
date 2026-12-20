use sqlparser::{
    parser::{Parser, ParserError},
    tokenizer::Token,
};

fn peek(parser: &Parser<'_>, n: usize, expected: &str) -> bool {
    matches!(parser.peek_nth_token(n).token, Token::Word(ref word)
        if word.quote_style.is_none() && word.value.eq_ignore_ascii_case(expected))
}

fn word(parser: &mut Parser<'_>, expected: &str) -> bool {
    if peek(parser, 0, expected) {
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

fn name(parser: &mut Parser<'_>, parts: usize, label: &str) -> Result<(), ParserError> {
    if parser.parse_object_name(false)?.0.len() > parts {
        return Err(ParserError::ParserError(format!(
            "A {label} name has at most {parts} part(s)."
        )));
    }
    Ok(())
}

fn integer(parser: &mut Parser<'_>) -> Result<(), ParserError> {
    if !parser.consume_token(&Token::Minus) {
        let _ = parser.consume_token(&Token::Plus);
    }
    match parser.next_token().token {
        Token::Number(value, false) if value.bytes().all(|byte| byte.is_ascii_digit()) => Ok(()),
        _ => parser.expected("integer", parser.peek_token()),
    }
}

/// `WITH ( option = value [, ...] )`
fn options(parser: &mut Parser<'_>) -> Result<(), ParserError> {
    parser.expect_token(&Token::LParen)?;
    parser.parse_comma_separated(|parser| {
        parser.parse_identifier()?;
        parser.expect_token(&Token::Eq)?;
        match parser.next_token().token {
            Token::Word(_) | Token::Number(..) => Ok(()),
            _ => parser.expected("option value", parser.peek_token()),
        }
    })?;
    parser.expect_token(&Token::RParen).map(|_| ())
}

fn parenthesized_expression(parser: &mut Parser<'_>) -> Result<(), ParserError> {
    parser.expect_token(&Token::LParen)?;
    parser.parse_expr()?;
    parser.expect_token(&Token::RParen).map(|_| ())
}

fn index_tail(parser: &mut Parser<'_>) -> Result<(), ParserError> {
    let _ = word(parser, "CLUSTERED") || word(parser, "NONCLUSTERED");
    let hash = word(parser, "HASH");
    parser.expect_token(&Token::LParen)?;
    parser.parse_comma_separated(|parser| {
        parser.parse_identifier()?;
        if !hash {
            let _ = word(parser, "ASC") || word(parser, "DESC");
        }
        Ok(())
    })?;
    parser.expect_token(&Token::RParen)?;
    if word(parser, "WITH") {
        options(parser)?;
    }
    Ok(())
}

fn column(parser: &mut Parser<'_>) -> Result<(), ParserError> {
    parser.parse_identifier()?;
    if word(parser, "AS") {
        parser.parse_expr()?;
        if word(parser, "PERSISTED") && word(parser, "NOT") {
            expect(parser, "NULL")?;
        }
        return Ok(());
    }
    parser.parse_data_type()?;
    loop {
        if word(parser, "COLLATE") {
            parser.parse_identifier()?;
        } else if word(parser, "IDENTITY") {
            if parser.consume_token(&Token::LParen) {
                integer(parser)?;
                parser.expect_token(&Token::Comma)?;
                integer(parser)?;
                parser.expect_token(&Token::RParen)?;
            }
        } else if word(parser, "ROWGUIDCOL") || word(parser, "NULL") {
        } else if word(parser, "NOT") {
            expect(parser, "NULL")?;
        } else if word(parser, "DEFAULT") {
            parser.parse_expr()?;
        } else if word(parser, "CHECK") {
            parenthesized_expression(parser)?;
        } else if word(parser, "PRIMARY") {
            expect(parser, "KEY")?;
            let _ = word(parser, "CLUSTERED") || word(parser, "NONCLUSTERED");
        } else if word(parser, "UNIQUE") {
            let _ = word(parser, "CLUSTERED") || word(parser, "NONCLUSTERED");
        } else {
            return Ok(());
        }
    }
}

fn table_item(parser: &mut Parser<'_>) -> Result<(), ParserError> {
    if word(parser, "INDEX") {
        parser.parse_identifier()?;
        return index_tail(parser);
    }
    let constraint = word(parser, "CONSTRAINT");
    if constraint {
        parser.parse_identifier()?;
    }
    if word(parser, "PRIMARY") {
        expect(parser, "KEY")?;
        return index_tail(parser);
    }
    if word(parser, "UNIQUE") {
        return index_tail(parser);
    }
    if word(parser, "CHECK") {
        return parenthesized_expression(parser);
    }
    if constraint {
        return parser.expected("PRIMARY KEY, UNIQUE or CHECK", parser.peek_token());
    }
    column(parser)
}

fn create_type(parser: &mut Parser<'_>) -> Result<(), ParserError> {
    name(parser, 2, "type")?;
    if word(parser, "FROM") {
        parser.parse_data_type()?;
        if word(parser, "NOT") {
            expect(parser, "NULL")?;
        } else {
            let _ = word(parser, "NULL");
        }
        return Ok(());
    }
    expect(parser, "AS")?;
    expect(parser, "TABLE")?;
    parser.expect_token(&Token::LParen)?;
    parser.parse_comma_separated(table_item)?;
    parser.expect_token(&Token::RParen)?;
    if word(parser, "WITH") {
        options(parser)?;
    }
    Ok(())
}

fn partition_function(parser: &mut Parser<'_>) -> Result<(), ParserError> {
    name(parser, 1, "partition function")?;
    parser.expect_token(&Token::LParen)?;
    parser.parse_data_type()?;
    parser.expect_token(&Token::RParen)?;
    expect(parser, "AS")?;
    expect(parser, "RANGE")?;
    let _ = word(parser, "LEFT") || word(parser, "RIGHT");
    expect(parser, "FOR")?;
    expect(parser, "VALUES")?;
    parser.expect_token(&Token::LParen)?;
    if !parser.consume_token(&Token::RParen) {
        parser.parse_comma_separated(Parser::parse_expr)?;
        parser.expect_token(&Token::RParen)?;
    }
    Ok(())
}

fn partition_scheme(parser: &mut Parser<'_>) -> Result<(), ParserError> {
    name(parser, 1, "partition scheme")?;
    expect(parser, "AS")?;
    expect(parser, "PARTITION")?;
    name(parser, 1, "partition function")?;
    let _ = word(parser, "ALL");
    expect(parser, "TO")?;
    parser.expect_token(&Token::LParen)?;
    parser.parse_comma_separated(Parser::parse_identifier)?;
    parser.expect_token(&Token::RParen).map(|_| ())
}

pub fn create(parser: &mut Parser<'_>) -> Option<Result<(), ParserError>> {
    if !peek(parser, 0, "CREATE") {
        return None;
    }
    let (keywords, check): (usize, fn(&mut Parser<'_>) -> Result<(), ParserError>) =
        if peek(parser, 1, "TYPE") {
            (2, create_type)
        } else if peek(parser, 1, "XML")
            && peek(parser, 2, "SCHEMA")
            && peek(parser, 3, "COLLECTION")
        {
            (4, |parser| {
                name(parser, 2, "XML schema collection")?;
                expect(parser, "AS")?;
                parser.parse_expr().map(|_| ())
            })
        } else if peek(parser, 1, "PARTITION") && peek(parser, 2, "FUNCTION") {
            (3, partition_function)
        } else if peek(parser, 1, "PARTITION") && peek(parser, 2, "SCHEME") {
            (3, partition_scheme)
        } else {
            return None;
        };
    for _ in 0..keywords {
        parser.next_token();
    }
    Some(check(parser))
}
