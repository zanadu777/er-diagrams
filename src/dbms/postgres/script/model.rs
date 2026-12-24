//! CREATE script for modeled tables without imported PostgreSQL metadata.

use crate::dbms::postgres::POSTGRES;
use crate::dbms::postgres::dialect::table_name;
use crate::ddl::{
    Validated, identifier_quoting::IdentifierQuoting, type_declaration,
};

pub fn generate(model: &Validated<'_>, quoting: IdentifierQuoting) -> Result<String, String> {
    generate_selected(model, quoting, None)
}

pub fn generate_selected(
    model: &Validated<'_>,
    quoting: IdentifierQuoting,
    table_id: Option<u64>,
) -> Result<String, String> {
    let selected = |id: u64| table_id.is_none_or(|table_id| table_id == id);
    let quote = |name: &str| quoting.quote(name, POSTGRES);
    let mut statements = Vec::new();
    let mut schemas = Vec::new();
    for table in model
        .schema
        .tables
        .iter()
        .filter(|table| selected(table.id))
    {
        if let Some(schema) = table.schema_name.as_deref() {
            if schema != "public" && !schemas.contains(&schema) {
                schemas.push(schema);
            }
        }
    }
    for schema in schemas {
        statements.push(format!("CREATE SCHEMA IF NOT EXISTS {};", quote(schema)));
    }
    for table in model
        .schema
        .tables
        .iter()
        .filter(|table| selected(table.id))
    {
        let mut definitions = Vec::new();
        for column in &table.columns {
            let identity = super::identity_clause(table, column)?;
            definitions.push(format!(
                "    {} {} {}{}",
                quote(&column.name),
                quoting.format_type(&type_declaration(column, POSTGRES)?, POSTGRES)?,
                if column.nullable { "NULL" } else { "NOT NULL" },
                identity.map_or_else(String::new, |clause| format!(" {clause}"))
            ));
        }
        let keys: Vec<_> = table
            .columns
            .iter()
            .filter(|column| column.primary_key)
            .map(|column| quote(&column.name))
            .collect();
        if !keys.is_empty() {
            definitions.push(format!("    PRIMARY KEY ({})", keys.join(", ")));
        }
        if let Some(keys) = model.unique_keys.get(&table.id) {
            for key in keys {
                let columns = key
                    .iter()
                    .map(|id| {
                        quote(
                            &table
                                .columns
                                .iter()
                                .find(|column| column.id == *id)
                                .expect("validated key")
                                .name,
                        )
                    })
                    .collect::<Vec<_>>();
                definitions.push(format!("    UNIQUE ({})", columns.join(", ")));
            }
        }
        statements.push(format!(
            "CREATE TABLE {} (\n{}\n);",
            table_name(table, quoting)?,
            definitions.join(",\n")
        ));
    }
    for group in &model.foreign_keys {
        let (source_table, _, target_table, _) = model.resolve(group[0]);
        if !selected(source_table.id) {
            continue;
        }
        let sources = group
            .iter()
            .map(|link| quote(&model.resolve(link).1.name))
            .collect::<Vec<_>>();
        let targets = group
            .iter()
            .map(|link| quote(&model.resolve(link).3.name))
            .collect::<Vec<_>>();
        statements.push(format!(
            "ALTER TABLE {} ADD FOREIGN KEY ({}) REFERENCES {} ({});",
            table_name(source_table, quoting)?,
            sources.join(", "),
            table_name(target_table, quoting)?,
            targets.join(", ")
        ));
    }
    Ok(statements.join("\n\n"))
}
