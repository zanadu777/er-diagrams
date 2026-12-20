//! PostgreSQL index and index-backed constraint metadata.

use super::tables_filter;
use crate::dbms::postgres::import::{get, query};
use crate::dbms::postgres::script::index;
use crate::ddl::metadata::{IndexDefinition, TableDefinition};
use std::collections::HashMap;

pub fn indexes_sql() -> String {
    format!(
        "SELECT i.indrelid::int8, ic.relname::text, am.amname::text, i.indisprimary, i.indisunique, k.contype::text, \
        ARRAY(SELECT COALESCE(a.attname::text, '') FROM unnest(i.indkey::int2[]) WITH ORDINALITY u(attnum, ord) \
            LEFT JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = u.attnum AND u.attnum > 0 ORDER BY u.ord), \
        i.indoption::int2[], i.indnkeyatts::int4, pg_get_expr(i.indpred, i.indrelid), \
        CASE WHEN k.oid IS NULL THEN replace(pg_get_indexdef(i.indexrelid), ' ON ONLY ', ' ON ') \
            ELSE pg_get_constraintdef(k.oid) END \
        FROM pg_index i JOIN pg_class ic ON ic.oid = i.indexrelid JOIN pg_am am ON am.oid = ic.relam \
        JOIN pg_class c ON c.oid = i.indrelid JOIN pg_namespace n ON n.oid = c.relnamespace \
        LEFT JOIN pg_constraint k ON k.conindid = i.indexrelid AND k.conrelid = i.indrelid AND k.contype IN ('p', 'u', 'x') \
        WHERE {} ORDER BY 1, NOT i.indisprimary, k.oid IS NULL, 2",
        tables_filter()
    )
}

pub(super) async fn read(
    client: &tokio_postgres::Client,
    table_ids: &HashMap<i64, usize>,
    definitions: &mut [TableDefinition],
) -> Result<(), String> {
    for row in query(client, "indexes", &indexes_sql()).await? {
        let Some(&index) = table_ids.get(&get::<i64>(&row, 0)?) else {
            continue;
        };
        let constraint: Option<String> = get(&row, 5)?;
        let names: Vec<String> = get(&row, 6)?;
        let options: Vec<i16> = get(&row, 7)?;
        let key_count = usize::try_from(get::<i32>(&row, 8)?)
            .unwrap_or(0)
            .min(names.len());
        let mut item = IndexDefinition {
            name: get(&row, 1)?,
            kind: get(&row, 2)?,
            primary: get(&row, 3)?,
            constraint: constraint.is_some(),
            unique: get(&row, 4)?,
            columns: names[..key_count]
                .iter()
                .enumerate()
                .map(|(position, name)| {
                    (
                        name.clone(),
                        options.get(position).is_some_and(|option| option & 1 != 0),
                    )
                })
                .collect(),
            included: names[key_count..].to_vec(),
            filter: get(&row, 9)?,
            definition: get(&row, 10)?,
            ..Default::default()
        };
        item.custom = constraint.as_deref() == Some("x")
            || index::is_custom(&item, definitions[index].original_schema.as_deref(), &definitions[index].original_name);
        definitions[index].indexes.push(item);
    }
    Ok(())
}
