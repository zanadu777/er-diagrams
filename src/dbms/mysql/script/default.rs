use crate::{
    dbms::DatabaseSystem,
    ddl::{
        identifier_quoting::IdentifierQuoting,
        object_script::{self, ObjectScript},
    },
    diagram::models::Schema,
};

pub fn generate(
    schema: &Schema,
    object: &ObjectScript,
    quoting: IdentifierQuoting,
    dialect: &dyn DatabaseSystem,
) -> Result<String, String> {
    let (selected, name) = match object {
        ObjectScript::Default(table, name) => (Some(*table), Some(name.as_str())),
        ObjectScript::Defaults(table) => (*table, None),
        _ => return Err("Not a MySQL/MariaDB default selection.".into()),
    };
    if let Some(id) = selected {
        object_script::find_table(schema, id)?;
    }
    if schema.refresh_baseline.as_deref() != Some(schema.definition_key(true).as_str()) {
        return Err("Imported MySQL/MariaDB metadata has been edited; refresh it before scripting defaults.".into());
    }
    let mut statements = Vec::new();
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
                    "Missing MySQL/MariaDB default metadata for '{}'.",
                    table.name
                )
            })?;
        let defaults = crate::dbms::mysql::import::metadata::clauses::stored_defaults(
            metadata
                .definition
                .as_deref()
                .ok_or("Missing native MySQL/MariaDB table DDL.")?,
        )?;
        let modeled = metadata
            .columns
            .iter()
            .filter_map(|(column, extra)| {
                extra
                    .default
                    .as_ref()
                    .map(|(name, expression)| (column, name, expression))
            })
            .collect::<Vec<_>>();
        if modeled.len() != defaults.len()
            || modeled.iter().any(|(column, name, expression)| {
                column != name
                    || !defaults.iter().any(|(native_column, native_expression)| {
                        native_column == *column && native_expression == *expression
                    })
            })
        {
            return Err(format!(
                "Table '{}' has inconsistent native default metadata.",
                table.name
            ));
        }
        let target = match &table.schema_name {
            Some(database) => format!(
                "{}.{}",
                quoting.quote(database, dialect),
                quoting.quote(&table.name, dialect)
            ),
            None => quoting.quote(&table.name, dialect),
        };
        for (column, expression) in defaults
            .into_iter()
            .filter(|(column, _)| name.is_none_or(|name| column == name))
        {
            if !table.columns.iter().any(|saved| saved.name == column) {
                return Err(format!(
                    "Default column '{column}' is missing from '{}'.",
                    table.name
                ));
            }
            let context = metadata.mysql_default_context.as_ref().ok_or(
                "Missing MySQL/MariaDB default-expression context; refresh the imported metadata.",
            )?;
            let temporal = !expression.starts_with('(')
                && [
                    "CURRENT_TIMESTAMP",
                    "CURRENT_DATE",
                    "CURRENT_TIME",
                    "LOCALTIME",
                    "LOCALTIMESTAMP",
                ]
                .iter()
                .any(|keyword| expression.to_ascii_uppercase().starts_with(keyword));
            let sql = if temporal {
                let ddl = metadata
                    .definition
                    .as_deref()
                    .ok_or("Missing native table DDL.")?;
                let mut clause = None;
                for candidate in crate::dbms::mysql::import::metadata::clauses::table_clauses(ddl)?
                {
                    let tokens = crate::dbms::mysql::import::metadata::clauses::tokens(candidate)?;
                    if matches!(tokens.first().map(|token| &token.token),
                        Some(sqlparser::tokenizer::Token::Word(word)) if word.quote_style == Some('`') && word.value == column)
                    {
                        if clause.replace(candidate).is_some() {
                            return Err("Duplicate native default column.".into());
                        }
                    }
                }
                // SET DEFAULT converts MySQL's special timestamp default into a
                // general expression default; retain the complete native column instead.
                format!(
                    "ALTER TABLE {target} MODIFY COLUMN {}",
                    clause.ok_or("Missing native default column.")?
                )
            } else {
                format!(
                    "ALTER TABLE {target} ALTER COLUMN {} SET DEFAULT {expression}",
                    quoting.quote(&column, dialect)
                )
            };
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
        return Err("No matching imported MySQL/MariaDB defaults are available.".into());
    }
    Ok(format!(
        "-- Target columns must retain their imported definitions. SET DEFAULT replaces existing defaults; special temporal defaults use the complete native column clause.\n{}",
        super::session::batch(statements)
    ))
}
