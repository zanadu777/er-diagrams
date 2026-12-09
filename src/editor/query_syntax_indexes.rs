use sqlparser::{
    ast::{AlterTableOperation, Statement, TableConstraint},
    keywords::Keyword,
    parser::{Parser, ParserError},
    tokenizer::{Token, TokenWithSpan},
};

pub fn create_rowstore(parser: &mut Parser<'_>) -> Option<Result<(), ParserError>> {
    if !matches!(parser.peek_token().token, Token::Word(ref word) if word.keyword == Keyword::CREATE)
    {
        return None;
    }
    let mut offset = 1;
    if matches!(parser.peek_nth_token(offset).token, Token::Word(ref word) if word.keyword == Keyword::UNIQUE)
    {
        offset += 1;
    }
    if matches!(parser.peek_nth_token(offset).token, Token::Word(ref word) if word.quote_style.is_none()
        && (word.value.eq_ignore_ascii_case("CLUSTERED") || word.value.eq_ignore_ascii_case("NONCLUSTERED")))
    {
        offset += 1;
    } else {
        return None;
    }
    if !matches!(parser.peek_nth_token(offset).token, Token::Word(ref word) if word.keyword == Keyword::INDEX)
    {
        return None;
    }
    Some((|| {
        for _ in 0..=offset {
            parser.next_token();
        }
        parser.parse_object_name(false)?;
        parser.expect_keyword_is(Keyword::ON)?;
        parser.parse_object_name(false)?;
        columns(parser)?;
        if parser.parse_keyword(Keyword::INCLUDE) {
            parser.expect_token(&Token::LParen)?;
            parser.parse_comma_separated(|parser| parser.parse_identifier())?;
            parser.expect_token(&Token::RParen)?;
        }
        if parser.parse_keyword(Keyword::WHERE) {
            filter(parser)?;
        }
        options_and_storage(parser)
    })())
}

fn filter(parser: &mut Parser<'_>) -> Result<(), ParserError> {
    let mut tokens = Vec::new();
    let mut depth = 0usize;
    loop {
        let token = parser.peek_token();
        if matches!(token.token, Token::EOF | Token::SemiColon)
            || (depth == 0
                && matches!(&token.token, Token::Word(word)
                if word.quote_style.is_none() && matches!(word.keyword, Keyword::WITH | Keyword::ON)))
        {
            break;
        }
        match token.token {
            Token::LParen => depth += 1,
            Token::RParen => depth = depth.saturating_sub(1),
            _ => {}
        }
        tokens.push(parser.next_token());
    }
    tokens.push(TokenWithSpan {
        token: Token::EOF,
        span: parser.peek_token().span,
    });
    // Keep options out of the expression parser: it otherwise accepts a missing
    // operand followed by WITH (...) as a function call.
    let mut expression = Parser::new(&sqlparser::dialect::MsSqlDialect {})
        .with_recursion_limit(50)
        .with_tokens_with_locations(tokens);
    expression.parse_expr()?;
    if expression.peek_token().token != Token::EOF {
        return expression.expected("end of index filter", expression.peek_token());
    }
    Ok(())
}

pub fn disable(parser: &mut Parser<'_>) -> Option<Result<(), ParserError>> {
    if !matches!(parser.peek_token().token, Token::Word(ref word) if word.keyword == Keyword::ALTER)
        || !matches!(parser.peek_nth_token(1).token, Token::Word(ref word) if word.keyword == Keyword::INDEX)
    {
        return None;
    }
    Some((|| {
        parser.next_token();
        parser.next_token();
        parser.parse_identifier()?;
        parser.expect_keyword_is(Keyword::ON)?;
        parser.parse_object_name(false)?;
        parser.expect_keyword_is(Keyword::DISABLE)?;
        Ok(())
    })())
}

fn columns(parser: &mut Parser<'_>) -> Result<(), ParserError> {
    parser.expect_token(&Token::LParen)?;
    parser.parse_comma_separated(|parser| {
        parser.parse_identifier()?;
        if !parser.parse_keyword(Keyword::ASC) {
            let _ = parser.parse_keyword(Keyword::DESC);
        }
        Ok(())
    })?;
    parser.expect_token(&Token::RParen)?;
    Ok(())
}

pub fn constraint_suffix(
    parser: &mut Parser<'_>,
    statement: &Statement,
) -> Result<(), ParserError> {
    if matches!(statement, Statement::AlterTable { operations, .. } if operations.iter().any(|operation|
        matches!(operation, AlterTableOperation::AddConstraint { constraint: TableConstraint::PrimaryKey { .. } | TableConstraint::Unique { .. }, .. })))
    {
        options_and_storage(parser)?;
    }
    Ok(())
}

fn options_and_storage(parser: &mut Parser<'_>) -> Result<(), ParserError> {
    if parser.parse_keyword(Keyword::WITH) {
        parser.expect_token(&Token::LParen)?;
        parser.parse_comma_separated(|parser| {
            let option = parser.parse_identifier()?.value.to_ascii_uppercase();
            parser.expect_token(&Token::Eq)?;
            match option.as_str() {
                "PAD_INDEX" | "IGNORE_DUP_KEY" | "ALLOW_ROW_LOCKS" | "ALLOW_PAGE_LOCKS"
                | "STATISTICS_NORECOMPUTE" | "SORT_IN_TEMPDB" | "DROP_EXISTING" | "ONLINE"
                | "OPTIMIZE_FOR_SEQUENTIAL_KEY" => {
                    if !parser.parse_keyword(Keyword::ON) && !parser.parse_keyword(Keyword::OFF) {
                        return parser.expected("ON or OFF", parser.peek_token());
                    }
                }
                "FILLFACTOR" | "MAXDOP" => {
                    let value = parser.next_token();
                    if !matches!(&value.token, Token::Number(number, _) if number.parse::<u32>().is_ok_and(|number|
                        number <= if option == "FILLFACTOR" { 100 } else { 64 })) {
                        return parser.expected("a valid integer index option", value);
                    }
                }
                _ => return parser.expected("a supported SQL Server index option", parser.get_current_token().clone()),
            }
            Ok(())
        })?;
        parser.expect_token(&Token::RParen)?;
    }
    if parser.parse_keyword(Keyword::ON) {
        parser.parse_identifier()?;
    }
    Ok(())
}
