//! CREATE script for modeled SQLite tables.

use crate::dbms::sqlite::SQLITE;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::{Validated, type_declaration};

pub fn generate(model: &Validated<'_>, quoting: IdentifierQuoting) -> Result<String, String> {
    generate_selected(model, quoting, None)
}

pub fn generate_selected(
    model: &Validated<'_>,
    quoting: IdentifierQuoting,
    table_id: Option<u64>,
) -> Result<String, String> {
    let quote = |name: &str| quoting.quote(name, SQLITE);
    let mut statements = Vec::new();
    for table in model
        .schema
        .tables
        .iter()
        .filter(|table| table_id.is_none_or(|id| table.id == id))
    {
        let mut definitions = Vec::new();
        for column in &table.columns {
            definitions.push(format!(
                "    {} {} {}",
                quote(&column.name),
                type_declaration(column, SQLITE)?,
                if column.nullable { "NULL" } else { "NOT NULL" }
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
        for group in model
            .foreign_keys
            .iter()
            .filter(|group| group[0].from_table == table.id)
        {
            let (_, _, target_table, _) = model.resolve(group[0]);
            let sources = group
                .iter()
                .map(|link| quote(&model.resolve(link).1.name))
                .collect::<Vec<_>>();
            let targets = group
                .iter()
                .map(|link| quote(&model.resolve(link).3.name))
                .collect::<Vec<_>>();
            definitions.push(format!(
                "    FOREIGN KEY ({}) REFERENCES {} ({})",
                sources.join(", "),
                quote(&target_table.name),
                targets.join(", ")
            ));
        }
        statements.push(format!(
            "CREATE TABLE {} (\n{}\n);",
            quote(&table.name),
            definitions.join(",\n")
        ));
    }
    Ok(statements.join("\n\n"))
}
