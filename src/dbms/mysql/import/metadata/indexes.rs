use crate::ddl::metadata::{IndexDefinition, TableDefinition};
use crate::import::csv::InferredTable;
use mysql_async::{Conn, prelude::Queryable};

pub(super) async fn read(
    conn: &mut Conn,
    database: &str,
    tables: &[InferredTable],
    definitions: &mut [TableDefinition],
) -> Result<(), String> {
    let rows: Vec<mysql_async::Row> = conn.exec(
        "SELECT TABLE_NAME,INDEX_NAME,NON_UNIQUE,INDEX_TYPE,COLUMN_NAME,COLLATION \
         FROM information_schema.STATISTICS WHERE TABLE_SCHEMA=? ORDER BY TABLE_NAME,INDEX_NAME,SEQ_IN_INDEX", (database,)).await
        .map_err(|e| format!("Could not read indexes: {e}"))?;
    for row in rows {
        let (table, name, non_unique, kind, column, order): (
            String,
            String,
            u64,
            String,
            Option<String>,
            Option<String>,
        ) = mysql_async::from_row_opt(row)
            .map_err(|e| format!("Unexpected index metadata: {e}"))?;
        let Some(index) = tables.iter().position(|candidate| candidate.name == table) else {
            continue;
        };
        let indexes = &mut definitions[index].indexes;
        let position = indexes
            .iter()
            .position(|item| item.name == name)
            .unwrap_or_else(|| {
                indexes.push(IndexDefinition {
                    name: name.clone(),
                    kind,
                    primary: name == "PRIMARY",
                    unique: non_unique == 0,
                    constraint: name == "PRIMARY",
                    ..Default::default()
                });
                indexes.len() - 1
            });
        indexes[position]
            .columns
            .push((column.unwrap_or_default(), order.as_deref() == Some("D")));
    }
    Ok(())
}
