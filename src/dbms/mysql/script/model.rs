use crate::dbms::Dialect;
use crate::ddl::{Validated, identifier_quoting::IdentifierQuoting, type_declaration};

pub fn generate(
    model: &Validated<'_>,
    quoting: IdentifierQuoting,
    dialect: &dyn Dialect,
    selected: Option<u64>,
) -> Result<String, String> {
    let quote = |name: &str| quoting.quote(name, dialect);
    let qualified_table = |table: &crate::diagram::Table| {
        crate::ddl::table_parts(table, dialect)
            .map(|parts| parts.into_iter().map(quote).collect::<Vec<_>>().join("."))
    };
    let mut statements = Vec::new();
    for table in model
        .schema
        .tables
        .iter()
        .filter(|table| selected.is_none_or(|id| id == table.id))
    {
        if table.native.is_some() {
            return Err(format!(
                "Imported MySQL/MariaDB table '{}' cannot yet be scripted without losing native metadata.",
                table.name
            ));
        }
        let mut columns = Vec::new();
        for column in &table.columns {
            columns.push(format!(
                "    {} {} {}{}",
                quote(&column.name),
                type_declaration(column, dialect)?,
                if column.nullable { "NULL" } else { "NOT NULL" },
                if table.row_version_columns.contains(&column.id) { " DEFAULT 1" } else { "" }
            ));
        }
        let keys = table
            .columns
            .iter()
            .filter(|c| c.primary_key)
            .map(|c| quote(&c.name))
            .collect::<Vec<_>>();
        if !keys.is_empty() {
            columns.push(format!("    PRIMARY KEY ({})", keys.join(", ")));
        }
        if let Some(keys) = model.unique_keys.get(&table.id) {
            for key in keys {
                let names = key
                    .iter()
                    .map(|id| {
                        quote(
                            &table
                                .columns
                                .iter()
                                .find(|c| c.id == *id)
                                .expect("validated key")
                                .name,
                        )
                    })
                    .collect::<Vec<_>>();
                columns.push(format!("    UNIQUE ({})", names.join(", ")));
            }
        }
        statements.push(format!(
            "CREATE TABLE {} (\n{}\n);",
            qualified_table(table)?,
            columns.join(",\n")
        ));
    }
    for group in &model.foreign_keys {
        let (source, _, target, _) = model.resolve(group[0]);
        if selected.is_some_and(|id| id != source.id) {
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
            qualified_table(source)?,
            sources.join(", "),
            qualified_table(target)?,
            targets.join(", ")
        ));
    }
    Ok(statements.join("\n\n"))
}
