//! Table scripts for ClickHouse models and imported objects.
use crate::dbms::Dialect;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::diagram::models::Schema;

pub fn tables(
    schema: &Schema,
    selected: Option<u64>,
    quoting: IdentifierQuoting,
    dialect: &dyn Dialect,
) -> Result<String, String> {
    let tables: Vec<_> = schema
        .tables
        .iter()
        .filter(|table| selected.is_none_or(|id| id == table.id))
        .collect();
    if tables.is_empty() {
        return Err("The selected table no longer exists.".into());
    }
    if !schema.relationships.is_empty() {
        return Err("ClickHouse does not enforce foreign keys; remove relationships before generating executable DDL.".into());
    }
    let mut statements = Vec::new();
    for table in tables {
        if let Some(native) = &table.native {
            if schema.refresh_baseline.as_deref() != Some(schema.definition_key(true).as_str()) {
                return Err("Imported ClickHouse tables were edited; stored engine and sorting definitions cannot be rewritten safely.".into());
            }
            let sql = native
                .definition
                .as_deref()
                .filter(|sql| !sql.trim().is_empty())
                .filter(|_| native.dialect == "clickhouse")
                .ok_or("Missing ClickHouse table definition.")?;
            statements.push(format!("{};", sql.trim_end().trim_end_matches(';')));
        } else {
            let mut columns = Vec::new();
            for column in &table.columns {
                if column.primary_key {
                    return Err(format!(
                        "ClickHouse primary keys are not uniqueness constraints; choose a sorting key explicitly for '{}'.",
                        table.name
                    ));
                }
                let ty = dialect.type_declaration(column)?;
                let ty = if column.nullable && !ty.starts_with("Nullable(") {
                    format!("Nullable({ty})")
                } else {
                    ty
                };
                columns.push(format!("    {} {ty}", quoting.quote(&column.name, dialect)));
            }
            statements.push(format!(
                "CREATE TABLE {} (\n{}\n) ENGINE = MergeTree ORDER BY tuple();",
                quoting.quote(&table.name, dialect),
                columns.join(",\n")
            ));
        }
    }
    Ok(statements.join("\n\n"))
}
