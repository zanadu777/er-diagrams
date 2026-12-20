use crate::dbms::query::{
    MAX_COLUMNS, QueryBackend, QueryResult, ResultBudget, ResultSet, header_size, row_size,
    truncate_cell,
};
use crate::vault::Profile;
use serde::Deserialize;

pub struct Backend {
    profile: Profile,
    runtime: Option<tokio::runtime::Runtime>,
}
impl Backend {
    pub fn new(profile: Profile) -> Self {
        Self {
            profile,
            runtime: None,
        }
    }
}
#[derive(Deserialize)]
struct ResultJson {
    meta: Vec<Meta>,
    data: Vec<Vec<serde_json::Value>>,
}
#[derive(Deserialize)]
struct Meta {
    name: String,
}
impl QueryBackend for Backend {
    fn connect(&mut self) -> Result<(), String> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        runtime.block_on(super::transport::execute(&self.profile, "SELECT 1"))?;
        self.runtime = Some(runtime);
        Ok(())
    }
    fn execute(&mut self, sql: &str) -> QueryResult {
        let Some(runtime) = &self.runtime else {
            return QueryResult {
                failed: true,
                message: "Not connected.".into(),
                ..Default::default()
            };
        };
        let statement = sql.trim().trim_end_matches(';');
        let dialect = sqlparser::dialect::ClickHouseDialect {};
        let parsed = match sqlparser::parser::Parser::parse_sql(&dialect, statement) {
            Ok(parsed) if parsed.len() == 1 => parsed,
            Ok(_) => {
                return QueryResult {
                    failed: true,
                    message: "Execute exactly one ClickHouse statement at a time.".into(),
                    ..Default::default()
                };
            }
            Err(error) => {
                return QueryResult {
                    failed: true,
                    message: format!("Cannot safely classify ClickHouse statement: {error}"),
                    ..Default::default()
                };
            }
        };
        let has_rows = matches!(
            &parsed[0],
            sqlparser::ast::Statement::Query(_)
                | sqlparser::ast::Statement::Explain { .. }
                | sqlparser::ast::Statement::ShowTables { .. }
                | sqlparser::ast::Statement::ShowDatabases { .. }
                | sqlparser::ast::Statement::ShowColumns { .. }
                | sqlparser::ast::Statement::ShowCreate { .. }
        );
        let query = if has_rows {
            format!("{statement}\nFORMAT JSONCompact")
        } else {
            statement.to_owned()
        };
        let bytes = match runtime.block_on(super::transport::execute(&self.profile, &query)) {
            Ok(bytes) => bytes,
            Err(error) => {
                return QueryResult {
                    failed: true,
                    message: error,
                    ..Default::default()
                };
            }
        };
        if !has_rows {
            if bytes.is_empty() {
                return QueryResult {
                    message: "Statement completed.".into(),
                    ..Default::default()
                };
            }
            return QueryResult {
                sets: vec![ResultSet {
                    columns: vec!["Result".into()],
                    rows: vec![vec![truncate_cell(&String::from_utf8_lossy(&bytes))]],
                    truncated: bytes.len() > crate::dbms::query::MAX_CELL_BYTES,
                }],
                message: "Statement completed; raw response shown.".into(),
                truncated: bytes.len() > crate::dbms::query::MAX_CELL_BYTES,
                ..Default::default()
            };
        }
        let result: ResultJson = match serde_json::from_slice(&bytes) {
            Ok(result) => result,
            Err(error) => {
                return QueryResult {
                    failed: true,
                    message: format!("Invalid ClickHouse result: {error}"),
                    ..Default::default()
                };
            }
        };
        if result.meta.len() > MAX_COLUMNS {
            return QueryResult {
                failed: true,
                message: "ClickHouse result has too many columns.".into(),
                ..Default::default()
            };
        }
        let columns: Vec<String> = result.meta.into_iter().map(|m| m.name).collect();
        let mut budget = ResultBudget::default();
        let mut set = ResultSet {
            columns: columns.iter().map(|c| truncate_cell(c)).collect(),
            ..Default::default()
        };
        if !budget.reserve(header_size(columns.iter().map(String::as_str)), false) {
            return QueryResult {
                failed: true,
                message: "ClickHouse result headers exceed the size limit.".into(),
                ..Default::default()
            };
        }
        for row in result.data {
            if row.len() != columns.len() {
                return QueryResult {
                    failed: true,
                    message: "Invalid ClickHouse result row width.".into(),
                    ..Default::default()
                };
            }
            let values: Vec<String> = row
                .iter()
                .map(|value| match value {
                    serde_json::Value::String(value) => truncate_cell(value),
                    serde_json::Value::Null => "NULL".into(),
                    value => truncate_cell(&value.to_string()),
                })
                .collect();
            if !budget.reserve(row_size(&values), true) {
                set.truncated = true;
                break;
            }
            set.rows.push(values);
        }
        QueryResult {
            message: format!(
                "({} rows returned{})",
                set.rows.len(),
                if set.truncated { ", truncated" } else { "" }
            ),
            truncated: set.truncated,
            sets: vec![set],
            ..Default::default()
        }
    }
    fn close(&mut self) {
        self.runtime = None;
    }
}
