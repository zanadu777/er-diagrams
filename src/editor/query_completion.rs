use crate::dbms::Dialect;
use crate::diagram::models::Schema;
use eframe::egui;

pub const LIMIT: usize = 100;

#[derive(Debug)]
pub struct Token {
    pub text: String,
    pub start: usize,
    pub end: usize,
    pub identifier: bool,
    pub quoted: bool,
}

fn identifier_value(token: &Token, dialect: &dyn Dialect) -> String {
    if dialect.dbms() == crate::diagram::models::Dbms::PostgreSql && !token.quoted {
        token.text.to_ascii_lowercase()
    } else {
        token.text.clone()
    }
}

fn identifier_matches(value: &str, token: &Token, dialect: &dyn Dialect) -> bool {
    if dialect.dbms() == crate::diagram::models::Dbms::PostgreSql {
        value == identifier_value(token, dialect)
    } else {
        value.eq_ignore_ascii_case(&token.text)
    }
}

pub fn identifier_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '$' | '#' | '@')
}

// Keep byte offsets so that SQL containing non-ASCII names can be sliced safely.
pub fn tokens(sql: &str) -> (Vec<Token>, Vec<std::ops::Range<usize>>) {
    let mut tokens = Vec::new();
    let mut ignored = Vec::new();
    let mut i = 0;
    while i < sql.len() {
        let rest = &sql[i..];
        let ch = rest.chars().next().unwrap();
        if ch.is_whitespace() {
            i += ch.len_utf8();
            continue;
        }
        let start = i;
        if rest.starts_with("--") {
            i += rest.find('\n').unwrap_or(rest.len());
            ignored.push(start..i);
        } else if rest.starts_with("/*") {
            i += 2;
            let mut depth = 1;
            while i < sql.len() && depth > 0 {
                if sql[i..].starts_with("/*") {
                    depth += 1;
                    i += 2;
                } else if sql[i..].starts_with("*/") {
                    depth -= 1;
                    i += 2;
                } else {
                    i += sql[i..].chars().next().unwrap().len_utf8();
                }
            }
            ignored.push(start..i);
        } else if ch == '\'' {
            i += 1;
            while i < sql.len() {
                let c = sql[i..].chars().next().unwrap();
                i += c.len_utf8();
                if c == '\'' {
                    if sql[i..].starts_with('\'') {
                        i += 1;
                    } else {
                        break;
                    }
                }
            }
            ignored.push(start..i);
        } else if ch == '[' || ch == '"' {
            let close = if ch == '[' { ']' } else { '"' };
            i += ch.len_utf8();
            let mut text = String::new();
            while i < sql.len() {
                let c = sql[i..].chars().next().unwrap();
                i += c.len_utf8();
                if c == close {
                    if sql[i..].starts_with(close) {
                        text.push(close);
                        i += close.len_utf8();
                    } else {
                        break;
                    }
                } else {
                    text.push(c);
                }
            }
            tokens.push(Token {
                text,
                start,
                end: i,
                identifier: true,
                quoted: true,
            });
        } else if identifier_char(ch) {
            i += ch.len_utf8();
            while i < sql.len() {
                let c = sql[i..].chars().next().unwrap();
                if !identifier_char(c) {
                    break;
                }
                i += c.len_utf8();
            }
            tokens.push(Token {
                text: sql[start..i].to_owned(),
                start,
                end: i,
                identifier: true,
                quoted: false,
            });
        } else {
            i += ch.len_utf8();
            tokens.push(Token {
                text: ch.to_string(),
                start,
                end: i,
                identifier: false,
                quoted: false,
            });
        }
    }
    (tokens, ignored)
}

pub fn reserved_in(dialect: &dyn Dialect, name: &str) -> bool {
    crate::ddl::identifier_quoting::reserved(name, dialect)
}

pub fn format_name_in(dialect: &dyn Dialect, name: &str, wrap: bool) -> String {
    let quoting = if wrap {
        crate::ddl::identifier_quoting::IdentifierQuoting::Always
    } else {
        crate::ddl::identifier_quoting::IdentifierQuoting::WhenNeeded
    };
    quoting.quote(name, dialect)
}

fn table_components<'a>(table: &'a crate::diagram::Table, _dialect: &dyn Dialect) -> (Option<&'a str>, &'a str) {
    (table.schema_name.as_deref(), &table.name)
}

