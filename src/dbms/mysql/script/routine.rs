use crate::{
    ddl::{metadata::MySqlRoutine, object_script::ObjectScript},
    diagram::models::Schema,
};
use sqlparser::{keywords::Keyword, tokenizer::Token};

fn header_end(sql: &str, sql_mode: &str) -> Result<usize, String> {
    let mut chars = sql.char_indices().peekable();
    let mut quote = None;
    let backslash_escapes = !sql_mode
        .split(',')
        .any(|mode| mode == "NO_BACKSLASH_ESCAPES");
    while let Some((index, character)) = chars.next() {
        if let Some(delimiter) = quote {
            if character == delimiter {
                if chars.peek().is_some_and(|(_, next)| *next == delimiter) {
                    chars.next();
                } else {
                    quote = None;
                }
            } else if character == '\\' && delimiter != '`' && backslash_escapes {
                chars.next();
            }
        } else {
            match character {
                '`' | '\'' | '"' => quote = Some(character),
                '(' => return Ok(index),
                _ => {}
            }
        }
    }
    Err("Missing MySQL/MariaDB routine parameter list.".into())
}

fn statement(
    name: &str,
    schema: &str,
    sql: Option<&str>,
    context: Option<&MySqlRoutine>,
    unsupported: &[String],
    procedure: bool,
) -> Result<String, String> {
    if !unsupported.is_empty() || !schema.is_empty() {
        return Err(format!(
            "Routine '{name}' has unsupported metadata: {}.",
            unsupported.join("; ")
        ));
    }
    let sql = sql
        .filter(|sql| !sql.trim().is_empty())
        .ok_or_else(|| format!("The native definition of routine '{name}' is unavailable."))?;
    let context = context
        .ok_or_else(|| format!("Missing MySQL/MariaDB creation context for routine '{name}'."))?;
    // Only the native header is tokenized: the body can depend on stored SQL modes.
    let header_end = header_end(sql, &context.sql_mode)?;
    let tokens = super::super::import::metadata::clauses::tokens(&sql[..=header_end])?;
    let keyword = super::super::import::metadata::clauses::keyword;
    let kind = if procedure {
        Keyword::PROCEDURE
    } else {
        Keyword::FUNCTION
    };
    let start = tokens
        .iter()
        .position(|token| keyword(&token.token, kind))
        .ok_or_else(|| format!("Routine '{name}' has a mismatched native routine kind."))?;
    let identity = tokens.get(start + 1).map(|token| &token.token);
    let matches_name = match identity {
        Some(Token::Word(word)) => word.value == name,
        Some(Token::DoubleQuotedString(word)) => {
            word == name
                && context
                    .sql_mode
                    .split(',')
                    .any(|mode| mode == "ANSI_QUOTES")
        }
        _ => false,
    };
    let native_prefix = start == 1
        || (start == 6
            && matches!(&tokens[1].token, Token::Word(word) if word.value.eq_ignore_ascii_case("DEFINER") && word.quote_style.is_none())
            && tokens[2].token == Token::Eq
            && matches!(
                &tokens[3].token,
                Token::Word(_) | Token::SingleQuotedString(_) | Token::DoubleQuotedString(_)
            )
            && tokens[4].token.to_string() == "@"
            && matches!(
                &tokens[5].token,
                Token::Word(_) | Token::SingleQuotedString(_) | Token::DoubleQuotedString(_)
            ));
    if !tokens
        .first()
        .is_some_and(|token| keyword(&token.token, Keyword::CREATE))
        || !native_prefix
        || !matches_name
        || tokens.len() != start + 3
        || tokens
            .last()
            .is_none_or(|token| token.token != Token::LParen)
    {
        return Err(format!(
            "Routine '{name}' has an unsupported or inconsistent native header."
        ));
    }
    super::session::statement(
        sql,
        &context.sql_mode,
        &context.character_set_client,
        &context.collation_connection,
        &context.database_collation,
    )
}

pub fn generate(schema: &Schema, object: &ObjectScript) -> Result<String, String> {
    let (procedure, selected) = match object {
        ObjectScript::Procedure(name) => (true, Some(name.as_str())),
        ObjectScript::Procedures => (true, None),
        ObjectScript::Function(name) => (false, Some(name.as_str())),
        ObjectScript::Functions => (false, None),
        _ => return Err("Not a MySQL/MariaDB routine selection.".into()),
    };
    if schema.refresh_baseline.as_deref() != Some(schema.definition_key(true).as_str()) {
        return Err("Imported MySQL/MariaDB metadata has been edited; refresh it before scripting routines.".into());
    }
    let mut statements = Vec::new();
    let mut names = std::collections::HashSet::new();
    if procedure {
        let mut routines = schema
            .procedures
            .iter()
            .filter(|routine| selected.is_none_or(|name| routine.qualified_name() == name))
            .collect::<Vec<_>>();
        routines.sort_by_key(|routine| &routine.name);
        for routine in routines {
            if routine.startup || !names.insert(routine.name.to_ascii_lowercase()) {
                return Err("Duplicate or unsupported MySQL/MariaDB procedure metadata.".into());
            }
            statements.push(statement(
                &routine.name,
                &routine.schema,
                routine.sql.as_deref(),
                routine.mysql.as_ref(),
                &routine.unsupported,
                true,
            )?);
        }
    } else {
        let mut routines = schema
            .functions
            .iter()
            .filter(|routine| selected.is_none_or(|name| routine.qualified_name() == name))
            .collect::<Vec<_>>();
        routines.sort_by_key(|routine| &routine.name);
        for routine in routines {
            if routine.kind != "MYSQL_FUNCTION" || !names.insert(routine.name.to_ascii_lowercase())
            {
                return Err("Duplicate or unsupported MySQL/MariaDB function metadata.".into());
            }
            statements.push(statement(
                &routine.name,
                &routine.schema,
                routine.sql.as_deref(),
                routine.mysql.as_ref(),
                &routine.unsupported,
                false,
            )?);
        }
    }
    if statements.is_empty() {
        return Err("No matching imported MySQL/MariaDB routines are available.".into());
    }
    Ok(format!(
        "-- Selected routines must not exist; definer accounts and referenced objects must exist before execution.\n{}",
        super::session::batch(statements)
    ))
}
