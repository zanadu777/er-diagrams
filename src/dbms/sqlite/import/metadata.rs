//! Native SQLite table metadata: defaults, generated columns, collations, AUTOINCREMENT,
//! constraint names, CHECK constraints, indexes, foreign-key options, triggers, STRICT and
//! WITHOUT ROWID tables. Pragmas supply the structure; the stored `CREATE TABLE` text supplies
//! what the pragmas omit.

mod indexes;
pub mod parse;

use crate::ddl::metadata::{
    CheckDefinition, ColumnDefinition, ForeignKeyDefinition, TableDefinition, TriggerDefinition,
};
use parse::ParsedTable;
use rusqlite::Connection;
use std::collections::BTreeMap;

/// [`TableDefinition::dialect`] of metadata read here.
pub const DIALECT: &str = "sqlite";

/// Schema name SQLite reports for objects of the main database.
pub const MAIN: &str = "main";

pub(super) fn rows<T>(
    connection: &Connection,
    sql: &str,
    parameter: &str,
    map: impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, String> {
    connection
        .prepare(sql)
        .and_then(|mut statement| {
            statement
                .query_map([parameter], map)?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(|error| error.to_string())
}

pub(super) fn same(left: &[String], right: &[String]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
}

pub(super) fn take_name<T>(
    candidates: &mut Vec<(Option<String>, T)>,
    matches: impl Fn(&T) -> bool,
) -> Option<Option<String>> {
    let index = candidates.iter().position(|(_, value)| matches(value))?;
    Some(candidates.remove(index).0)
}

/// SSMS-style display name for a constraint SQLite stores without one.
pub(super) fn generated_name(prefix: &str, table: &str, number: usize) -> String {
    format!("{prefix}_{table}_{number}")
}

pub(super) struct Column {
    pub(super) name: String,
    pub(super) default: Option<String>,
    pub(super) primary: usize,
    pub(super) hidden: i64,
    pub(super) not_null: bool,
}

/// Reads native metadata for the user tables in `names`, in the same order.
pub fn read(connection: &Connection, names: &[String]) -> Result<Vec<TableDefinition>, String> {
    names
        .iter()
        .enumerate()
        .map(|(child, name)| {
            table(connection, child, name)
                .map_err(|error| format!("Could not read metadata of '{name}': {error}"))
        })
        .collect()
}

fn table(connection: &Connection, child: usize, name: &str) -> Result<TableDefinition, String> {
    let mut definition = TableDefinition {
        original_name: name.to_owned(),
        dialect: DIALECT.into(),
        ..Default::default()
    };
    let (kind, without_rowid, strict) = connection
        .query_row(
            "SELECT type, wr, strict FROM pragma_table_list WHERE schema = 'main' AND name = ?1",
            [name],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, bool>(1)?,
                    row.get::<_, bool>(2)?,
                ))
            },
        )
        .map_err(|error| error.to_string())?;
    let sql = connection
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = ?1",
            [name],
            |row| row.get::<_, Option<String>>(0),
        )
        .map_err(|error| error.to_string())?
        .unwrap_or_default();
    definition.triggers = rows(
        connection,
        "SELECT name, sql FROM sqlite_schema WHERE type = 'trigger' AND tbl_name = ?1 COLLATE NOCASE ORDER BY name",
        name,
        |row| {
            Ok(TriggerDefinition {
                schema: MAIN.into(),
                name: row.get(0)?,
                sql: row.get(1)?,
                ..Default::default()
            })
        },
    )?;
    if kind == "virtual" {
        definition.definition = Some(sql);
        return Ok(definition);
    }
    definition.storage = [(without_rowid, "WITHOUT ROWID"), (strict, "STRICT")]
        .iter()
        .filter_map(|(set, option)| set.then_some(*option))
        .collect::<Vec<_>>()
        .join(", ");
    let columns = rows(
        connection,
        "SELECT name, dflt_value, pk, hidden, \"notnull\" FROM pragma_table_xinfo(?1) WHERE hidden != 1 ORDER BY cid",
        name,
        |row| {
            Ok(Column {
                name: row.get(0)?,
                default: row.get(1)?,
                primary: row.get(2)?,
                hidden: row.get(3)?,
                not_null: row.get(4)?,
            })
        },
    )?;
    let parsed = parse::create_table(&sql);
    if parsed.is_none() {
        definition
            .unsupported
            .push("its stored CREATE TABLE statement could not be read".into());
    }
    let parsed = parsed.unwrap_or_default();
    if parsed.conflict_clauses {
        definition
            .unsupported
            .push("ON CONFLICT clauses are not preserved".into());
    }
    let declared = |column: &str| {
        parsed
            .columns
            .iter()
            .find(|parsed| parsed.name.eq_ignore_ascii_case(column))
    };
    for column in &columns {
        let source = declared(&column.name);
        let mut extra = ColumnDefinition {
            collation: source.and_then(|source| source.collation.clone()),
            nullable_key: column.primary > 0 && !column.not_null,
            ..Default::default()
        };
        if column.hidden >= 2 {
            extra.computed = Some(
                source
                    .and_then(|source| source.generated.clone())
                    .ok_or_else(|| {
                        format!(
                            "the expression of generated column '{}' could not be read",
                            column.name
                        )
                    })?,
            );
            extra.persisted = column.hidden == 3;
        } else if let Some(value) = &column.default {
            extra.default = Some((format!("DF_{name}_{}", column.name), value.clone()));
        }
        if source.is_some_and(|source| source.autoincrement) {
            extra.identity = Some("AUTOINCREMENT".into());
        }
        if extra != ColumnDefinition::default() {
            definition.columns.insert(column.name.clone(), extra);
        }
    }
    definition.checks = parsed
        .checks
        .iter()
        .scan(0, |unnamed, (declared, expression)| {
            let name = declared.clone().unwrap_or_else(|| {
                *unnamed += 1;
                generated_name("CK", name, *unnamed)
            });
            Some(CheckDefinition {
                name,
                expression: expression.clone(),
                unnamed: declared.is_none(),
                ..Default::default()
            })
        })
        .collect();
    indexes::read(connection, name, &columns, &parsed, &mut definition)?;
    foreign_keys(connection, child, name, &parsed, &mut definition)?;
    Ok(definition)
}

