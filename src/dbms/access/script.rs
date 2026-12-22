use crate::dbms::{Dialect, access::Access};
use crate::ddl::Validated;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::diagram::{Table, models::Schema};

const ACCESS: Access = Access;

pub const TABLE_HEADER: &str =
    "-- Access tables, indexes and relationships only; no data or saved queries.";

pub fn tables(
    schema: &Schema,
    selected: Option<u64>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let mut validation_schema = schema.clone();
    validation_schema.relationships.retain(|link| {
        let imported_access_table = schema
            .tables
            .iter()
            .find(|table| table.id == link.from_table)
            .and_then(|table| table.native.as_ref())
            .is_some_and(|native| native.dialect == "access");
        !imported_access_table || link.foreign_key.is_some()
    });
    let model = Validated::new(&validation_schema, &ACCESS)?;
    let tables = schema
        .tables
        .iter()
        .filter(|table| selected.is_none_or(|id| id == table.id))
        .collect::<Vec<_>>();
    if tables.is_empty() {
        return Err("The selected table no longer exists.".into());
    }

    let has_imported = tables.iter().any(|table| table.native.is_some());
    if has_imported
        && schema.refresh_baseline.as_deref() != Some(schema.definition_key(true).as_str())
    {
        return Err(
            "Imported Access tables were edited; stored field, index and AutoNumber definitions cannot be rewritten safely."
                .into(),
        );
    }

    let mut statements = vec![TABLE_HEADER.to_owned()];
    for table in &tables {
        if let Some(native) = &table.native {
            if native.dialect != "access" {
                return Err(format!(
                    "Cannot script '{}' with foreign {} metadata.",
                    table.name, native.dialect
                ));
            }
            if !native.unsupported.is_empty() {
                return Err(format!(
                    "Cannot faithfully script '{}': {}.",
                    table.name,
                    native.unsupported.join("; ")
                ));
            }
            let definition = native
                .access_ddl
                .as_deref()
                .filter(|sql| !sql.trim().is_empty())
                .ok_or_else(|| format!("Missing Access table definition for '{}'.", table.name))?;
            statements.push(definition.trim().to_owned());
        } else {
            statements.push(create_modeled_table(&model, table, quoting)?);
        }
    }

    for group in &model.foreign_keys {
        let child_id = group[0].from_table;
        if !tables.iter().any(|table| table.id == child_id) {
            continue;
        }
        let child = model.tables[&child_id];
        let metadata = child.native.as_ref();
        let part = group[0].foreign_key.as_ref();
        if metadata.is_some_and(|native| native.dialect == "access") && part.is_none() {
            continue;
        }
        statements.push(foreign_key_statement(
            &model,
            group,
            part.map(|part| part.group.as_str()),
            metadata,
            quoting,
        )?);
    }

    Ok(statements.join("\n\n"))
}

fn create_modeled_table(
    model: &Validated<'_>,
    table: &Table,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let quote = |name: &str| quoting.quote(name, &ACCESS);
    let mut definitions = table
        .columns
        .iter()
        .map(|column| {
            let mut definition = format!(
                "    {} {}",
                quote(&column.name),
                ACCESS.type_declaration(column)?
            );
            if !column.nullable && !column.primary_key {
                definition.push_str(" NOT NULL");
            }
            Ok(definition)
        })
        .collect::<Result<Vec<_>, String>>()?;

    let primary = table
        .columns
        .iter()
        .filter(|column| column.primary_key)
        .map(|column| quote(&column.name))
        .collect::<Vec<_>>();
    if !primary.is_empty() {
        definitions.push(format!("    PRIMARY KEY ({})", primary.join(", ")));
    }

    if let Some(keys) = model.unique_keys.get(&table.id) {
        for key in keys {
            let columns = key
                .iter()
                .map(|id| {
                    table
                        .columns
                        .iter()
                        .find(|column| column.id == *id)
                        .map(|column| quote(&column.name))
                        .ok_or("Validated unique key references a missing column.")
                })
                .collect::<Result<Vec<_>, _>>()?;
            definitions.push(format!("    UNIQUE ({})", columns.join(", ")));
        }
    }

    Ok(format!(
        "CREATE TABLE {} (\n{}\n);",
        quote(&table.name),
        definitions.join(",\n")
    ))
}

fn foreign_key_statement(
    model: &Validated<'_>,
    group: &[&crate::diagram::Relationship],
    imported_name: Option<&str>,
    metadata: Option<&crate::ddl::metadata::TableDefinition>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let (child, _, parent, _) = model.resolve(group[0]);
    let quote = |name: &str| quoting.quote(name, &ACCESS);
    let child_columns = group
        .iter()
        .map(|link| {
            let (_, column, _, _) = model.resolve(link);
            quote(&column.name)
        })
        .collect::<Vec<_>>();
    let parent_columns = group
        .iter()
        .map(|link| {
            let (_, _, _, column) = model.resolve(link);
            quote(&column.name)
        })
        .collect::<Vec<_>>();

    let extra = imported_name.and_then(|name| metadata?.foreign_keys.get(name));
    let name = extra
        .map(|definition| definition.name.as_str())
        .or(imported_name);
    let constraint = name.map_or_else(String::new, |name| format!(" CONSTRAINT {}", quote(name)));
    let mut statement = format!(
        "ALTER TABLE {} ADD{constraint} FOREIGN KEY ({}) REFERENCES {} ({})",
        quote(&child.name),
        child_columns.join(", "),
        quote(&parent.name),
        parent_columns.join(", ")
    );
    if let Some(action) = extra
        .map(|definition| definition.update_action.as_str())
        .filter(|action| !action.is_empty())
    {
        statement.push_str(&format!("\n    ON UPDATE {action}"));
    }
    if let Some(action) = extra
        .map(|definition| definition.delete_action.as_str())
        .filter(|action| !action.is_empty())
    {
        statement.push_str(&format!("\n    ON DELETE {action}"));
    }
    statement.push(';');
    Ok(statement)
}
