use crate::{
    dbms::{Dialect, postgres::POSTGRES},
    ddl::{identifier, view_sql},
    diagram::models::{DatabaseView, Schema, ViewIdentity},
};
use sqlparser::{
    ast::{Query, Statement, Visit, Visitor},
    keywords::Keyword,
    parser::Parser,
    tokenizer::{Token, Tokenizer},
};
use std::{
    collections::{HashMap, HashSet},
    ops::ControlFlow,
};

pub fn validate(sql: &str, identity: &ViewIdentity) -> Result<Box<Query>, String> {
    parse(sql, identity).map(|(query, _, _)| query)
}

fn parse(sql: &str, identity: &ViewIdentity) -> Result<(Box<Query>, bool, bool), String> {
    if let Some(schema) = &identity.schema_name {
        identifier(schema, POSTGRES)?;
    }
    identifier(&identity.name, POSTGRES)?;
    let (normalized, population) = view_sql::postgres_view_without_data_clause(sql)?;
    let mut statements = Parser::parse_sql(POSTGRES.sql_parser(), &normalized).map_err(|error| {
        format!(
            "Could not parse PostgreSQL view '{}': {error}",
            identity.name
        )
    })?;
    if statements.len() != 1 {
        return Err(
            "A PostgreSQL view definition must contain exactly one CREATE VIEW statement.".into(),
        );
    }
    let Statement::CreateView {
        name, query, materialized, ..
    } = statements.remove(0) else {
        return Err("A PostgreSQL view definition must be a CREATE VIEW or CREATE MATERIALIZED VIEW statement.".into());
    };
    if population.is_some() && !materialized {
        return Err("A PostgreSQL population clause is only valid for a materialized view.".into());
    }
    let parts = name
        .0
        .iter()
        .map(|part| {
            part.as_ident().map(|ident| {
                if ident.quote_style.is_none() {
                    ident.value.to_ascii_lowercase()
                } else {
                    ident.value.clone()
                }
            })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or("Unsupported PostgreSQL view name.")?;
    let matches = match (identity.schema_name.as_deref(), parts.as_slice()) {
        (Some(schema), [actual_schema, actual_name]) => {
            schema == actual_schema && identity.name == *actual_name
        }
        (None, [actual_name]) => identity.name == *actual_name,
        _ => false,
    };
    if !matches {
        return Err(format!(
            "The definition names '{name}', not the modeled PostgreSQL view '{}'.",
            crate::diagram::qualified_display_name(identity.schema_name.as_deref(), &identity.name)
        ));
    }
    Ok((query, materialized, population.unwrap_or(true)))
}

pub fn statement(view: &DatabaseView) -> Result<String, String> {
    let sql = view
        .definition
        .as_deref()
        .filter(|sql| !sql.trim().is_empty())
        .ok_or_else(|| {
            format!(
                "The definition of PostgreSQL view '{}' is unavailable.",
                view.qualified_name()
            )
        })?;
    let (_, materialized, _) = parse(sql, &view.identity())?;
    let mut explicit_acl = false;
    if let Some(metadata) = &view.postgres_materialized {
        let column_acl = metadata.columns.iter().any(|column| column.acl.is_some());
        explicit_acl = metadata.acl.is_some() || !metadata.grants.is_empty() || column_acl;
        if explicit_acl && (!materialized || metadata.original_identity != view.identity()
            || metadata.original_definition.as_deref() != Some(sql) || metadata.owner.is_none())
        {
            return Err(format!(
                "Cannot script explicit object or column privileges for PostgreSQL materialized view '{}': its identity, definition, kind, or owner is unavailable or changed.",
                view.qualified_name()
            ));
        }
    }
    let mut declaration = sql.to_owned();
    if let Some(metadata) = &view.postgres_materialized {
        let has_properties = metadata.access_method.is_some() || metadata.tablespace.is_some()
            || !metadata.storage_options.is_empty() || !metadata.toast_options.is_empty();
        if has_properties {
            if !materialized || metadata.original_identity != view.identity() {
                return Err(format!(
                    "Cannot script storage properties for PostgreSQL materialized view '{}': its identity or kind changed since import.",
                    view.qualified_name()
                ));
            }
            declaration = materialized_declaration(sql, metadata)?;
        }
    }
    let mut statements = vec![terminate_view_statement(&declaration)?];
    if let Some(metadata) = &view.postgres_materialized {
        if let Some(comment) = &metadata.comment {
            if !materialized || metadata.original_identity != view.identity() {
                return Err(format!(
                    "Cannot script comment for PostgreSQL materialized view '{}': its identity or kind changed since import.",
                    view.qualified_name()
                ));
            }
            let schema = view.schema_name.as_deref()
                .ok_or("PostgreSQL materialized-view comments require a schema-qualified identity.")?;
            identifier(schema, POSTGRES)?;
            let quote = |name: &str| crate::ddl::identifier_quoting::IdentifierQuoting::Always.quote(name, POSTGRES);
            statements.push(format!("COMMENT ON MATERIALIZED VIEW {}.{} IS {};",
                quote(schema), quote(&view.name), comment_literal(comment)?));
        }
        if !metadata.columns.is_empty() {
            if !materialized || metadata.original_identity != view.identity()
                || metadata.original_definition.as_deref() != Some(sql)
            {
                return Err(format!(
                    "Cannot script column settings for PostgreSQL materialized view '{}': its identity or definition changed since import.",
                    view.qualified_name()
                ));
            }
            let schema = view.schema_name.as_deref()
                .ok_or("PostgreSQL materialized-view column settings require a schema-qualified identity.")?;
            identifier(schema, POSTGRES)?;
            let quote = |name: &str| crate::ddl::identifier_quoting::IdentifierQuoting::Always.quote(name, POSTGRES);
            let target = format!("{}.{}", quote(schema), quote(&view.name));
            let mut names = HashSet::new();
            for column in &metadata.columns {
                identifier(&column.name, POSTGRES)?;
                if !names.insert(&column.name) {
                    return Err(format!("Duplicate PostgreSQL materialized-view column '{}'.", column.name));
                }
                let prefix = format!("ALTER MATERIALIZED VIEW {target} ALTER COLUMN {}", quote(&column.name));
                if let Some(comment) = &column.comment {
                    statements.push(format!("COMMENT ON COLUMN {target}.{} IS {};",
                        quote(&column.name), comment_literal(comment)?));
                }
                if let Some(statistics) = column.statistics_target {
                    if !(0..=10000).contains(&statistics) {
                        return Err(format!("Invalid PostgreSQL statistics target for column '{}'.", column.name));
                    }
                    statements.push(format!("{prefix} SET STATISTICS {statistics};"));
                }
                if let Some(storage) = &column.storage {
                    let value = match storage.as_str() {
                        "p" => "PLAIN", "e" => "EXTERNAL", "x" => "EXTENDED", "m" => "MAIN",
                        _ => return Err(format!("Unsupported PostgreSQL storage mode '{storage}' for column '{}'.", column.name)),
                    };
                    statements.push(format!("{prefix} SET STORAGE {value};"));
                }
                if let Some(compression) = &column.compression {
                    let value = match compression.as_str() {
                        "p" => "pglz", "l" => "lz4",
                        _ => return Err(format!("Unsupported PostgreSQL compression method '{compression}' for column '{}'.", column.name)),
                    };
                    statements.push(format!("{prefix} SET COMPRESSION {value};"));
                }
                if !column.options.is_empty() {
                    let mut option_names = HashSet::new();
                    let mut options = Vec::new();
                    for option in &column.options {
                        let (name, value) = option.split_once('=')
                            .ok_or_else(|| format!("Invalid PostgreSQL column option '{option}'."))?;
                        if name == "pg_attver" {
                            continue;
                        }
                        identifier(name, POSTGRES)?;
                        if name.contains('.') || name.starts_with("pg_") || value.contains('\0') || !option_names.insert(name) {
                            return Err(format!("Unsupported or duplicate PostgreSQL column option '{option}'."));
                        }
                        options.push(format!("{} = E'{}'", quote(name), value.replace('\\', "\\\\").replace('\'', "''")));
                    }
                    if !options.is_empty() {
                        statements.push(format!("{prefix} SET ({});", options.join(", ")));
                    }
                }
            }
        }
        if !metadata.indexes.is_empty() {
            if !materialized || metadata.original_identity != view.identity()
                || metadata.original_definition.as_deref() != Some(sql)
            {
                return Err(format!(
                    "Cannot script indexes for PostgreSQL materialized view '{}': its identity or definition changed since import.",
                    crate::diagram::qualified_display_name(view.schema_name.as_deref(), &view.name)
                ));
            }
            let mut names = HashSet::new();
            for index in &metadata.indexes {
                if !names.insert(&index.name) {
                    return Err(format!("Duplicate materialized-view index '{}'.", index.name));
                }
                if !index.valid || !index.ready || !index.live {
                    return Err(format!(
                        "Cannot faithfully script PostgreSQL materialized-view index '{}': it is invalid, not ready, or being dropped.",
                        index.name
                    ));
                }
                let definition = index.definition.as_deref().filter(|s| !s.trim().is_empty())
                    .ok_or_else(|| format!("The definition of PostgreSQL materialized-view index '{}' is unavailable.", index.name))?;
                statements.push(index_statement(definition, &index.name, &view.identity(), index.tablespace.as_deref())?);
                if let Some(comment) = &index.comment {
                    let schema = view.schema_name.as_deref()
                        .ok_or("PostgreSQL materialized-view index comments require a schema-qualified identity.")?;
                    identifier(schema, POSTGRES)?;
                    identifier(&index.name, POSTGRES)?;
                    let quote = |name: &str| crate::ddl::identifier_quoting::IdentifierQuoting::Always.quote(name, POSTGRES);
                    statements.push(format!("COMMENT ON INDEX {}.{} IS {};",
                        quote(schema), quote(&index.name), comment_literal(comment)?));
                }
            }
        }
        if let Some(owner) = &metadata.owner {
            if !materialized || metadata.original_identity != view.identity() {
                return Err(format!(
                    "Cannot script ownership for PostgreSQL materialized view '{}': its identity or kind changed since import.",
                    view.qualified_name()
                ));
            }
            let schema = view.schema_name.as_deref()
                .ok_or("PostgreSQL materialized-view ownership requires a schema-qualified identity.")?;
            identifier(schema, POSTGRES)?;
            identifier(owner, POSTGRES)?;
            let quote = |name: &str| crate::ddl::identifier_quoting::IdentifierQuoting::Always.quote(name, POSTGRES);
            let warning = if explicit_acl { "" } else { "-- Privileges depend on target default privileges; review them before execution.\n" };
            statements.push(format!("{warning}ALTER MATERIALIZED VIEW {}.{} OWNER TO {};",
                quote(schema), quote(&view.name), quote(owner)));
            if explicit_acl {
                statements.push(super::view_acl::statement(view, metadata)?);
            }
        }
    }
    Ok(statements.join("\n\n"))
}

pub(super) fn comment_literal(comment: &str) -> Result<String, String> {
    if comment.is_empty() || comment.contains('\0') {
        return Err("A PostgreSQL comment cannot be empty or contain NUL.".into());
    }
    Ok(format!("E'{}'", comment.replace('\\', "\\\\").replace('\'', "''")))
}

fn terminate_view_statement(sql: &str) -> Result<String, String> {
    let tokens = Tokenizer::new(POSTGRES.sql_parser(), sql)
        .tokenize_with_location()
        .map_err(|error| format!("Could not tokenize PostgreSQL view: {error}"))?;
    let last = tokens.iter().rev()
        .find(|token| !matches!(token.token, Token::Whitespace(_)))
        .ok_or("The PostgreSQL view definition is empty.")?;
    if last.token == Token::SemiColon {
        return Ok(sql.trim_end().to_owned());
    }
    let end = view_sql::sql_location_offset(sql, last.span.end)?;
    Ok(format!("{};{}", &sql[..end], &sql[end..]).trim_end().to_owned())
}

fn materialized_declaration(
    sql: &str,
    metadata: &crate::diagram::models::PostgresMaterializedView,
) -> Result<String, String> {
    let tokens = Tokenizer::new(POSTGRES.sql_parser(), sql)
        .tokenize_with_location()
        .map_err(|error| format!("Could not parse PostgreSQL materialized view: {error}"))?;
    let significant = tokens.iter()
        .filter(|token| !matches!(token.token, Token::Whitespace(_)))
        .collect::<Vec<_>>();
    let keyword = |index: usize, expected| matches!(significant.get(index).map(|token| &token.token),
        Some(Token::Word(word)) if word.quote_style.is_none() && word.keyword == expected);
    if !keyword(0, Keyword::CREATE) || !keyword(1, Keyword::MATERIALIZED)
        || !keyword(2, Keyword::VIEW) || !keyword(6, Keyword::AS)
        || !significant.get(3).is_some_and(|token| matches!(token.token, Token::Word(_)))
        || !significant.get(4).is_some_and(|token| token.token == Token::Period)
        || !significant.get(5).is_some_and(|token| matches!(token.token, Token::Word(_)))
    {
        return Err("Cannot apply imported PostgreSQL materialized-view storage properties to an edited declaration; use a plain schema-qualified CREATE MATERIALIZED VIEW name AS declaration.".into());
    }
    let quote = |name: &str| crate::ddl::identifier_quoting::IdentifierQuoting::Always.quote(name, POSTGRES);
    let mut properties = String::new();
    if let Some(access_method) = &metadata.access_method {
        identifier(access_method, POSTGRES)?;
        properties.push_str(&format!(" USING {}", quote(access_method)));
    }
    let mut options = Vec::new();
    let mut names = HashSet::new();
    for (prefix, items) in [("", &metadata.storage_options), ("toast.", &metadata.toast_options)] {
        for option in items {
            let (name, value) = option.split_once('=').ok_or_else(|| {
                format!("Invalid PostgreSQL materialized-view storage option '{option}'.")
            })?;
            identifier(name, POSTGRES)?;
            if name.contains('.') || value.contains('\0') || !names.insert((prefix, name)) {
                return Err(format!("Invalid or duplicate PostgreSQL materialized-view storage option '{option}'."));
            }
            let name = if prefix.is_empty() { quote(name) } else { format!("toast.{}", quote(name)) };
            let value = value.replace('\\', "\\\\").replace('\'', "''");
            options.push(format!("{name} = E'{value}'"));
        }
    }
    if !options.is_empty() {
        properties.push_str(&format!(" WITH ({})", options.join(", ")));
    }
    if let Some(tablespace) = &metadata.tablespace {
        identifier(tablespace, POSTGRES)?;
        properties.push_str(&format!(" TABLESPACE {}", quote(tablespace)));
    }
    let at = view_sql::sql_location_offset(sql, significant[6].span.start)?;
    Ok(format!("{}{} {}", &sql[..at], properties.trim_start(), &sql[at..]))
}

fn index_statement(sql: &str, index_name: &str, view: &ViewIdentity, tablespace: Option<&str>) -> Result<String, String> {
    let all_tokens = Tokenizer::new(POSTGRES.sql_parser(), sql)
        .tokenize_with_location().map_err(|error| format!("Could not parse PostgreSQL index '{index_name}': {error}"))?;
    let mut tokens = all_tokens.iter().filter(|token| !matches!(token.token, Token::Whitespace(_))).collect::<Vec<_>>();
    let terminated = tokens.last().is_some_and(|token| token.token == Token::SemiColon);
    let semicolon = terminated.then(|| tokens.last().expect("terminating token").span.start);
    if terminated {
        tokens.pop();
    }
    if tokens.iter().any(|token| token.token == Token::SemiColon) {
        return Err(format!("PostgreSQL index '{index_name}' must contain exactly one statement."));
    }
    let keyword = |position: usize, expected| matches!(tokens.get(position).map(|token| &token.token), Some(Token::Word(word)) if word.quote_style.is_none() && word.keyword == expected);
    let ident = |position: usize| match tokens.get(position).map(|token| &token.token) {
        Some(Token::Word(word)) => Some(if word.quote_style.is_none() {
            word.value.to_ascii_lowercase()
        } else {
            word.value.clone()
        }),
        _ => None,
    };
    let mut position = 0;
    if !keyword(position, Keyword::CREATE) {
        return Err(format!("PostgreSQL index '{index_name}' must be a CREATE INDEX statement."));
    }
    position += 1;
    if keyword(position, Keyword::UNIQUE) {
        position += 1;
    }
    if !keyword(position, Keyword::INDEX) || ident(position + 1).as_deref() != Some(index_name)
        || !keyword(position + 2, Keyword::ON)
    {
        return Err(format!("PostgreSQL index '{index_name}' has an unexpected declaration."));
    }
    position += 3;
    if ident(position).as_deref() != view.schema_name.as_deref()
        || !tokens.get(position + 1).is_some_and(|token| token.token == Token::Period)
        || ident(position + 2).as_deref() != Some(view.name.as_str())
        || !keyword(position + 3, Keyword::USING)
        || ident(position + 4).is_none()
        || !tokens.get(position + 5).is_some_and(|token| token.token == Token::LParen)
    {
        return Err(format!(
            "PostgreSQL index '{index_name}' does not name its modeled materialized view '{}'.",
            crate::diagram::qualified_display_name(view.schema_name.as_deref(), &view.name)
        ));
    }
    let mut depth = 0usize;
    let mut insertion = None;
    for (index, token) in tokens.iter().enumerate() {
        match &token.token {
            Token::LParen => depth += 1,
            Token::RParen => {
                depth = depth.checked_sub(1).ok_or_else(|| format!("Unbalanced parentheses in PostgreSQL index '{index_name}'."))?;
            }
            Token::Word(word) if depth == 0 && word.quote_style.is_none() && word.keyword == Keyword::TABLESPACE => {
                return Err(format!("PostgreSQL index '{index_name}' has an unexpected embedded tablespace clause."));
            }
            Token::Word(word) if depth == 0 && word.quote_style.is_none() && word.keyword == Keyword::WHERE && insertion.is_none() => {
                insertion = Some(index);
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err(format!("Unbalanced parentheses in PostgreSQL index '{index_name}'."));
    }
    if let Some(tablespace) = tablespace {
        identifier(tablespace, POSTGRES)?;
        let quoted = crate::ddl::identifier_quoting::IdentifierQuoting::Always.quote(tablespace, POSTGRES);
        let at = match insertion.map(|index| tokens[index].span.start).or(semicolon) {
            Some(location) => view_sql::sql_location_offset(sql, location)?,
            None => sql.len(),
        };
        let result = format!("{}\nTABLESPACE {quoted}\n{}", &sql[..at], &sql[at..]);
        Ok(if terminated { result } else { format!("{}\n;", result.trim_end()) })
    } else if terminated {
        Ok(sql.trim_end().to_owned())
    } else {
        Ok(format!("{}\n;", sql.trim_end()))
    }
}

pub fn ordered(schema: &Schema) -> Result<Vec<&DatabaseView>, String> {
    let mut identities = HashMap::new();
    for (index, view) in schema.views.iter().enumerate() {
        if identities
            .insert((view.schema_name.as_deref(), view.name.as_str()), index)
            .is_some()
        {
            return Err(format!(
                "Duplicate PostgreSQL view '{}'.",
                view.qualified_name()
            ));
        }
    }
    for view in &schema.views {
        if view.schema_name.is_some() && identities.contains_key(&(None, view.name.as_str())) {
            return Err(format!(
                "Cannot order PostgreSQL view '{}': an unqualified view of the same name may use the same search-path schema.",
                view.qualified_name()
            ));
        }
    }
    let names = schema
        .views
        .iter()
        .map(|view| view.name.to_lowercase())
        .collect::<HashSet<_>>();
    let mut dependencies = Vec::new();
    let mut states = Vec::new();
    for view in &schema.views {
        let sql = view
            .definition
            .as_deref()
            .filter(|sql| !sql.trim().is_empty())
            .ok_or_else(|| {
                format!(
                    "The definition of PostgreSQL view '{}' is unavailable.",
                    view.qualified_name()
                )
            })?;
        let (query, materialized, populated) = parse(sql, &view.identity())?;
        states.push((materialized, populated));
        struct CteNames<'a>(&'a HashSet<String>);
        impl Visitor for CteNames<'_> {
            type Break = String;
            fn pre_visit_query(&mut self, query: &Query) -> ControlFlow<String> {
                if let Some(with) = &query.with {
                    if let Some(cte) = with
                        .cte_tables
                        .iter()
                        .find(|cte| self.0.contains(&cte.alias.name.value.to_lowercase()))
                    {
                        return ControlFlow::Break(format!(
                            "CTE '{}' may shadow a modeled view.",
                            cte.alias.name.value
                        ));
                    }
                }
                ControlFlow::Continue(())
            }
        }
        if let ControlFlow::Break(error) = query.visit(&mut CteNames(&names)) {
            return Err(format!(
                "Cannot order PostgreSQL view '{}': {error}",
                view.qualified_name()
            ));
        }
        let mut deps = HashSet::new();
        for parts in view_sql::postgres_query_references(&query).map_err(|error| {
            format!(
                "Cannot order PostgreSQL view '{}': {error}",
                view.qualified_name()
            )
        })? {
            match parts.as_slice() {
                [name] => {
                    deps.extend(
                        identities
                            .iter()
                            .filter_map(|((_, object), index)| (*object == name).then_some(*index)),
                    );
                }
                [namespace, name] => {
                    if let Some(index) = identities.get(&(Some(namespace.as_str()), name.as_str()))
                    {
                        deps.insert(*index);
                    }
                    if let Some(index) = identities.get(&(None, name.as_str())) {
                        deps.insert(*index);
                    }
                }
                _ => {
                    return Err(format!(
                        "Cannot order PostgreSQL view '{}': unsupported reference '{}'.",
                        view.qualified_name(),
                        parts.join(".")
                    ));
                }
            }
        }
        dependencies.push(deps);
    }
    let mut created = HashSet::new();
    let mut unscannable = HashSet::new();
    let mut result = Vec::new();
    while result.len() < schema.views.len() {
        let index = (0..schema.views.len())
            .find(|index| !created.contains(index) && dependencies[*index].is_subset(&created))
            .ok_or("PostgreSQL views have circular or ambiguous dependencies; their creation order cannot be determined.")?;
        let (materialized, populated) = states[index];
        let blocked = dependencies[index]
            .iter()
            .any(|dependency| unscannable.contains(dependency));
        if materialized && populated && blocked {
            return Err(format!(
                "Cannot populate PostgreSQL materialized view '{}': it depends on an unpopulated materialized view.",
                schema.views[index].qualified_name()
            ));
        }
        if (materialized && !populated) || (!materialized && blocked) {
            unscannable.insert(index);
        }
        created.insert(index);
        result.push(&schema.views[index]);
    }
    Ok(result)
}
