use sqlparser::{
    keywords::Keyword,
    tokenizer::{Token, TokenWithSpan, Tokenizer},
};

pub(in crate::dbms::mysql) fn tokens(sql: &str) -> Result<Vec<TokenWithSpan>, String> {
    Ok(Tokenizer::new(&sqlparser::dialect::MySqlDialect {}, sql)
        .tokenize_with_location()
        .map_err(|error| error.to_string())?
        .into_iter()
        .filter(|token| !matches!(token.token, Token::Whitespace(_)))
        .collect())
}

pub(in crate::dbms::mysql) fn keyword(token: &Token, expected: Keyword) -> bool {
    matches!(token, Token::Word(word) if word.quote_style.is_none() && word.keyword == expected)
}

pub(in crate::dbms::mysql) fn table_clauses(sql: &str) -> Result<Vec<&str>, String> {
    let tokens = tokens(sql)?;
    let start = tokens
        .iter()
        .position(|token| token.token == Token::LParen)
        .ok_or("MySQL/MariaDB table definition has no column list.")?;
    let mut depth = 1;
    let mut first = start + 1;
    let mut clauses = Vec::new();
    for index in start + 1..tokens.len() {
        let boundary = match tokens[index].token {
            Token::LParen => {
                depth += 1;
                false
            }
            Token::RParen => {
                depth -= 1;
                depth == 0
            }
            Token::Comma => depth == 1,
            _ => false,
        };
        if boundary {
            if first == index {
                return Err("An empty MySQL/MariaDB table clause cannot be scripted.".into());
            }
            let from = crate::ddl::view_sql::sql_location_offset(sql, tokens[first].span.start)?;
            // End at the delimiter to retain executable comments such as NOT ENFORCED.
            let to = crate::ddl::view_sql::sql_location_offset(sql, tokens[index].span.start)?;
            clauses.push(sql[from..to].trim_end());
            if depth == 0 {
                return Ok(clauses);
            }
            first = index + 1;
        }
    }
    Err("Unterminated MySQL/MariaDB table column list.".into())
}

pub fn stored_constraint_clause(
    sql: &str,
    name: &str,
    foreign_key: bool,
) -> Result<String, String> {
    find_constraint_clause(sql, name, foreign_key)?.ok_or_else(|| format!("The native clause of MySQL/MariaDB constraint '{name}' is unavailable; inline column checks cannot be scripted separately."))
}

pub(super) fn find_constraint_clause(
    sql: &str,
    name: &str,
    foreign_key: bool,
) -> Result<Option<String>, String> {
    let mut found = None;
    for clause in table_clauses(sql)? {
        let tokens = tokens(clause)?;
        if !tokens
            .first()
            .is_some_and(|token| keyword(&token.token, Keyword::CONSTRAINT))
            || !matches!(tokens.get(1).map(|token| &token.token), Some(Token::Word(word)) if word.value == name)
        {
            continue;
        }
        let expected = if foreign_key {
            Keyword::FOREIGN
        } else {
            Keyword::CHECK
        };
        if !tokens
            .get(2)
            .is_some_and(|token| keyword(&token.token, expected))
        {
            continue;
        }
        if found.replace(clause.to_owned()).is_some() {
            return Err(format!("Duplicate MySQL/MariaDB constraint '{name}'."));
        }
    }
    Ok(found)
}

pub fn check_expression(clause: &str) -> Result<(String, bool), String> {
    let tokens = tokens(clause)?;
    if !tokens
        .get(2)
        .is_some_and(|token| keyword(&token.token, Keyword::CHECK))
        || !tokens
            .get(3)
            .is_some_and(|token| token.token == Token::LParen)
    {
        return Err("Invalid MySQL/MariaDB CHECK clause.".into());
    }

    let mut depth = 1;
    for token in &tokens[4..] {
        match token.token {
            Token::LParen => depth += 1,
            Token::RParen => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            let from = crate::ddl::view_sql::sql_location_offset(clause, tokens[3].span.end)?;
            let to = crate::ddl::view_sql::sql_location_offset(clause, token.span.start)?;
            let suffix = crate::ddl::view_sql::sql_location_offset(clause, token.span.end)?;
            return Ok((
                clause[from..to].to_owned(),
                clause[suffix..]
                    .to_ascii_uppercase()
                    .contains("NOT ENFORCED"),
            ));
        }
    }
    Err("Unterminated MySQL/MariaDB CHECK expression.".into())
}

pub fn stored_defaults(sql: &str) -> Result<Vec<(String, String)>, String> {
    let mut defaults = Vec::new();
    for clause in table_clauses(sql)? {
        let tokens = tokens(clause)?;
        let Some(Token::Word(column)) = tokens.first().map(|token| &token.token) else {
            continue;
        };
        // SHOW CREATE quotes column names, distinguishing them from table constraints.
        if column.quote_style != Some('`') {
            continue;
        }
        let mut depth = 0;
        let mut start = None;
        let mut end = crate::ddl::view_sql::sql_location_offset(
            clause,
            tokens.last().ok_or("Empty native column clause.")?.span.end,
        )?;
        for (index, token) in tokens.iter().enumerate().skip(1) {
            if depth == 0 {
                if keyword(&token.token, Keyword::DEFAULT) {
                    if start.replace(index + 1).is_some() {
                        return Err(format!("Duplicate DEFAULT for column '{}'.", column.value));
                    }
                    continue;
                }
                if let Some(first) = start {
                    if index > first
                        && matches!(&token.token, Token::Word(word)
                            if word.quote_style.is_none() && matches!(word.value.to_ascii_uppercase().as_str(),
                                "NOT" | "NULL" | "AUTO_INCREMENT" | "UNIQUE" | "PRIMARY" | "COMMENT"
                                | "COLLATE" | "COLUMN_FORMAT" | "STORAGE" | "REFERENCES" | "CHECK"
                                | "CONSTRAINT" | "GENERATED" | "VIRTUAL" | "STORED" | "INVISIBLE" | "VISIBLE" | "ON"))
                    {
                        end = crate::ddl::view_sql::sql_location_offset(
                            clause,
                            tokens[index - 1].span.end,
                        )?;
                        break;
                    }
                }
            }
            match token.token {
                Token::LParen => depth += 1,
                Token::RParen => depth -= 1,
                _ => {}
            }
        }
        if let Some(first) = start {
            let token = tokens
                .get(first)
                .ok_or("Missing MySQL/MariaDB default expression.")?;
            let from = crate::ddl::view_sql::sql_location_offset(clause, token.span.start)?;
            let expression = clause[from..end].trim();
            if expression.is_empty() || depth != 0 {
                return Err("Invalid MySQL/MariaDB default expression.".into());
            }
            if defaults.iter().any(|(name, _)| name == &column.value) {
                return Err("Duplicate MySQL/MariaDB default column.".into());
            }
            defaults.push((column.value.clone(), expression.to_owned()));
        }
    }
    Ok(defaults)
}
