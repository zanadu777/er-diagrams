use crate::{
    dbms::DatabaseSystem,
    ddl::{
        identifier_quoting::IdentifierQuoting,
        metadata::{MySqlTrigger, TriggerDefinition},
        object_script::{self, ObjectScript},
    },
    diagram::models::Schema,
};

fn settings(trigger: &TriggerDefinition) -> Result<&MySqlTrigger, String> {
    if trigger.disabled || !trigger.orders.is_empty() || !trigger.unsupported.is_empty() {
        return Err(format!(
            "Unsupported MySQL/MariaDB trigger settings for '{}'.",
            trigger.name
        ));
    }
    let settings = trigger.mysql.as_ref().ok_or_else(|| {
        format!(
            "Missing MySQL/MariaDB trigger context for '{}'.",
            trigger.name
        )
    })?;
    if !matches!(settings.timing.as_str(), "BEFORE" | "AFTER")
        || !matches!(settings.event.as_str(), "INSERT" | "UPDATE" | "DELETE")
        || settings.action_order == 0
        || settings.statement.trim().is_empty()
        || settings.character_set_client.is_empty()
        || settings.collation_connection.is_empty()
        || settings.database_collation.is_empty()
        || trigger.sql.as_ref().is_none_or(|sql| sql.trim().is_empty())
    {
        return Err(format!(
            "Invalid MySQL/MariaDB trigger metadata for '{}'.",
            trigger.name
        ));
    }
    if !matches!(
        settings.character_set_client.as_str(),
        "utf8" | "utf8mb3" | "utf8mb4"
    ) {
        return Err(format!(
            "Trigger '{}' uses client character set '{}'; only UTF-8 trigger scripting is supported.",
            trigger.name, settings.character_set_client
        ));
    }
    Ok(settings)
}