pub fn keyword(value: &str) -> bool {
    [
        "where", "join", "on", "inner", "left", "right", "full", "cross", "group", "order",
        "having", "union", "set", "values", "with", "select", "from", "as", "offset", "fetch",
    ]
    .iter()
    .any(|key| value.eq_ignore_ascii_case(key))
}

pub fn aliases<'a>(
    tokens: &[Token],
    schema: &'a Schema,
    before: usize,
    dialect: &dyn Dialect,
) -> Vec<(String, &'a crate::diagram::Table)> {
    let mut result = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        if token.start >= before
            || !(token.text.eq_ignore_ascii_case("from")
                || token.text.eq_ignore_ascii_case("join")
                || token.text.eq_ignore_ascii_case("update")
                || token.text.eq_ignore_ascii_case("into"))
        {
            continue;
        }
        let Some(first) = tokens.get(i + 1).filter(|t| t.identifier) else {
            continue;
        };
        let mut next = i + 2;
        let mut table_schema = None;
        let mut name = first;
        if tokens
            .get(next)
            .is_some_and(|t| !t.identifier && t.text == ".")
        {
            let Some(table) = tokens.get(next + 1).filter(|t| t.identifier) else {
                continue;
            };
            table_schema = Some(name);
            name = table;
            next += 2;
        }
        let matches: Vec<_> = schema
            .tables
            .iter()
            .filter(|table| {
                let (s, n) = table_components(table, dialect);
                identifier_matches(n, name, dialect)
                    && table_schema.is_none_or(|target| s.or_else(|| dialect.default_schema()).or_else(|| dialect.implicit_qualifier())
                        .is_some_and(|schema| identifier_matches(schema, target, dialect)))
            })
            .collect();
        if matches.len() != 1 {
            continue;
        }
        if tokens
            .get(next)
            .is_some_and(|t| t.text.eq_ignore_ascii_case("as"))
        {
            next += 1;
        }
        let alias = tokens
            .get(next)
            .filter(|t| t.identifier && (t.quoted || !keyword(&t.text)))
            .unwrap_or(name);
        result.push((identifier_value(alias, dialect), matches[0]));
    }
    result
}

pub fn casing_actions_in(
    dialect: &dyn Dialect,
    sql: &str,
    schemas: &[(&str, &str, &Schema)],
    database: &str,
) -> Vec<super::query_syntax::QuickAction> {
    let (all, _) = tokens(sql);
    let mut actions = Vec::new();
    let mut columns = Vec::new();
    for statement in all.split(|token| !token.identifier && token.text == ";") {
        casing_actions_for_statement(
            dialect,
            sql,
            statement,
            schemas,
            database,
            &mut actions,
            &mut columns,
        );
    }
    if let Some(action) = match_all_columns(sql, &columns) {
        actions.push(action);
    }
    actions.extend(columns);
    actions
}

pub fn match_all_columns(
    sql: &str,
    columns: &[super::query_syntax::QuickAction],
) -> Option<super::query_syntax::QuickAction> {
    if columns.len() < 2 {
        return None;
    }
    let mut ordered: Vec<_> = columns.iter().collect();
    ordered.sort_by_key(|action| action.range.start);
    let start = ordered.first()?.range.start;
    let end = ordered.last()?.range.end;
    let start_byte = sql.char_indices().nth(start).map_or(sql.len(), |(i, _)| i);
    let end_byte = sql.char_indices().nth(end).map_or(sql.len(), |(i, _)| i);
    let mut replacement = sql[start_byte..end_byte].to_owned();
    for action in ordered.into_iter().rev() {
        let relative = super::query_syntax::QuickAction {
            title: String::new(),
            range: action.range.start - start..action.range.end - start,
            replacement: action.replacement.clone(),
        };
        super::query_syntax::apply(&mut replacement, &relative);
    }
    Some(super::query_syntax::QuickAction {
        title: format!("Match all column casing ({} changes)", columns.len()),
        range: start..end,
        replacement,
    })
}

pub fn referenced_databases(sql: &str) -> Vec<String> {
    let (tokens, _) = tokens(sql);
    let mut result = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        if sql[token.start..token.end].starts_with(['[', '"'])
            || !["from", "join", "update", "into"]
                .iter()
                .any(|key| token.text.eq_ignore_ascii_case(key))
        {
            continue;
        }
        let Some(parts) = tokens.get(i + 1..i + 6) else {
            continue;
        };
        if !parts[0].identifier
            || parts[1].identifier
            || parts[1].text != "."
            || !parts[2].identifier
            || parts[3].identifier
            || parts[3].text != "."
            || !parts[4].identifier
            || tokens
                .get(i + 6)
                .is_some_and(|t| !t.identifier && t.text == ".")
        {
            continue;
        }
        if [0, 2, 4].iter().any(|&n| {
            let raw = &sql[parts[n].start..parts[n].end];
            raw.starts_with('[') && !raw.ends_with(']')
                || raw.starts_with('"') && !raw.ends_with('"')
        }) {
            continue;
        }
        if !result.contains(&parts[0].text) {
            result.push(parts[0].text.clone());
        }
    }
    result
}

