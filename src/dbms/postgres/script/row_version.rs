use crate::dbms::postgres::{POSTGRES, dialect::table_name};
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::diagram::models::Schema;

pub fn append(
    mut ddl: String,
    schema: &Schema,
    selected: Option<u64>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    for table in schema.tables.iter().filter(|table| selected.is_none_or(|id| id == table.id)) {
        if table.row_version_columns.is_empty() {
            continue;
        }
        let function = format!("__er_row_version_{}", table.id);
        let function = match &table.schema_name {
            Some(schema) => format!("{}.{}", quoting.quote(schema, POSTGRES), quoting.quote(&function, POSTGRES)),
            None => quoting.quote(&function, POSTGRES),
        };
        let trigger = quoting.quote("__er_row_version", POSTGRES);
        let mut insert = Vec::new();
        let mut update = Vec::new();
        for id in &table.row_version_columns {
            let column = table.columns.iter().find(|column| column.id == *id)
                .ok_or_else(|| format!("Table '{}' has a missing row version column.", table.name))?;
            let name = quoting.quote(&column.name, POSTGRES);
            insert.push(format!("    NEW.{name} := 1;"));
            update.push(format!("    NEW.{name} := OLD.{name} + 1;"));
        }
        let body = format!(
            "\nBEGIN\n  IF TG_OP = 'INSERT' THEN\n{}\n  ELSE\n{}\n  END IF;\n  RETURN NEW;\nEND;\n",
            insert.join("\n"), update.join("\n")
        );
        let mut delimiter = "$$".to_owned();
        let mut suffix = 0u64;
        while body.contains(&delimiter) {
            delimiter = format!("$er_row_version_{suffix}$");
            suffix += 1;
        }
        ddl.push_str(&format!(
            "\n\nCREATE FUNCTION {function}() RETURNS trigger LANGUAGE plpgsql AS {delimiter}{body}{delimiter};\n\nCREATE TRIGGER {trigger} BEFORE INSERT OR UPDATE ON {} FOR EACH ROW EXECUTE FUNCTION {function}();",
            table_name(table, quoting)?
        ));
    }
    Ok(ddl)
}
