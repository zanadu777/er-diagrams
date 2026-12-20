use super::table::literal;
use crate::dbms::sql_server::SQL_SERVER;
use crate::ddl::{identifier_quoting::IdentifierQuoting, metadata::ProcedureDefinition};
use crate::diagram::models::Schema;

pub fn generate(
    schema: &Schema,
    name: Option<&str>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let mut procedures = schema
        .procedures
        .iter()
        .filter(|procedure| name.is_none_or(|name| procedure.qualified_name() == name))
        .collect::<Vec<_>>();
    procedures.sort_by_cached_key(|procedure| procedure.qualified_name());
    if procedures.is_empty() {
        return Err(if name.is_some() { "The stored procedure no longer exists." } else {
            "No imported stored procedures are available. Refresh the database or model to load procedure metadata."
        }.into());
    }
    let statements = procedures
        .into_iter()
        .map(|procedure| statement(procedure, quoting))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!(
        "-- Selected stored procedures only; referenced objects, types and execution-context users must already exist.\n-- Procedure bodies are preserved inside dynamic SQL and are not checked by the local syntax checker.\n{}",
        statements.join("\n\n")
    ))
}

pub fn statement(
    procedure: &ProcedureDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let name = procedure.qualified_name();
    if procedure.schema.trim().is_empty() || procedure.name.trim().is_empty() {
        return Err("Imported stored procedure name is missing.".into());
    }
    if !procedure.unsupported.is_empty() {
        return Err(format!(
            "Cannot faithfully script stored procedure '{name}': {}.",
            procedure.unsupported.join("; ")
        ));
    }
    let sql = procedure.sql.as_ref().filter(|sql| !sql.trim().is_empty())
        .ok_or_else(|| format!("Stored procedure '{name}' is encrypted, CLR-based or inaccessible; a visible T-SQL definition and VIEW DEFINITION permission are required."))?;
    let definition = crate::dbms::sql_server::import::metadata::creation_definition(sql)
        .map_err(|error| format!("Stored procedure '{name}': {error}"))?;
    let definition = qualify_definition(&definition, procedure, quoting)?;
    let schema = quoting.quote(&procedure.schema, SQL_SERVER);
    let mut statement = format!(
        "IF SCHEMA_ID({}) IS NULL EXEC({});\nSET ANSI_NULLS {};\nSET QUOTED_IDENTIFIER {};\nEXEC({});\nSET ANSI_NULLS ON;\nSET QUOTED_IDENTIFIER ON;",
        literal(&procedure.schema),
        literal(&format!("CREATE SCHEMA {schema}")),
        if procedure.ansi { "ON" } else { "OFF" },
        if procedure.quoted { "ON" } else { "OFF" },
        literal(&definition)
    );
    if procedure.startup {
        let qualified = format!(
            "{}.{}",
            crate::dbms::sql_server::dialect::quote(&procedure.schema),
            crate::dbms::sql_server::dialect::quote(&procedure.name)
        );
        statement.push_str(&format!("\nEXEC sys.sp_procoption @ProcName = {}, @OptionName = N'startup', @OptionValue = N'on';", literal(&qualified)));
    }
    Ok(statement)
}

fn qualify_definition(
    sql: &str,
    procedure: &ProcedureDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    qualify_declaration(
        sql,
        &procedure.schema,
        &procedure.name,
        &["PROC", "PROCEDURE"],
        "Stored procedure",
        quoting,
    )
}

pub(super) fn qualify_declaration(
    sql: &str,
    object_schema: &str,
    object_name: &str,
    keywords: &[&str],
    label: &str,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    use sqlparser::{
        dialect::MsSqlDialect,
        tokenizer::{Token, Tokenizer},
    };
    let invalid = || {
        format!(
            "{label} '{object_schema}.{object_name}' has an unsupported or renamed declaration; update its stored definition before scripting."
        )
    };
    let tokens = Tokenizer::new(&MsSqlDialect {}, sql)
        .tokenize_with_location()
        .map_err(|_| invalid())?;
    let tokens = tokens
        .iter()
        .filter(|token| !matches!(token.token, Token::Whitespace(_)))
        .collect::<Vec<_>>();
    let word = |index: usize, expected: &str| {
        tokens.get(index).is_some_and(|token|
        matches!(&token.token, Token::Word(word) if word.quote_style.is_none() && word.value.eq_ignore_ascii_case(expected)))
    };
    if !word(0, "CREATE") {
        return Err(invalid());
    }
    let mut index = 1;
    if word(index, "OR") {
        if !word(index + 1, "ALTER") {
            return Err(invalid());
        }
        index += 2;
    }
    if !keywords.iter().any(|keyword| word(index, keyword)) {
        return Err(invalid());
    }
    index += 1;
    let first = tokens.get(index).ok_or_else(invalid)?;
    let Token::Word(first_name) = &first.token else {
        return Err(invalid());
    };
    let mut last = *first;
    if tokens
        .get(index + 1)
        .is_some_and(|token| token.token == Token::Period)
    {
        last = tokens.get(index + 2).copied().ok_or_else(invalid)?;
        let Token::Word(last_name) = &last.token else {
            return Err(invalid());
        };
        if first_name.value != object_schema || last_name.value != object_name {
            return Err(invalid());
        }
    } else if first_name.value != object_name {
        return Err(invalid());
    }
    // Qualifying an unqualified declaration avoids relying on the caller's default schema.
    let offset = |location: sqlparser::tokenizer::Location| {
        let mut line = 1;
        let mut column = 1;
        for (offset, ch) in sql.char_indices() {
            if line == location.line && column == location.column {
                return offset;
            }
            if ch == '\n' {
                line += 1;
                column = 1;
            } else {
                column += 1;
            }
        }
        sql.len()
    };
    let mut definition = sql.to_owned();
    definition.replace_range(
        offset(first.span.start)..offset(last.span.end),
        &format!(
            "{}.{}",
            quoting.quote(object_schema, SQL_SERVER),
            quoting.quote(object_name, SQL_SERVER)
        ),
    );
    if word(1, "OR") {
        definition.replace_range(
            offset(tokens[1].span.start)..offset(tokens[3].span.start),
            "",
        );
    }
    Ok(definition)
}
