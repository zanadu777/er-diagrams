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
    let (selected, name, foreign_key) = match object {
        ObjectScript::Check(table, name) => (Some(*table), Some(name.as_str()), false),
        ObjectScript::Checks(table) => (*table, None, false),
        ObjectScript::ForeignKey(table, name) => (Some(*table), Some(name.as_str()), true),
        ObjectScript::ForeignKeys(table) => (*table, None, true),
        _ => return Err("Not a MySQL/MariaDB constraint selection.".into()),
    };
    if let Some(id) = selected {
        object_script::find_table(schema, id)?;
    }
    if schema.refresh_baseline.as_deref() != Some(schema.definition_key(true).as_str()) {
        return Err("Imported MySQL/MariaDB metadata has been edited; refresh it before scripting constraints.".into());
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
            .ok_or_else(|| {
                format!(
                    "Missing MySQL/MariaDB constraint metadata for '{}'.",
                    table.name
                )
            })?;
        let ddl = metadata
            .definition
            .as_deref()
            .ok_or("Missing native MySQL/MariaDB table DDL.")?;
        let names: Vec<_> = if foreign_key {
            metadata
                .foreign_keys
                .values()
                .map(|key| key.name.as_str())
                .collect()
        } else {
            metadata
                .checks
                .iter()
                .map(|check| check.name.as_str())
                .collect()
        };
        let mut seen = std::collections::HashSet::new();
        for constraint in names
            .into_iter()
            .filter(|constraint| name.is_none_or(|name| *constraint == name))
        {
            if !seen.insert(constraint) {
                return Err("Duplicate MySQL/MariaDB constraint metadata.".into());
            }
            let clause = crate::dbms::mysql::import::metadata::clauses::stored_constraint_clause(
                ddl,
                constraint,
                foreign_key,
            )?;
            if !foreign_key {
                let (expression, disabled) =
                    crate::dbms::mysql::import::metadata::clauses::check_expression(&clause)?;
                let check = metadata
                    .checks
                    .iter()
                    .find(|check| check.name == constraint)
                    .expect("selected check");
                if check.expression != expression || check.disabled != disabled {
                    return Err(format!(
                        "MySQL/MariaDB check '{constraint}' has inconsistent native metadata."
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
        return Err("No matching imported MySQL/MariaDB constraints are available.".into());
    }
    Ok(format!(
        "-- Selected constraints only; target tables and referenced keys must exist and selected constraints must not exist.\n{}",
        statements.join("\n\n")
    ))
}