pub fn casing_actions_for_statement(
    dialect: &dyn Dialect,
    sql: &str,
    tokens: &[Token],
    schemas: &[(&str, &str, &Schema)],
    database: &str,
    actions: &mut Vec<super::query_syntax::QuickAction>,
    columns: &mut Vec<super::query_syntax::QuickAction>,
) {
    // The lightweight resolver cannot safely resolve nested scopes or CTEs.
    let is_word = |token: &Token, word: &str| {
        !sql[token.start..token.end].starts_with(['[', '"'])
            && token.text.eq_ignore_ascii_case(word)
    };
    if tokens.iter().filter(|t| is_word(t, "select")).count() > 1
        || tokens.first().is_some_and(|t| is_word(t, "with"))
    {
        return;
    }
    let (mut depth, mut in_from) = (0usize, false);
    for token in tokens {
        if token.identifier {
            if depth == 0 && is_word(token, "from") {
                in_from = true;
            }
            if depth == 0
                && [
                    "where", "group", "order", "having", "union", "set", "values",
                ]
                .iter()
                .any(|key| is_word(token, key))
            {
                in_from = false;
            }
            continue;
        }
        match token.text.as_str() {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            "," if depth == 0 && in_from => return,
            _ => {}
        }
    }

    let mut tables = Vec::new();
    let mut declarations = vec![false; tokens.len()];
    let mut unresolved = false;
    for i in 0..tokens.len() {
        if !["from", "join", "update", "into"]
            .iter()
            .any(|key| is_word(&tokens[i], key))
        {
            continue;
        }
        let mut parts = Vec::new();
        let mut next = i + 1;
        while tokens.get(next).is_some_and(|t| t.identifier) {
            parts.push(next);
            next += 1;
            if tokens.get(next).is_some_and(|t| t.text == ".") {
                next += 1;
            } else {
                break;
            }
        }
        if parts.is_empty() || parts.len() > 3 {
            unresolved = true;
            continue;
        }
        for &part in &parts {
            declarations[part] = true;
        }
        let name = &tokens[*parts.last().unwrap()].text;
        let schema_part = (parts.len() >= 2).then(|| &tokens[parts[parts.len() - 2]].text);
        let db_part = (parts.len() == 3).then(|| &tokens[parts[0]].text);
        let requested_db = db_part.map_or(database, |db| db.as_str());
        let matching_schemas: Vec<_> = schemas
            .iter()
            .filter(|(lookup, _, _)| *lookup == requested_db)
            .collect();
        if matching_schemas.len() != 1 {
            unresolved = true;
            continue;
        }
        let (_, actual_db, schema) = *matching_schemas[0];
        let matches: Vec<_> = schema
            .tables
            .iter()
            .filter(|table| {
                let (s, n) = table_components(table, dialect);
                same_case_insensitive(n, name)
                    && schema_part.is_none_or(|target| s.or_else(|| dialect.default_schema()).or_else(|| dialect.implicit_qualifier())
                        .is_some_and(|schema| same_case_insensitive(schema, target)))
            })
            .collect();
        if matches.len() != 1 {
            unresolved = true;
            continue;
        }
        let table = matches[0];
        let (table_schema, table_name) = table_components(table, dialect);
        if db_part.is_some() {
            add_casing_action(
                dialect,
                sql,
                &tokens[parts[0]],
                &[actual_db],
                "database",
                actions,
            );
        }
        if let (true, Some(table_schema)) = (parts.len() >= 2, table_schema.or_else(|| dialect.default_schema()).or_else(|| dialect.implicit_qualifier())) {
            add_casing_action(
                dialect,
                sql,
                &tokens[parts[parts.len() - 2]],
                &[table_schema],
                "schema",
                actions,
            );
        }
        add_casing_action(
            dialect,
            sql,
            &tokens[*parts.last().unwrap()],
            &[table_name],
            "table",
            actions,
        );
        if tokens.get(next).is_some_and(|t| is_word(t, "as")) {
            next += 1;
        }
        let alias = tokens.get(next).filter(|t| {
            t.identifier
                && (!reserved_in(dialect, &t.text) && !keyword(&t.text)
                    || sql[t.start..t.end].starts_with(['[', '"']))
        });
        if alias.is_some() {
            declarations[next] = true;
        }
        tables.push((alias.map_or(name.as_str(), |t| t.text.as_str()), table));
    }

    // Do not mistake explicitly named output aliases for column references.
    let output_aliases: Vec<_> = tokens
        .windows(2)
        .filter(|pair| is_word(&pair[0], "as") && pair[1].identifier)
        .map(|pair| pair[1].text.as_str())
        .collect();
    for (i, token) in tokens.iter().enumerate() {
        if !token.identifier
            || declarations[i]
            || token.text.starts_with('@')
            || token.text.starts_with('#')
            || sql[token.start..token.end].starts_with(|c: char| c.is_ascii_digit())
            || sql[token.end..].starts_with('\'')
            || (sql[token.start..token.end]
                .chars()
                .next()
                .is_some_and(|c| c != '[' && c != '"')
                && reserved_in(dialect, &token.text))
            || output_aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(&token.text))
            || tokens
                .get(i + 1)
                .is_some_and(|t| !t.identifier && (t.text == "." || t.text == "("))
            || i > 0 && is_word(&tokens[i - 1], "as")
        {
            continue;
        }
        let candidates: Vec<&str> =
            if i >= 2 && !tokens[i - 1].identifier && tokens[i - 1].text == "." {
                let qualifier = &tokens[i - 2].text;
                let matches: Vec<_> = tables
                    .iter()
                    .filter(|(alias, _)| same_case_insensitive(alias, qualifier))
                    .collect();
                if matches.len() != 1 {
                    continue;
                }
                matches[0]
                    .1
                    .columns
                    .iter()
                    .map(|column| column.name.as_str())
                    .collect()
            } else {
                if unresolved {
                    continue;
                }
                tables
                    .iter()
                    .flat_map(|(_, table)| table.columns.iter().map(|column| column.name.as_str()))
                    .collect()
            };
        add_casing_action(dialect, sql, token, &candidates, "column", columns);
    }
}