pub fn generate(
    schema: &Schema,
    object: &ObjectScript,
    _quoting: IdentifierQuoting,
    dialect: &dyn DatabaseSystem,
) -> Result<String, String> {
    let (selected, name) = match object {
        ObjectScript::Trigger(table, name) => (Some(*table), Some(name.as_str())),
        ObjectScript::Triggers(table) => (*table, None),
        _ => return Err("Not a MySQL/MariaDB trigger selection.".into()),
    };
    if let Some(id) = selected {
        object_script::find_table(schema, id)?;
    }
    if schema.refresh_baseline.as_deref() != Some(schema.definition_key(true).as_str()) {
        return Err("Imported MySQL/MariaDB metadata has been edited; refresh it before scripting triggers.".into());
    }
    let mut statements = Vec::new();
    let mut identities = std::collections::HashSet::new();
    for table in schema
        .tables
        .iter()
        .filter(|table| selected.is_none_or(|id| table.id == id))
    {
        let metadata = table
            .native
            .as_ref()
            .filter(|metadata| metadata.dialect == "mysql")
            .ok_or_else(|| {
                format!(
                    "Missing MySQL/MariaDB trigger metadata for '{}'.",
                    table.name
                )
            })?;
        let mut triggers = metadata.triggers.iter().collect::<Vec<_>>();
        for trigger in &triggers {
            settings(trigger)?;
            if !identities.insert(trigger.name.to_ascii_lowercase()) {
                return Err(format!(
                    "Duplicate MySQL/MariaDB trigger '{}'.",
                    trigger.name
                ));
            }
        }
        triggers.sort_by_key(|trigger| {
            let settings = trigger.mysql.as_ref().expect("validated trigger settings");
            (&settings.timing, &settings.event, settings.action_order)
        });
        for (index, trigger) in triggers.iter().enumerate() {
            let context = settings(trigger)?;
            let group: Vec<_> = triggers
                .iter()
                .filter(|other| {
                    let other = other.mysql.as_ref().expect("validated trigger settings");
                    other.timing == context.timing && other.event == context.event
                })
                .collect();
            if group.iter().enumerate().any(|(index, trigger)| {
                trigger
                    .mysql
                    .as_ref()
                    .expect("validated trigger settings")
                    .action_order
                    != index as u64 + 1
            }) {
                return Err("Missing or duplicate MySQL/MariaDB trigger action order.".into());
            }
            if name.is_some_and(|name| trigger.name != name) {
                continue;
            }
            if table.schema_name.is_some() {
                return Err("MySQL/MariaDB trigger scripting requires unqualified imported tables in the selected database.".into());
            }
            let sql = trigger
                .sql
                .as_deref()
                .expect("validated native trigger SQL")
                .trim_end()
                .trim_end_matches(';')
                .trim_end();
            let body = context
                .statement
                .trim_end()
                .trim_end_matches(';')
                .trim_end();
            let prefix = sql.strip_suffix(body).ok_or_else(|| {
                format!(
                    "Trigger '{}' has inconsistent native body metadata.",
                    trigger.name
                )
            })?;
            let tokens = crate::dbms::mysql::import::metadata::clauses::tokens(prefix)?;
            let start = tokens
                .iter()
                .position(|token| {
                    crate::dbms::mysql::import::metadata::clauses::keyword(
                        &token.token,
                        sqlparser::keywords::Keyword::TRIGGER,
                    )
                })
                .ok_or("Missing native CREATE TRIGGER header.")?;
            let expected = crate::dbms::mysql::import::metadata::clauses::tokens(&format!(
                "TRIGGER {} {} {} ON {} FOR EACH ROW",
                dialect.quote_identifier(&trigger.name),
                context.timing,
                context.event,
                dialect.quote_identifier(&table.name)
            ))?;
            if !tokens.first().is_some_and(|token| {
                crate::dbms::mysql::import::metadata::clauses::keyword(
                    &token.token,
                    sqlparser::keywords::Keyword::CREATE,
                )
            }) || tokens[..start].iter().any(|token| {
                crate::dbms::mysql::import::metadata::clauses::keyword(
                    &token.token,
                    sqlparser::keywords::Keyword::OR,
                )
            }) || tokens[..start]
                .iter()
                .any(|token| token.token == sqlparser::tokenizer::Token::SemiColon)
                || tokens.len() - start != expected.len()
                || tokens[start..]
                    .iter()
                    .zip(&expected)
                    .any(
                        |(actual, expected)| match (&actual.token, &expected.token) {
                            (
                                sqlparser::tokenizer::Token::Word(actual),
                                sqlparser::tokenizer::Token::Word(expected),
                            ) => {
                                if expected.quote_style.is_some() {
                                    actual.value != expected.value
                                } else {
                                    actual.quote_style.is_some()
                                        || !actual.value.eq_ignore_ascii_case(&expected.value)
                                }
                            }
                            (
                                sqlparser::tokenizer::Token::DoubleQuotedString(actual),
                                sqlparser::tokenizer::Token::Word(expected),
                            ) if expected.quote_style.is_some()
                                && context
                                    .sql_mode
                                    .split(',')
                                    .any(|mode| mode == "ANSI_QUOTES") =>
                            {
                                actual != &expected.value
                            }
                            (actual, expected) => actual != expected,
                        },
                    )
            {
                return Err(format!(
                    "Trigger '{}' has an unsupported or inconsistent native header.",
                    trigger.name
                ));
            }
            let ordering = if name.is_none() || group.len() == 1 {
                String::new()
            } else if context.action_order > 1 {
                format!(
                    " FOLLOWS {}",
                    dialect.quote_identifier(&triggers[index - 1].name)
                )
            } else {
                format!(" PRECEDES {}", dialect.quote_identifier(&group[1].name))
            };
            let sql = format!(
                "{}{}{}{}",
                prefix.trim_end(),
                ordering,
                &prefix[prefix.trim_end().len()..],
                body,
            );
            statements.push(super::session::statement(
                &sql,
                &context.sql_mode,
                &context.character_set_client,
                &context.collation_connection,
                &context.database_collation,
            )?);
        }
    }
    if statements.is_empty() {
        return Err("No matching imported MySQL/MariaDB triggers are available.".into());
    }
    Ok(format!(
        "-- Target tables and definer accounts must exist; selected triggers must not exist.\n\
         -- Individual ordered triggers require their adjacent trigger.\n{}",
        super::session::batch(statements)
    ))
}
