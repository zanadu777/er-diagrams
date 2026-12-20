use super::parse::{self, ParsedTable};
use super::{Column, generated_name, rows, same, take_name};
use crate::ddl::metadata::{IndexDefinition, TableDefinition};
use rusqlite::Connection;

/// Indexes, with the primary key first and UNIQUE constraints marked as constraints.
pub(super) fn read(
    connection: &Connection,
    table: &str,
    columns: &[Column],
    parsed: &ParsedTable,
    definition: &mut TableDefinition,
) -> Result<(), String> {
    let list = rows(
        connection,
        "SELECT name, \"unique\", origin, partial FROM pragma_index_list(?1) ORDER BY seq",
        table,
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, bool>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, bool>(3)?,
            ))
        },
    )?;
    let mut keys = list.iter().map(|(index, ..)| rows(connection,
        "SELECT cid, name, \"desc\", coll FROM pragma_index_xinfo(?1) WHERE key = 1 ORDER BY seqno", index,
        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?, row.get::<_, bool>(2)?, row.get::<_, Option<String>>(3)?))))
        .collect::<Result<Vec<_>, _>>()?.into_iter();
    let mut primary = columns
        .iter()
        .filter(|column| column.primary > 0)
        .collect::<Vec<_>>();
    primary.sort_by_key(|column| column.primary);
    let mut uniques = parsed.uniques.clone();
    for column in &parsed.columns {
        uniques.extend(
            column
                .unique_names
                .iter()
                .map(|name| (name.clone(), vec![column.name.clone()])),
        );
    }
    let collation = |column: &str| {
        parsed
            .columns
            .iter()
            .find(|parsed| parsed.name.eq_ignore_ascii_case(column))
            .and_then(|parsed| parsed.collation.as_deref())
            .map_or("BINARY".to_owned(), parse::unquote)
    };
    let mut entries = Vec::new();
    let mut primary_order = None;
    let mut unnamed = 0;
    for (name, unique, origin, partial) in &list {
        let key = keys.next().unwrap_or_default();
        let mut custom = false;
        let index_columns = key
            .iter()
            .map(|(cid, column, descending, coll)| {
                let column = column.clone().filter(|_| *cid >= 0).unwrap_or_else(|| {
                    custom = true;
                    String::new()
                });
                if !column.is_empty()
                    && !coll
                        .as_deref()
                        .unwrap_or("BINARY")
                        .eq_ignore_ascii_case(&collation(&column))
                {
                    custom = true;
                }
                (column, *descending)
            })
            .collect::<Vec<_>>();
        match origin.as_str() {
            "pk" => primary_order = Some(index_columns),
            "u" => {
                let names = index_columns
                    .iter()
                    .map(|(column, _)| column.clone())
                    .collect::<Vec<_>>();
                let declared = take_name(&mut uniques, |columns| same(columns, &names)).flatten();
                let name = declared.clone().unwrap_or_else(|| {
                    unnamed += 1;
                    generated_name("UQ", table, unnamed)
                });
                entries.push(IndexDefinition {
                    name,
                    constraint: true,
                    unique: true,
                    columns: index_columns,
                    unnamed: declared.is_none(),
                    custom,
                    ..Default::default()
                });
            }
            _ => {
                let sql = connection
                    .query_row(
                        "SELECT sql FROM sqlite_schema WHERE type = 'index' AND name = ?1",
                        [name],
                        |row| row.get::<_, Option<String>>(0),
                    )
                    .map_err(|error| error.to_string())?;
                let filter = if *partial {
                    Some(
                        sql.as_deref()
                            .and_then(parse::index_filter)
                            .ok_or_else(|| {
                                format!("the filter of partial index '{name}' could not be read")
                            })?,
                    )
                } else {
                    None
                };
                entries.push(IndexDefinition {
                    name: name.clone(),
                    unique: *unique,
                    columns: index_columns,
                    filter,
                    definition: sql,
                    custom,
                    ..Default::default()
                });
            }
        }
    }
    if !primary.is_empty() {
        let declared = parsed.primary_name.clone();
        let columns = primary_order
            .filter(|order| order.len() == primary.len())
            .unwrap_or_else(|| {
                primary
                    .iter()
                    .map(|column| (column.name.clone(), false))
                    .collect()
            });
        entries.insert(
            0,
            IndexDefinition {
                name: declared.clone().unwrap_or_else(|| format!("PK_{table}")),
                primary: true,
                constraint: true,
                unique: true,
                columns,
                unnamed: declared.is_none(),
                ..Default::default()
            },
        );
    }
    definition.indexes = entries;
    Ok(())
}