pub fn add_casing_action(
    dialect: &dyn Dialect,
    sql: &str,
    token: &Token,
    candidates: &[&str],
    kind: &str,
    actions: &mut Vec<super::query_syntax::QuickAction>,
) {
    let matches: Vec<_> = candidates
        .iter()
        .filter(|name| same_case_insensitive(name, &token.text))
        .collect();
    if matches.len() != 1 || *matches[0] == token.text {
        return;
    }
    let name = *matches[0];
    let original = &sql[token.start..token.end];
    // Keep the identifier's existing quote style.
    let replacement = if original.starts_with('[') {
        format!("[{}]", name.replace(']', "]]"))
    } else if original.starts_with('"') {
        format!("\"{}\"", name.replace('"', "\"\""))
    } else if dialect.unquoted_identifier_case_fold().is_some() {
        format_name_in(dialect, name, false)
    } else {
        name.to_owned()
    };
    actions.push(super::query_syntax::QuickAction {
        title: format!("Match {kind} casing: '{}' -> '{}'", token.text, name),
        range: sql[..token.start].chars().count()..sql[..token.end].chars().count(),
        replacement,
    });
}

pub fn same_case_insensitive(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

pub fn suggestions_in(
    dialect: &dyn Dialect,
    query: &egui::CompletionQuery<'_>,
    schema: &Schema,
    database: &str,
    wrap_names: bool,
) -> Vec<egui::Suggestion> {
    let start = query
        .text
        .char_indices()
        .nth(query.word_range.start.0)
        .map_or(query.text.len(), |(i, _)| i);
    let end = query
        .text
        .char_indices()
        .nth(query.word_range.end.0)
        .map_or(query.text.len(), |(i, _)| i);
    if query.text[end..]
        .chars()
        .next()
        .is_some_and(identifier_char)
    {
        return Vec::new();
    }
    let (_, ignored) = tokens(query.text);
    if ignored
        .iter()
        .any(|range| range.start < end && end <= range.end)
    {
        return Vec::new();
    }
    let prefix = query
        .word
        .strip_prefix('[')
        .or_else(|| query.word.strip_prefix('"'))
        .unwrap_or(query.word);
    let wrap_names = wrap_names || query.word.starts_with('[') || query.word.starts_with('"');
    let format = |name: &str| format_name_in(dialect, name, wrap_names);
    if prefix.contains(']') || prefix.contains('"') {
        return Vec::new();
    }
    if query.word.starts_with('[') && query.text[end..].starts_with(']')
        || query.word.starts_with('"') && query.text[end..].starts_with('"')
    {
        return Vec::new();
    }
    // An unfinished quoted identifier must not swallow the rest of the statement.
    let mut parse_text = query.text.to_owned();
    parse_text.replace_range(start..end, &" ".repeat(end - start));
    let (all, _) = tokens(&parse_text);
    let statement_start = all
        .iter()
        .filter(|t| t.text == ";" && t.end <= start)
        .map(|t| t.end)
        .last()
        .unwrap_or(0);
    let statement_end = all
        .iter()
        .find(|t| t.text == ";" && t.start >= end)
        .map_or(query.text.len(), |t| t.start);
    let statement: Vec<_> = all
        .into_iter()
        .filter(|t| t.start >= statement_start && t.end <= statement_end)
        .collect();
    let before: Vec<_> = statement.iter().filter(|t| t.end <= start).collect();
    let qualifier = before
        .last()
        .filter(|t| t.text == ".")
        .and_then(|_| before.iter().rev().nth(1))
        .filter(|t| t.identifier);
    let database_qualifier = before
        .iter()
        .rev()
        .nth(2)
        .filter(|t| t.text == ".")
        .and_then(|_| before.iter().rev().nth(3))
        .filter(|t| t.identifier)
        .map(|t| t.text.as_str());
    if prefix.is_empty() && qualifier.is_none() {
        return Vec::new();
    }
    let prefix = prefix.to_lowercase();
    let mut candidates: Vec<(String, String)> = Vec::new();
    let is_table_context = before.last().is_some_and(|t| {
        ["from", "join", "update", "into"]
            .iter()
            .any(|k| t.text.eq_ignore_ascii_case(k))
    });
    let refs = aliases(&statement, schema, statement_end, dialect);
    if let Some(qualifier) = qualifier {
        let matched: Vec<_> = refs
            .iter()
            .filter(|(alias, _)| identifier_matches(alias, qualifier, dialect))
            .collect();
        if matched.len() == 1 && database_qualifier.is_none() {
            for col in &matched[0].1.columns {
                if col.name.to_lowercase().starts_with(&prefix) {
                    candidates.push((format(&col.name), format!("column · {}", matched[0].1.name)));
                }
            }
        } else if identifier_matches(database, qualifier, dialect) && database_qualifier.is_none() {
            for table in &schema.tables {
                if let (Some(s), _) = table_components(table, dialect) {
                    if s.to_lowercase().starts_with(&prefix) {
                        candidates.push((format(s), "schema".into()));
                    }
                }
            }
        } else if matched.is_empty()
            && database_qualifier.is_none_or(|name| name.eq_ignore_ascii_case(database))
        {
            for table in &schema.tables {
                if let (Some(s), name) = table_components(table, dialect) {
                    if identifier_matches(s, qualifier, dialect) && name.to_lowercase().starts_with(&prefix)
                    {
                        candidates.push((format(name), format!("table · {s}")));
                    }
                }
            }
        }
    } else {
        if !database.is_empty() && database.to_lowercase().starts_with(&prefix) {
            candidates.push((format(database), "database".into()));
        }
        for table in &schema.tables {
            if let (Some(s), _) = table_components(table, dialect) {
                if s.to_lowercase().starts_with(&prefix) {
                    candidates.push((format(s), "schema".into()));
                }
            }
        }
        for table in &schema.tables {
            let (schema, name) = table_components(table, dialect);
            if name.to_lowercase().starts_with(&prefix) {
                let name = match schema {
                    Some(schema) => format!("{}.{}", format(schema), format(name)),
                    None => format(name),
                };
                candidates.push((name, "table".into()));
            }
        }
        if !is_table_context {
            for (_, table) in &refs {
                for col in &table.columns {
                    if col.name.to_lowercase().starts_with(&prefix) {
                        candidates.push((format(&col.name), format!("column · {}", table.name)));
                    }
                }
            }
        }
    }
    candidates.sort_by_cached_key(|(name, desc)| (name.to_lowercase(), desc.to_lowercase()));
    candidates.dedup();
    candidates
        .into_iter()
        .take(LIMIT)
        .map(|(name, desc)| egui::Suggestion::new(name).description(desc))
        .collect()
}

pub fn boundary(ch: char) -> bool {
    !identifier_char(ch) && ch != '[' && ch != '"'
}
