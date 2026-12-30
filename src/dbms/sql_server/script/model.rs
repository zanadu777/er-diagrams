//! CREATE script for modeled tables without imported SQL Server metadata.

use crate::dbms::sql_server::SQL_SERVER;
use crate::dbms::sql_server::dialect::table_name;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::{Validated, type_declaration};

pub fn generate(model: &Validated<'_>, quoting: IdentifierQuoting) -> Result<String, String> {
    let quote = |name: &str| quoting.quote(name, SQL_SERVER);
    let table_name = |table: &crate::diagram::Table| table_name(table, quoting);
    let mut statements = Vec::new();
    let mut schemas = std::collections::BTreeSet::new();
    for table in &model.schema.tables {
        let parts = crate::ddl::table_parts(table, SQL_SERVER)?;
        if parts.len() == 2 && !parts[0].eq_ignore_ascii_case("dbo") {
            schemas.insert(parts[0].to_owned());
        }
    }
    for name in schemas {
        statements.push(format!(
            "IF SCHEMA_ID({}) IS NULL EXEC({});",
            super::table::literal(&name),
            super::table::literal(&format!("CREATE SCHEMA {}", quote(&name)))
        ));
    }
    for table in &model.schema.tables {
        let mut definitions = Vec::new();
        for column in &table.columns {
            definitions.push(format!(
                "    {} {} {}",
                quote(&column.name),
                quoting.format_type(&type_declaration(column, SQL_SERVER)?, SQL_SERVER)?,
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
        statements.push(format!(
            "CREATE TABLE {} (\n{}\n);",
            table_name(table)?,
            definitions.join(",\n")
        ));
    }
    for group in &model.foreign_keys {
        let (source_table, _, target_table, _) = model.resolve(group[0]);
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
            table_name(source_table)?,
            sources.join(", "),
            table_name(target_table)?,
            targets.join(", ")
        ));
    }
    Ok(statements.join("\n\n"))
}