fn foreign_keys(
    connection: &Connection,
    child: usize,
    table: &str,
    parsed: &ParsedTable,
    definition: &mut TableDefinition,
) -> Result<(), String> {
    let list = rows(
        connection,
        "SELECT id, \"table\", \"from\", on_update, on_delete, \"match\" FROM pragma_foreign_key_list(?1) ORDER BY id, seq",
        table,
        |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
            ))
        },
    )?;
    let mut groups: BTreeMap<i64, Vec<_>> = BTreeMap::new();
    for row in list {
        groups.entry(row.0).or_default().push(row);
    }
    // Unnamed foreign keys are numbered in declaration order.
    let numbers = parsed
        .references
        .iter()
        .scan(0, |count, reference| {
            *count += usize::from(reference.name.is_none());
            Some(*count)
        })
        .collect::<Vec<_>>();
    let mut used = vec![false; parsed.references.len()];
    for (id, rows) in groups {
        let (_, target, _, update, delete, match_type) = &rows[0];
        let columns = rows.iter().map(|row| row.2.clone()).collect::<Vec<_>>();
        let position = parsed
            .references
            .iter()
            .enumerate()
            .position(|(index, reference)| {
                !used[index]
                    && reference.table.eq_ignore_ascii_case(target)
                    && same(&reference.columns, &columns)
            });
        if let Some(index) = position {
            used[index] = true;
        }
        let reference = position.map(|index| &parsed.references[index]);
        let declared = reference.and_then(|reference| reference.name.clone());
        let number = position.map_or(
            numbers.last().copied().unwrap_or(0) + 1 + id as usize,
            |index| numbers[index],
        );
        let name = declared
            .clone()
            .unwrap_or_else(|| generated_name("FK", table, number));
        let deferrable = reference.map_or(String::new(), |reference| reference.deferrable.clone());
        definition.foreign_keys.insert(
            format!("{child}:{id}"),
            ForeignKeyDefinition {
                name,
                delete_action: delete.replace(' ', "_"),
                update_action: update.replace(' ', "_"),
                match_type: if match_type.eq_ignore_ascii_case("NONE") {
                    String::new()
                } else {
                    format!("MATCH {}", match_type.to_ascii_uppercase())
                },
                deferrable: if deferrable.starts_with("NOT ") {
                    String::new()
                } else {
                    deferrable
                },
                unnamed: declared.is_none(),
                default_target: reference.is_some_and(|reference| reference.targets.is_empty()),
                ..Default::default()
            },
        );
    }
    Ok(())
}
