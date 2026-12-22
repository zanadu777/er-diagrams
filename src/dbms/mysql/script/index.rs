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
    let (selected, name, keys_only) = match object {
        ObjectScript::Key(table, name) => (Some(*table), Some(name.as_str()), true),
        ObjectScript::Keys(table) => (*table, None, true),
        ObjectScript::Index(table, Some(name)) => (Some(*table), Some(name.as_str()), false),
        ObjectScript::Index(_, None) => {
            return Err("MySQL/MariaDB index scripting requires a named index.".into());
        }
        ObjectScript::Indexes(table) => (*table, None, false),
        _ => return Err("Not a MySQL/MariaDB index selection.".into()),
    };
    if let Some(id) = selected {
        object_script::find_table(schema, id)?;
    }
    if schema.refresh_baseline.as_deref() != Some(schema.definition_key(true).as_str()) {
        return Err(
            "Imported MySQL/MariaDB metadata has been edited; refresh it before scripting indexes."
                .into(),
        );
    }
    let mut statements = Vec::new();
    for table in schema
        .tables
        .iter()
        .filter(|table| selected.is_none_or(|id| table.id == id))
    {
        crate::ddl::identifier(&table.name, dialect)?;
        if let Some(schema) = &table.schema_name {
            crate::ddl::identifier(schema, dialect)?;
        }
        let metadata = table
            .native
            .as_ref()
            .filter(|metadata| metadata.dialect == "mysql")
            .ok_or_else(|| format!("Missing MySQL/MariaDB index metadata for '{}'.", table.name))?;
        let ddl = metadata
            .definition
            .as_deref()
            .ok_or("Missing native MySQL/MariaDB table DDL.")?;
        let mut seen = std::collections::HashSet::new();
        for index in metadata
            .indexes
            .iter()
            .filter(|index| name.is_none_or(|name| index.name == name))
            .filter(|index| !keys_only || index.primary || index.constraint)
        {
            if !seen.insert(&index.name) {
                return Err("Duplicate MySQL/MariaDB index metadata.".into());
            }
            let clause = crate::dbms::mysql::import::metadata::indexes::stored_index_clause(
                ddl,
                &index.name,
            )?;
            if index.definition.as_deref() != Some(clause.as_str()) {
                return Err(format!(
                    "Stored MySQL/MariaDB index '{}' has inconsistent native metadata.",
                    index.name
                ));
            }
            if keys_only {
                let tokens = crate::dbms::mysql::import::metadata::clauses::tokens(&clause)?;
                let offset = if tokens.first().is_some_and(|token| {
                    crate::dbms::mysql::import::metadata::clauses::keyword(
                        &token.token,
                        sqlparser::keywords::Keyword::CONSTRAINT,
                    )
                }) {
                    2
                } else {
                    0
                };
                let primary = tokens.get(offset).is_some_and(|token| {
                    crate::dbms::mysql::import::metadata::clauses::keyword(
                        &token.token,
                        sqlparser::keywords::Keyword::PRIMARY,
                    )
                });
                let unique = tokens.get(offset).is_some_and(|token| {
                    crate::dbms::mysql::import::metadata::clauses::keyword(
                        &token.token,
                        sqlparser::keywords::Keyword::UNIQUE,
                    )
                });
                if !(primary || unique)
                    || index.primary != primary
                    || !index.unique
                    || !index.constraint
                {
                    return Err(format!(
                        "Key '{}' has inconsistent native constraint metadata.",
                        index.name
                    ));
                }
            }
            let target = match &table.schema_name {
                Some(schema) => format!(
                    "{}.{}",
                    quoting.quote(schema, dialect),
                    quoting.quote(&table.name, dialect)
                ),
                None => quoting.quote(&table.name, dialect),
            };
            statements.push(format!("ALTER TABLE {target} ADD {clause};"));
        }
    }
    if statements.is_empty() {
        return Err(if keys_only {
            "No matching imported MySQL/MariaDB key constraints are available."
        } else {
            "No matching imported MySQL/MariaDB indexes are available."
        }
        .into());
    }
    Ok(format!(
        "-- Selected indexes/keys only; target tables and columns must already exist and selected objects must not exist. Referencing foreign keys must be handled separately.\n{}",
        statements.join("\n\n")
    ))
}
