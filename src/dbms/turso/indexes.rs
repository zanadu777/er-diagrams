use super::metadata_connection::{Connection, Row, Rows};
use crate::dbms::sqlite::import::metadata::parse::{self, ParsedTable};
use crate::ddl::metadata::IndexDefinition;
use crate::import::csv::InferredTable;
use std::collections::BTreeMap;

pub(super) async fn read(
    connection: &impl Connection,
    table: &InferredTable,
    primary: &[usize],
    parsed: Option<&ParsedTable>,
    definitions: &BTreeMap<String, Option<String>>,
    warnings: &mut Vec<String>,
) -> Result<(Vec<IndexDefinition>, Vec<Vec<usize>>), String> {
    let sql = format!("PRAGMA index_list({})", super::sqlite_quote(&table.name));
    let mut rows = connection
        .query(&sql)
        .await
        .map_err(|error| format!("Could not read indexes of '{}': {error}", table.name))?;
    let mut list = Vec::new();
    while let Some(row) = rows.next().await.map_err(|error| error.to_string())? {
        list.push((
            row.get::<String>(1).map_err(|error| error.to_string())?,
            row.get::<i64>(2).map_err(|error| error.to_string())? != 0,
            row.get::<String>(3).map_err(|error| error.to_string())?,
            row.get::<i64>(4).map_err(|error| error.to_string())? != 0,
        ));
    }
    drop(rows);

    let mut unique_declarations = parsed
        .map(|p| {
            let mut declarations = p.uniques.clone();
            for column in &p.columns {
                declarations.extend(
                    column
                        .unique_names
                        .iter()
                        .map(|name| (name.clone(), vec![column.name.clone()])),
                );
            }
            declarations
        })
        .unwrap_or_default();
    let mut indexes = Vec::new();
    let mut unique_keys = Vec::new();
    let mut primary_order = None;
    for (name, unique, origin, partial) in list {
        let sql = format!("PRAGMA index_xinfo({})", super::sqlite_quote(&name));
        let mut rows = connection
            .query(&sql)
            .await
            .map_err(|error| format!("Could not inspect index '{name}': {error}"))?;
        let mut columns = Vec::new();
        let mut mapped = Vec::new();
        let mut custom = false;
        while let Some(row) = rows.next().await.map_err(|error| error.to_string())? {
            if row.get::<i64>(5).map_err(|error| error.to_string())? == 0 {
                continue;
            }
            let cid = row.get::<i64>(1).map_err(|error| error.to_string())?;
            let column = row
                .get::<Option<String>>(2)
                .map_err(|error| error.to_string())?;
            let descending = row.get::<i64>(3).map_err(|error| error.to_string())? != 0;
            let collation = row
                .get::<Option<String>>(4)
                .map_err(|error| error.to_string())?;
            let column = column.filter(|_| cid >= 0);
            let index = column.as_ref().and_then(|column| {
                table
                    .columns
                    .iter()
                    .position(|candidate| candidate.name.eq_ignore_ascii_case(column))
            });
            if let Some(index) = index {
                mapped.push(index);
                let declared = parsed
                    .and_then(|parsed| {
                        parsed.columns.iter().find(|value| {
                            value.name.eq_ignore_ascii_case(&table.columns[index].name)
                        })
                    })
                    .and_then(|value| value.collation.as_deref())
                    .map(parse::unquote)
                    .unwrap_or_else(|| "BINARY".into());
                if !collation
                    .as_deref()
                    .unwrap_or("BINARY")
                    .eq_ignore_ascii_case(&declared)
                {
                    custom = true;
                }
            } else {
                custom = true;
            }
            columns.push((column.unwrap_or_default(), descending));
        }
        if columns.is_empty() {
            return Err(format!("Index '{name}' has no readable key columns."));
        }
        if unique && !partial && mapped.len() == columns.len() && !custom {
            unique_keys.push(mapped);
        }
        match origin.as_str() {
            "pk" => primary_order = Some(columns),
            "u" => {
                let matches = unique_declarations
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, declared))| {
                        declared.len() == columns.len()
                            && declared
                                .iter()
                                .zip(&columns)
                                .all(|(a, b)| a.eq_ignore_ascii_case(&b.0))
                    })
                    .map(|(index, _)| index)
                    .collect::<Vec<_>>();
                let declared = if matches.len() == 1 {
                    unique_declarations.remove(matches[0]).0
                } else {
                    warnings.push(format!("Turso unique constraint '{name}' on '{}' could not be matched unambiguously to its declaration.", table.name));
                    None
                };
                indexes.push(IndexDefinition {
                    name: declared.clone().unwrap_or_else(|| name.clone()),
                    unique: true,
                    constraint: true,
                    unnamed: declared.is_none(),
                    columns,
                    custom,
                    ..Default::default()
                });
            }
            "c" => {
                let definition = definitions
                    .get(&name)
                    .ok_or_else(|| format!("Definition for Turso index '{name}' is missing."))?
                    .clone();
                let filter = if partial {
                    Some(
                        definition
                            .as_deref()
                            .and_then(parse::index_filter)
                            .ok_or_else(|| {
                                format!("Could not read filter for Turso index '{name}'.")
                            })?,
                    )
                } else {
                    None
                };
                indexes.push(IndexDefinition {
                    name,
                    unique,
                    columns,
                    filter,
                    definition,
                    custom,
                    ..Default::default()
                });
            }
            _ => {
                return Err(format!(
                    "Unknown Turso index origin '{origin}' for '{name}'."
                ));
            }
        }
    }
    if !primary.is_empty() {
        let declared = parsed.and_then(|parsed| parsed.primary_name.clone());
        let columns = primary_order
            .filter(|order| order.len() == primary.len())
            .unwrap_or_else(|| {
                primary
                    .iter()
                    .map(|index| (table.columns[*index].name.clone(), false))
                    .collect()
            });
        indexes.insert(
            0,
            IndexDefinition {
                name: declared
                    .clone()
                    .unwrap_or_else(|| format!("PK_{}", table.name)),
                primary: true,
                constraint: true,
                unique: true,
                columns,
                unnamed: declared.is_none(),
                ..Default::default()
            },
        );
    }
    Ok((indexes, unique_keys))
}
