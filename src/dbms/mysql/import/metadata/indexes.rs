use super::clauses::{keyword, table_clauses, tokens};
use crate::ddl::metadata::{IndexDefinition, TableDefinition};
use crate::import::csv::InferredTable;
use mysql_async::{Conn, prelude::Queryable};
use sqlparser::{keywords::Keyword, tokenizer::Token};

pub fn stored_index_clause(sql: &str, name: &str) -> Result<String, String> {
    let mut found = None;
    for sql_clause in table_clauses(sql)? {
        let clause = tokens(sql_clause)?;
        let mut cursor = 0;
        if clause
            .first()
            .is_some_and(|token| keyword(&token.token, Keyword::CONSTRAINT))
        {
            cursor += 2;
        }
        let head = clause.get(cursor);
        let primary = head.is_some_and(|token| keyword(&token.token, Keyword::PRIMARY));
        if head.is_some_and(|token| {
            [
                Keyword::PRIMARY,
                Keyword::UNIQUE,
                Keyword::FULLTEXT,
                Keyword::SPATIAL,
            ]
            .iter()
            .any(|expected| keyword(&token.token, *expected))
        }) {
            cursor += 1;
        }
        let key = clause.get(cursor).is_some_and(|token| {
            keyword(&token.token, Keyword::KEY) || keyword(&token.token, Keyword::INDEX)
        });
        if key {
            cursor += 1;
        }
        let matches = key
            && if primary {
                name == "PRIMARY"
            } else {
                matches!(clause.get(cursor).map(|token| &token.token), Some(Token::Word(word)) if word.value == name)
            };
        if matches {
            if found.is_some() {
                return Err(format!("Duplicate stored MySQL/MariaDB index '{name}'."));
            }
            found = Some(sql_clause.to_owned());
        }
    }
    found
        .ok_or_else(|| format!("The native clause of MySQL/MariaDB index '{name}' is unavailable."))
}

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
        let Some(index) = tables
            .iter()
            .position(|candidate| candidate.schema_name.is_none() && candidate.name == table)
        else {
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
                    constraint: non_unique == 0,
                    ..Default::default()
                });
                indexes.len() - 1
            });
        indexes[position]
            .columns
            .push((column.unwrap_or_default(), order.as_deref() == Some("D")));
    }
    for definition in definitions {
        if definition.original_schema.is_some() {
            continue;
        }
        let sql = definition
            .definition
            .as_deref()
            .ok_or("Missing native MySQL/MariaDB table DDL.")?;
        for index in &mut definition.indexes {
            index.definition = Some(stored_index_clause(sql, &index.name)?);
        }
    }
    Ok(())
}
