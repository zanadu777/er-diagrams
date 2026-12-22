use crate::{
    ddl::{Validated, identifier_quoting::IdentifierQuoting, type_declaration},
    diagram::{Table, models::Schema},
};

pub(super) fn generate(
    model: &Validated<'_>,
    quoting: IdentifierQuoting,
    selected: Option<u64>,
) -> Result<String, String> {
    let mut statements = Vec::new();
    for table in model
        .schema
        .tables
        .iter()
        .filter(|table| selected.is_none_or(|id| table.id == id))
    {
        validate_imported_table(model.schema, table)?;
        let mut definitions = Vec::new();
        for column in &table.columns {
            let mut definition = format!(
                "    {} {}",
                quote(quoting, &column.name),
                type_declaration(column, &super::GlueSql)?
            );
            if !column.nullable {
                definition.push_str(" NOT NULL");
            }
            if let Some(default) = gluesql_native(table)
                .and_then(|native| native.columns.get(&column.name))
                .and_then(|native| native.default.as_ref())
            {
                definition.push_str(" DEFAULT ");
                definition.push_str(&default.1);
            }
            definitions.push(definition);
        }

        let primary = table
            .columns
            .iter()
            .filter(|column| column.primary_key)
            .map(|column| quote(quoting, &column.name))
            .collect::<Vec<_>>();
        if !primary.is_empty() {
            definitions.push(format!("    PRIMARY KEY ({})", primary.join(", ")));
        }

        let mut unique_keys = gluesql_native(table)
            .map(|native| {
                native
                    .indexes
                    .iter()
                    .filter(|index| index.constraint && index.unique && !index.primary)
                    .map(|index| {
                        index
                            .columns
                            .iter()
                            .map(|(name, _)| name.clone())
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for key in model.unique_keys.get(&table.id).into_iter().flatten() {
            let columns = key
                .iter()
                .map(|id| {
                    table
                        .columns
                        .iter()
                        .find(|column| column.id == *id)
                        .map(|column| column.name.clone())
                        .ok_or_else(|| {
                            format!(
                                "Unique key references a missing column on '{}'.",
                                table.name
                            )
                        })
                })
                .collect::<Result<Vec<_>, _>>()?;
            if !unique_keys.iter().any(|existing| {
                let mut existing = existing.clone();
                let mut columns = columns.clone();
                existing.sort();
                columns.sort();
                existing == columns
            }) {
                unique_keys.push(columns);
            }
        }
        for key in unique_keys {
            if key.is_empty() {
                return Err(format!("Unique key on '{}' has no columns.", table.name));
            }
            let native = table.native.as_ref().and_then(|native| {
                native.indexes.iter().find(|index| {
                    index.constraint
                        && index.unique
                        && !index.primary
                        && index.columns.iter().map(|(name, _)| name).eq(key.iter())
                })
            });
            let constraint = native
                .filter(|index| !index.unnamed)
                .map(|index| format!("CONSTRAINT {} ", quote(quoting, &index.name)))
                .unwrap_or_default();
            definitions.push(format!(
                "    {constraint}UNIQUE ({})",
                key.iter()
                    .map(|name| quote(quoting, name))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }

        for group in model
            .foreign_keys
            .iter()
            .filter(|group| group[0].from_table == table.id)
        {
            let (_, _, target_table, _) = model.resolve(group[0]);
            let sources = group
                .iter()
                .map(|link| quote(quoting, &model.resolve(link).1.name))
                .collect::<Vec<_>>();
            let targets = group
                .iter()
                .map(|link| quote(quoting, &model.resolve(link).3.name))
                .collect::<Vec<_>>();
            let mut definition = String::new();
            if let Some(native) = imported_foreign_key(table, group[0]) {
                if !native.unnamed {
                    definition.push_str("CONSTRAINT ");
                    definition.push_str(&quote(quoting, &native.name));
                    definition.push(' ');
                }
            }
            definition.push_str(&format!(
                "FOREIGN KEY ({}) REFERENCES {} ({})",
                sources.join(", "),
                quote(quoting, &target_table.name),
                targets.join(", ")
            ));
            if let Some(native) = imported_foreign_key(table, group[0]) {
                append_action(&mut definition, "ON DELETE", &native.delete_action);
                append_action(&mut definition, "ON UPDATE", &native.update_action);
            }
            definitions.push(format!("    {definition}"));
        }

        statements.push(format!(
            "CREATE TABLE {} (\n{}\n);",
            quote(quoting, &table.name),
            definitions.join(",\n")
        ));
        if let Some(native) = gluesql_native(table) {
            if let Some(index) = native.indexes.iter().find(|index| !index.constraint) {
                return Err(format!(
                    "GlueSQL index '{}' on '{}' cannot be recreated with a reliable sort direction.",
                    index.name, table.name
                ));
            }
        }
    }
    Ok(statements.join("\n\n"))
}

fn validate_imported_table(schema: &Schema, table: &Table) -> Result<(), String> {
    let Some(native) = table
        .native
        .as_ref()
        .filter(|native| native.dialect == "gluesql")
    else {
        return Ok(());
    };
    if schema.refresh_baseline.as_deref() != Some(schema.definition_key(true).as_str()) {
        return Err(format!(
            "Imported GlueSQL table '{}' has been edited; its stored definitions cannot be scripted safely.",
            table.name
        ));
    }
    if !native.unsupported.is_empty() {
        return Err(format!(
            "Cannot faithfully script imported GlueSQL table '{}': {}.",
            table.name,
            native.unsupported.join("; ")
        ));
    }
    Ok(())
}

fn imported_foreign_key<'a>(
    table: &'a Table,
    link: &crate::diagram::Relationship,
) -> Option<&'a crate::ddl::metadata::ForeignKeyDefinition> {
    let group = link.foreign_key.as_ref()?;
    gluesql_native(table)?.foreign_keys.get(&group.group)
}

fn gluesql_native(table: &Table) -> Option<&crate::ddl::metadata::TableDefinition> {
    table
        .native
        .as_ref()
        .filter(|native| native.dialect == "gluesql")
}

fn append_action(definition: &mut String, keyword: &str, action: &str) {
    if !action.is_empty() && !action.eq_ignore_ascii_case("NO_ACTION") {
        definition.push(' ');
        definition.push_str(keyword);
        definition.push(' ');
        definition.push_str(&action.replace('_', " "));
    }
}

fn quote(quoting: IdentifierQuoting, name: &str) -> String {
    quoting.quote(name, &super::GlueSql)
}
