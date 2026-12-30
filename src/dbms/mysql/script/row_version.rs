use crate::dbms::Dialect;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::diagram::models::Schema;

pub fn append(
    mut ddl: String,
    schema: &Schema,
    selected: Option<u64>,
    quoting: IdentifierQuoting,
    dialect: &dyn Dialect,
) -> Result<String, String> {
    let quote = |name: &str| quoting.quote(name, dialect);
    for table in schema.tables.iter().filter(|table| selected.is_none_or(|id| id == table.id)) {
        if table.row_version_columns.is_empty() {
            continue;
        }
        if table.native.is_some() {
            return Err(format!("Cannot safely add generated row version triggers to imported table '{}'.", table.name));
        }
        let target = crate::ddl::table_parts(table, dialect)?.into_iter().map(quote).collect::<Vec<_>>().join(".");
        let trigger_name = |event: &str| {
            let name = quote(&format!("__er_row_version_{event}_{}", table.id));
            table.schema_name.as_ref().map_or_else(|| name.clone(), |schema| format!("{}.{}", quote(schema), name))
        };
        let mut insert = Vec::new();
        let mut update = Vec::new();
        for id in &table.row_version_columns {
            let column = table.columns.iter().find(|column| column.id == *id)
                .ok_or_else(|| format!("Table '{}' has a missing row version column.", table.name))?;
            let name = quote(&column.name);
            insert.push(format!("NEW.{name} = 1"));
            update.push(format!("NEW.{name} = OLD.{name} + 1"));
        }
        ddl.push_str(&format!(
            "\n\nCREATE TRIGGER {} BEFORE INSERT ON {target} FOR EACH ROW SET {};\n\nCREATE TRIGGER {} BEFORE UPDATE ON {target} FOR EACH ROW SET {};",
            trigger_name("insert"), insert.join(", "), trigger_name("update"), update.join(", ")
        ));
    }
    Ok(ddl)
}
