use crate::dbms::Dialect;
use sqlparser::{
    ast::{ObjectName, Query, Statement, TableFactor, Visit, Visitor},
    keywords::Keyword,
    parser::Parser,
    tokenizer::{Location, Token, Tokenizer},
};
use std::{collections::HashSet, ops::ControlFlow};

pub(crate) fn sql_location_offset(sql: &str, location: Location) -> Result<usize, String> {
    let (mut line, mut column) = (1, 1);
    for (offset, ch) in sql.char_indices() {
        if (line, column) == (location.line, location.column) {
            return Ok(offset);
        }
        if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    if (line, column) == (location.line, location.column) {
        Ok(sql.len())
    } else {
        Err("Invalid SQL token location.".into())
    }
}

/// Remove PostgreSQL's materialized-view population clause for parsers that
/// do not support it, while leaving the stored SQL unchanged.
pub fn postgres_view_without_data_clause(sql: &str) -> Result<(String, Option<bool>), String> {
    let tokens = Tokenizer::new(crate::dbms::postgres::POSTGRES.sql_parser(), sql)
        .tokenize_with_location()
        .map_err(|error| error.to_string())?;
    let mut significant = tokens
        .iter()
        .enumerate()
        .filter_map(|(index, token)| {
            (!matches!(token.token, Token::Whitespace(_))).then_some(index)
        })
        .collect::<Vec<_>>();
    if significant
        .last()
        .is_some_and(|&index| tokens[index].token == Token::SemiColon)
    {
        significant.pop();
    }
    let keyword = |index: usize, expected| matches!(&tokens[index].token, Token::Word(word) if word.quote_style.is_none() && word.keyword == expected);
    let count = significant.len();
    let suffix = if count >= 3
        && keyword(significant[count - 3], Keyword::WITH)
        && keyword(significant[count - 2], Keyword::NO)
        && keyword(significant[count - 1], Keyword::DATA)
    {
        Some((3, false))
    } else if count >= 2
        && keyword(significant[count - 2], Keyword::WITH)
        && keyword(significant[count - 1], Keyword::DATA)
    {
        Some((2, true))
    } else {
        None
    };
    if let Some((length, populated)) = suffix {
        let start = sql_location_offset(sql, tokens[significant[count - length]].span.start)?;
        let end = sql_location_offset(sql, tokens[significant[count - 1]].span.end)?;
        Ok((format!("{}{}", &sql[..start], &sql[end..]), Some(populated)))
    } else {
        Ok((sql.to_owned(), None))
    }
}

#[derive(Default)]
struct References {
    scopes: Vec<HashSet<String>>,
    names: Vec<Vec<String>>,
    postgres: bool,
}

impl Visitor for References {
    type Break = String;

    fn pre_visit_query(&mut self, query: &Query) -> ControlFlow<String> {
        self.scopes.push(
            query
                .with
                .iter()
                .flat_map(|with| &with.cte_tables)
                .map(|cte| cte.alias.name.value.to_lowercase())
                .collect(),
        );
        ControlFlow::Continue(())
    }

    fn post_visit_query(&mut self, _: &Query) -> ControlFlow<String> {
        self.scopes.pop();
        ControlFlow::Continue(())
    }

    fn pre_visit_table_factor(&mut self, factor: &TableFactor) -> ControlFlow<String> {
        match factor {
            TableFactor::Table {
                name, args: None, ..
            } => {
                let Some(parts) = object_parts_for(name, self.postgres) else {
                    return ControlFlow::Break(format!(
                        "Dynamic table name '{name}' cannot be diagrammed."
                    ));
                };
                if parts.len() != 1
                    || !self
                        .scopes
                        .iter()
                        .rev()
                        .any(|scope| scope.contains(&parts[0].to_lowercase()))
                {
                    self.names.push(parts);
                }
            }
            TableFactor::Derived { .. }
            | TableFactor::NestedJoin { .. }
            | TableFactor::Pivot { .. }
            | TableFactor::Unpivot { .. } => {}
            _ => {
                return ControlFlow::Break(format!(
                    "This view uses a table source that cannot be resolved from stored tables: {factor}"
                ));
            }
        }
        ControlFlow::Continue(())
    }
}

pub fn object_parts(name: &ObjectName) -> Option<Vec<String>> {
    object_parts_for(name, false)
}

pub fn postgres_object_parts(name: &ObjectName) -> Option<Vec<String>> {
    object_parts_for(name, true)
}

fn object_parts_for(name: &ObjectName, postgres: bool) -> Option<Vec<String>> {
    name.0
        .iter()
        .map(|part| {
            part.as_ident().map(|ident| {
                if postgres && ident.quote_style.is_none() {
                    ident.value.to_ascii_lowercase()
                } else {
                    ident.value.clone()
                }
            })
        })
        .collect()
}

pub fn parse_view_query(
    sql: &str,
    system: &dyn crate::dbms::Dialect,
) -> Result<Box<Query>, String> {
    let dialect = system.sql_parser();
    let normalized;
    let sql = if system.dbms() == crate::diagram::models::Dbms::PostgreSql {
        let (candidate, population) = postgres_view_without_data_clause(sql)?;
        if population.is_some() {
            let statements = Parser::parse_sql(dialect, &candidate)
                .map_err(|error| format!("Could not parse view SQL: {error}"))?;
            if !matches!(
                statements.as_slice(),
                [Statement::CreateView {
                    materialized: true,
                    ..
                }]
            ) {
                return Err(
                    "A PostgreSQL population clause is only valid for a materialized view.".into(),
                );
            }
        }
        normalized = candidate;
        normalized.as_str()
    } else {
        sql
    };
    let mut tokens = Tokenizer::new(dialect, sql)
        .tokenize()
        .map_err(|error| error.to_string())?;
    tokens.retain(|token| !matches!(token, Token::Whitespace(_)));
    let keyword = |token: &Token, expected| matches!(token, Token::Word(word) if word.quote_style.is_none() && word.keyword == expected);
    if tokens
        .first()
        .is_some_and(|token| keyword(token, Keyword::CREATE) || keyword(token, Keyword::ALTER))
    {
        let mysql = matches!(
            system.dbms(),
            crate::diagram::models::Dbms::MySql | crate::diagram::models::Dbms::MariaDb
        );
        let view = tokens
            .iter()
            .take_while(|token| **token != Token::SemiColon)
            .take(if mysql { tokens.len() } else { 5 })
            .position(|token| keyword(token, Keyword::VIEW))
            .ok_or("Expected a stored CREATE VIEW or ALTER VIEW definition.")?;
        let mut depth = 0;
        let body = tokens
            .iter()
            .enumerate()
            .skip(view + 1)
            .find_map(|(index, token)| {
                match token {
                    Token::LParen => depth += 1,
                    Token::RParen => depth -= 1,
                    _ => {}
                }
                (depth == 0 && keyword(token, Keyword::AS)).then_some(index + 1)
            })
            .ok_or("The view definition has no AS query body.")?;
        tokens.drain(..body);
    }
    if tokens.last() == Some(&Token::SemiColon) {
        tokens.pop();
    }
    if tokens.len() >= 3
        && [Keyword::WITH, Keyword::CHECK, Keyword::OPTION]
            .into_iter()
            .zip(&tokens[tokens.len() - 3..])
            .all(|(expected, token)| keyword(token, expected))
    {
        tokens.truncate(tokens.len() - 3);
    }
    if matches!(
        system.dbms(),
        crate::diagram::models::Dbms::MySql | crate::diagram::models::Dbms::MariaDb
    ) && tokens.len() >= 4
    {
        let suffix = &tokens[tokens.len() - 4..];
        if keyword(&suffix[0], Keyword::WITH)
            && (keyword(&suffix[1], Keyword::LOCAL) || keyword(&suffix[1], Keyword::CASCADED))
            && keyword(&suffix[2], Keyword::CHECK)
            && keyword(&suffix[3], Keyword::OPTION)
        {
            tokens.truncate(tokens.len() - 4);
        }
    }
    let mut statements = Parser::new(dialect)
        .with_recursion_limit(50)
        .with_tokens(tokens)
        .parse_statements()
        .map_err(|error| format!("Could not parse view SQL: {error}"))?;
    if statements.len() != 1 {
        return Err("The view definition must contain one SELECT query.".into());
    }
    match statements.remove(0) {
        Statement::Query(query) => Ok(query),
        _ => Err("The view definition must contain one SELECT query.".into()),
    }
}

pub fn query_references(query: &Query) -> Result<Vec<Vec<String>>, String> {
    query_references_for(query, false)
}

pub fn postgres_query_references(query: &Query) -> Result<Vec<Vec<String>>, String> {
    query_references_for(query, true)
}

fn query_references_for(query: &Query, postgres: bool) -> Result<Vec<Vec<String>>, String> {
    let mut visitor = References {
        postgres,
        ..Default::default()
    };
    if let ControlFlow::Break(error) = query.visit(&mut visitor) {
        return Err(error);
    }
    Ok(visitor.names)
}

pub fn validate_cte_shadowing(query: &Query, object_names: &HashSet<String>) -> Result<(), String> {
    struct CteConflicts<'a>(&'a HashSet<String>);
    impl Visitor for CteConflicts<'_> {
        type Break = String;
        fn pre_visit_query(&mut self, query: &Query) -> ControlFlow<String> {
            if let Some(with) = &query.with {
                for (index, cte) in with.cte_tables.iter().enumerate() {
                    let name = cte.alias.name.value.to_lowercase();
                    if !self.0.contains(&name) {
                        continue;
                    }
                    for earlier in &with.cte_tables[..=index] {
                        let references = match query_references(&earlier.query) {
                            Ok(references) => references,
                            Err(error) => return ControlFlow::Break(error),
                        };
                        if references.iter().any(|parts| matches!(parts.as_slice(), [part] if part.to_lowercase() == name)) {
                            return ControlFlow::Break(format!(
                                "CTE '{}' shadows a modeled view and is referenced before its scope can be determined safely.",
                                cte.alias.name.value
                            ));
                        }
                    }
                }
            }
            ControlFlow::Continue(())
        }
    }
    match query.visit(&mut CteConflicts(object_names)) {
        ControlFlow::Break(error) => Err(error),
        ControlFlow::Continue(()) => Ok(()),
    }
}

pub fn references(
    sql: &str,
    system: &dyn crate::dbms::Dialect,
) -> Result<Vec<Vec<String>>, String> {
    let query = parse_view_query(sql, system)?;
    if system.dbms() == crate::diagram::models::Dbms::PostgreSql {
        postgres_query_references(&query)
    } else {
        query_references(&query)
    }
}
