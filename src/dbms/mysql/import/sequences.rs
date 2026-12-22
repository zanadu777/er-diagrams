use crate::ddl::metadata::SequenceDefinition;
use mysql_async::{Conn, prelude::Queryable};
use sqlparser::tokenizer::{Token, TokenWithSpan};

fn word(token: &Token, expected: &str) -> bool {
    matches!(token, Token::Word(word) if word.quote_style.is_none() && word.value.eq_ignore_ascii_case(expected))
}

fn number(tokens: &[TokenWithSpan], index: &mut usize) -> Result<String, String> {
    let negative = tokens
        .get(*index)
        .is_some_and(|token| token.token == Token::Minus);
    if negative
        || tokens
            .get(*index)
            .is_some_and(|token| token.token == Token::Plus)
    {
        *index += 1;
    }
    let Some(Token::Number(value, false)) = tokens.get(*index).map(|token| &token.token) else {
        return Err("Missing integer in native MariaDB sequence definition.".into());
    };
    let value = format!("{}{value}", if negative { "-" } else { "" });
    let value = value
        .parse::<i128>()
        .map_err(|_| "Invalid MariaDB sequence integer.")?;
    *index += 1;
    Ok(value.to_string())
}

pub fn parse(sql: &str) -> Result<SequenceDefinition, String> {
    let sql = sql.trim().trim_end_matches(';').trim_end();
    let tokens = super::metadata::clauses::tokens(sql)?;
    if tokens.len() < 4
        || !word(&tokens[0].token, "CREATE")
        || !word(&tokens[1].token, "SEQUENCE")
        || tokens.iter().any(|token| token.token == Token::SemiColon)
    {
        return Err("Unsupported native MariaDB CREATE SEQUENCE header.".into());
    }
    let Some(Token::Word(name)) = tokens.get(2).map(|token| &token.token) else {
        return Err("Missing native MariaDB sequence identity.".into());
    };
    let mut result = SequenceDefinition {
        name: name.value.clone(),
        data_type: "bigint".into(),
        mariadb_definition: Some(sql.into()),
        ..Default::default()
    };
    let mut seen = std::collections::HashSet::new();
    let mut index = 3;
    while index < tokens.len() {
        let Token::Word(option) = &tokens[index].token else {
            return Err("Unsupported native MariaDB sequence option.".into());
        };
        let option = option.value.to_ascii_uppercase();
        if option == "ENGINE" {
            break;
        }
        if !seen.insert(option.clone()) {
            return Err("Duplicate native MariaDB sequence option.".into());
        }
        index += 1;
        match option.as_str() {
            "AS" => {
                let Some(Token::Word(data_type)) = tokens.get(index).map(|token| &token.token)
                else {
                    return Err("Missing native MariaDB sequence type.".into());
                };
                if !matches!(
                    data_type.value.to_ascii_lowercase().as_str(),
                    "tinyint" | "smallint" | "mediumint" | "int" | "integer" | "bigint"
                ) {
                    return Err("Unsupported MariaDB sequence type.".into());
                }
                result.data_type = data_type.value.to_ascii_lowercase();
                index += 1;
                if tokens
                    .get(index)
                    .is_some_and(|token| word(&token.token, "UNSIGNED"))
                {
                    result.data_type.push_str(" unsigned");
                    index += 1;
                }
            }
            "START" | "INCREMENT" | "MINVALUE" | "MAXVALUE" | "CACHE" => {
                if tokens.get(index).is_some_and(|token| {
                    word(&token.token, if option == "START" { "WITH" } else { "BY" })
                }) && matches!(option.as_str(), "START" | "INCREMENT")
                {
                    index += 1;
                }
                let value = number(&tokens, &mut index)?;
                match option.as_str() {
                    "START" => result.start = value,
                    "INCREMENT" => result.increment = value,
                    "MINVALUE" => result.minimum = value,
                    "MAXVALUE" => result.maximum = value,
                    "CACHE" => result.cache = Some(value),
                    _ => unreachable!(),
                }
            }
            "CYCLE" => result.cycle = true,
            "NOCYCLE" => result.cycle = false,
            "NOCACHE" => result.cache = None,
            _ => return Err(format!("Unsupported MariaDB sequence option '{option}'.")),
        }
    }
    if !["START", "INCREMENT", "MINVALUE", "MAXVALUE"]
        .iter()
        .all(|option| seen.contains(*option))
        || seen.contains("CYCLE") == seen.contains("NOCYCLE")
        || seen.contains("CACHE") == seen.contains("NOCACHE")
        || result
            .cache
            .as_ref()
            .is_some_and(|cache| cache.parse::<i128>().is_ok_and(|cache| cache < 0))
    {
        return Err("Incomplete or inconsistent native MariaDB sequence options.".into());
    }
    let minimum = result
        .minimum
        .parse::<i128>()
        .map_err(|_| "Invalid sequence minimum.")?;
    let maximum = result
        .maximum
        .parse::<i128>()
        .map_err(|_| "Invalid sequence maximum.")?;
    let start = result
        .start
        .parse::<i128>()
        .map_err(|_| "Invalid sequence start.")?;
    if minimum >= maximum || !(minimum..=maximum).contains(&start) {
        return Err("Invalid native MariaDB sequence bounds or start.".into());
    }
    Ok(result)
}

pub(super) async fn read(
    conn: &mut Conn,
    database: &str,
) -> Result<Vec<SequenceDefinition>, String> {
    let names: Vec<String> = conn.exec(
        "SELECT TABLE_NAME FROM information_schema.TABLES WHERE TABLE_SCHEMA=? AND TABLE_TYPE='SEQUENCE' ORDER BY TABLE_NAME",
        (database,),
    ).await.map_err(|error| format!("Could not read MariaDB sequences: {error}"))?;
    let mut sequences = Vec::new();
    for name in names {
        let row: mysql_async::Row = conn
            .query_first(format!(
                "SHOW CREATE SEQUENCE `{}`.`{}`",
                database.replace('`', "``"),
                name.replace('`', "``")
            ))
            .await
            .map_err(|error| format!("Could not read sequence '{name}': {error}"))?
            .ok_or_else(|| format!("Missing definition of sequence '{name}'."))?;
        let sql: String = row
            .get(1)
            .ok_or_else(|| format!("Missing CREATE SEQUENCE for '{name}'."))?;
        let sequence = parse(&sql)?;
        if sequence.name != name {
            return Err(format!(
                "Native MariaDB sequence '{name}' has a mismatched identity."
            ));
        }
        sequences.push(sequence);
    }
    Ok(sequences)
}
