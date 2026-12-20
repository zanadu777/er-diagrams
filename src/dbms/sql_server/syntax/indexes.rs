use sqlparser::{
    ast::{AlterTableOperation, Statement, TableConstraint},
    keywords::Keyword,
    parser::{Parser, ParserError},
    tokenizer::{Token, TokenWithSpan},
};

pub fn inline_constraint_options(tokens: Vec<TokenWithSpan>) -> Vec<TokenWithSpan> {
    let significant: Vec<_> = tokens
        .iter()
        .enumerate()
        .filter(|(_, token)| !matches!(token.token, Token::Whitespace(_)))
        .map(|(index, token)| (index, token.clone()))
        .collect();
    let plain: Vec<_> = significant.iter().map(|(_, token)| token.clone()).collect();
    let keyword = |at: usize, expected: Keyword| {
        plain.get(at)
        .is_some_and(|token| matches!(&token.token, Token::Word(word) if word.quote_style.is_none() && word.keyword == expected))
    };
    let dialect = sqlparser::dialect::MsSqlDialect {};
    let mut omitted = std::collections::HashSet::new();
    for start in 0..plain.len() {
        if !keyword(start, Keyword::CREATE) || !keyword(start + 1, Keyword::TABLE) {
            continue;
        }
        let Some(open) = (start + 2..plain.len())
            .find(|index| matches!(plain[*index].token, Token::LParen | Token::SemiColon))
        else {
            continue;
        };
        if plain[open].token != Token::LParen {
            continue;
        }
        let mut header =
            Parser::new(&dialect).with_tokens_with_locations(plain[start + 2..=open].to_vec());
        if header.parse_object_name(false).is_err() || !header.consume_token(&Token::LParen) {
            continue;
        }
        let mut end = open + 1;
        let mut nesting = 1usize;
        while end < plain.len() && nesting > 0 {
            match plain[end].token {
                Token::LParen => nesting += 1,
                Token::RParen => nesting -= 1,
                Token::SemiColon => break,
                _ => {}
            }
            end += 1;
        }
        let mut cursor = open + 1;
        let mut depth = 1usize;
        while cursor < end && depth > 0 {
            if depth == 1
                && ((keyword(cursor, Keyword::PRIMARY) && keyword(cursor + 1, Keyword::KEY))
                    || keyword(cursor, Keyword::UNIQUE))
            {
                let mut key = cursor
                    + if keyword(cursor, Keyword::PRIMARY) {
                        2
                    } else {
                        1
                    };
                if plain.get(key).is_some_and(|token| {
                    matches!(&token.token, Token::Word(word)
                    if word.quote_style.is_none() && (word.value.eq_ignore_ascii_case("CLUSTERED")
                        || word.value.eq_ignore_ascii_case("NONCLUSTERED")))
                }) {
                    key += 1;
                }
                if key >= end {
                    break;
                }
                let mut parser =
                    Parser::new(&dialect).with_tokens_with_locations(plain[key..end].to_vec());
                if columns(&mut parser).is_ok() {
                    let suffix = key + parser.index();
                    // Validate before adapting: omit only SQL Server storage syntax
                    // that sqlparser cannot attach to an inline table constraint.
                    if options_and_storage(&mut parser).is_ok() {
                        for (index, _) in &significant[suffix..key + parser.index()] {
                            omitted.insert(*index);
                        }
                    }
                }
            }
            match plain[cursor].token {
                Token::LParen => depth += 1,
                Token::RParen => depth -= 1,
                Token::SemiColon => break,
                _ => {}
            }
            cursor += 1;
        }
    }
    tokens
        .into_iter()
        .enumerate()
        .filter_map(|(index, token)| (!omitted.contains(&index)).then_some(token))
        .collect()
}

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
        matches!(operation, AlterTableOperation::AddConstraint { constraint: TableConstraint::ForeignKey { .. }, .. })))
        && parser.parse_keyword(Keyword::NOT)
    {
        parser.expect_keyword_is(Keyword::FOR)?;
        let token = parser.next_token();
        if !matches!(&token.token, Token::Word(word) if word.quote_style.is_none() && word.value.eq_ignore_ascii_case("REPLICATION"))
        {
            return parser.expected("REPLICATION", token);
        }
    }
    if matches!(statement, Statement::AlterTable { operations, .. } if operations.iter().any(|operation|
        matches!(operation, AlterTableOperation::AddConstraint { constraint: TableConstraint::PrimaryKey { .. } | TableConstraint::Unique { .. }, .. })))
    {
        options_and_storage(parser)?;
    }
    if matches!(statement, Statement::CreateTable(_)) && parser.parse_keyword(Keyword::ON) {
        parser.parse_identifier()?;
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
