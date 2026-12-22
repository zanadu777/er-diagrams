use crate::{
    dbms::Dialect,
    ddl::{identifier, view_sql},
    diagram::models::{DatabaseView, Schema},
};
use sqlparser::{
    ast::Query,
    keywords::Keyword,
    parser::Parser,
    tokenizer::{Token, Tokenizer},
};
use std::collections::{HashMap, HashSet};

fn query(view: &DatabaseView, dialect: &dyn Dialect) -> Result<Box<Query>, String> {
    let sql = view
        .definition
        .as_deref()
        .filter(|sql| !sql.trim().is_empty())
        .ok_or_else(|| {
            format!(
                "The definition of view '{}' is inaccessible.",
                view.qualified_name()
            )
        })?;
    let tokens = Tokenizer::new(dialect.sql_parser(), sql)
        .tokenize_with_location()
        .map_err(|error| error.to_string())?;
    let significant: Vec<_> = tokens
        .iter()
        .filter(|token| !matches!(token.token, Token::Whitespace(_)))
        .collect();
    let keyword = |token: &Token, expected| matches!(token, Token::Word(word) if word.quote_style.is_none() && word.keyword == expected);
    if !significant
        .first()
        .is_some_and(|token| keyword(&token.token, Keyword::CREATE))
    {
        return Err("A MySQL/MariaDB view requires a CREATE VIEW declaration.".into());
    }
    // SHOW CREATE includes ALGORITHM, DEFINER and SQL SECURITY before VIEW.
    let header = significant
        .iter()
        .take_while(|token| token.token != Token::SemiColon)
        .position(|token| keyword(&token.token, Keyword::VIEW))
        .ok_or("Expected a MySQL/MariaDB CREATE VIEW declaration.")?;
    let start = view_sql::sql_location_offset(sql, significant[header].span.start)?;
    let declaration = &sql[start..];
    let mut parser = Parser::new(dialect.sql_parser())
        .try_with_sql(declaration)
        .map_err(|error| error.to_string())?;
    let _ = parser.parse_keyword(Keyword::VIEW);
    let name = parser
        .parse_object_name(false)
        .map_err(|error| error.to_string())?;
    let parts = view_sql::object_parts(&name).ok_or("Unsupported MySQL/MariaDB view identity.")?;
    let matches = match (view.schema_name.as_deref(), parts.as_slice()) {
        (None, [name]) => *name == view.name,
        (Some(schema), [actual_schema, name]) => schema == actual_schema && *name == view.name,
        _ => false,
    };
    if !matches {
        return Err(format!(
            "The definition of view '{}' names a different view.",
            view.qualified_name()
        ));
    }
    view_sql::parse_view_query(sql, dialect)
}

pub fn statement(view: &DatabaseView, dialect: &dyn Dialect) -> Result<String, String> {
    query(view, dialect)?;
    Ok(format!(
        "{};",
        view.definition
            .as_deref()
            .expect("validated view")
            .trim_end()
            .trim_end_matches(';')
    ))
}

pub fn ordered<'a>(
    schema: &'a Schema,
    dialect: &dyn Dialect,
) -> Result<Vec<&'a DatabaseView>, String> {
    let mut names = HashMap::new();
    for (index, view) in schema.views.iter().enumerate() {
        identifier(&view.name, dialect)?;
        if names.insert(view.name.to_lowercase(), index).is_some() {
            return Err("Ambiguous MySQL/MariaDB view names; case-only or cross-database duplicates cannot be ordered safely.".into());
        }
    }
    let modeled = names.keys().cloned().collect();
    let mut dependencies = Vec::new();
    for view in &schema.views {
        let query = query(view, dialect)?;
        view_sql::validate_cte_shadowing(&query, &modeled)?;
        let mut deps = HashSet::new();
        for parts in view_sql::query_references(&query)? {
            match parts.as_slice() {
                [name] | [_, name] => {
                    if let Some(index) = names.get(&name.to_lowercase()) {
                        deps.insert(*index);
                    }
                }
                _ => return Err("Unsupported MySQL/MariaDB view reference.".into()),
            }
        }
        dependencies.push(deps);
    }
    let mut created = HashSet::new();
    let mut result = Vec::new();
    while result.len() < schema.views.len() {
        let index = (0..schema.views.len())
            .find(|index| !created.contains(index) && dependencies[*index].is_subset(&created))
            .ok_or("MySQL/MariaDB views have circular or ambiguous dependencies.")?;
        created.insert(index);
        result.push(&schema.views[index]);
    }
    Ok(result)
}
