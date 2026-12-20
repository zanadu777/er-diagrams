use crate::dbms::query::{
    MAX_CELL_BYTES, MAX_COLUMNS, QueryBackend, QueryResult, ResultBudget, ResultSet, header_size,
    row_size, truncate_cell,
};
use std::path::PathBuf;

pub struct Backend {
    path: PathBuf,
    runtime: Option<tokio::runtime::Runtime>,
    connection: Option<::turso::Connection>,
    read_only: bool,
}
impl Backend {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            runtime: None,
            connection: None,
            read_only: false,
        }
    }
    pub fn read_only(path: PathBuf) -> Self {
        let mut backend = Self::new(path);
        backend.read_only = true;
        backend
    }
}
impl Drop for Backend {
    fn drop(&mut self) {
        self.close();
    }
}
impl QueryBackend for Backend {
    fn connect(&mut self) -> Result<(), String> {
        if self.connection.is_some() {
            return Ok(());
        }
        let runtime = super::runtime()?;
        let connection = runtime.block_on(super::open_with_mode(&self.path, self.read_only))?;
        self.runtime = Some(runtime);
        self.connection = Some(connection);
        Ok(())
    }
    fn execute(&mut self, sql: &str) -> QueryResult {
        if !crate::dbms::query::is_single_sqlite_statement(sql) {
            return QueryResult {
                failed: true,
                message: "Execute exactly one Turso statement. Compound statements with internal semicolons must be supported by the local SQL parser.".into(),
                ..Default::default()
            };
        }
        let result = match (&self.runtime, &self.connection) {
            (Some(runtime), Some(connection)) => runtime.block_on(run(connection, sql)),
            _ => Err("Not connected to Turso.".into()),
        };
        let mut result = match result {
            Ok(result) => result,
            Err(error) => QueryResult {
                failed: true,
                message: format!(
                    "Turso query failed: {error}. Any open transaction will be rolled back when the connection closes."
                ),
                ..Default::default()
            },
        };
        if let Some(connection) = &self.connection {
            match connection.is_autocommit() {
                Ok(autocommit) => result.transaction_open = Some(!autocommit),
                Err(error) => {
                    result.transaction_check_error = Some(format!(
                        "Could not determine Turso transaction state: {error}"
                    ))
                }
            }
        }
        if result.failed {
            self.close();
        }
        result
    }
    fn close(&mut self) {
        self.connection = None;
        self.runtime = None;
    }
}

async fn run(connection: &::turso::Connection, sql: &str) -> Result<QueryResult, String> {
    let mut statement = connection
        .prepare(sql)
        .await
        .map_err(|error| error.to_string())?;
    if statement.column_count() == 0 {
        let affected = statement
            .execute(())
            .await
            .map_err(|error| error.to_string())?;
        return Ok(QueryResult {
            message: format!("Statement completed ({affected} row(s) affected)."),
            ..Default::default()
        });
    }
    let mut rows = statement
        .query(())
        .await
        .map_err(|error| error.to_string())?;
    let names = rows.column_names();
    if names.len() > MAX_COLUMNS {
        return Err("The result has too many columns.".into());
    }
    let mut budget = ResultBudget::default();
    if !budget.reserve(header_size(names.iter().map(String::as_str)), false) {
        return Err("Result headers exceed the size limit.".into());
    }
    let mut set = ResultSet {
        columns: names.iter().map(|name| truncate_cell(name)).collect(),
        ..Default::default()
    };
    while let Some(row) = rows.next().await.map_err(|error| error.to_string())? {
        let values = (0..names.len())
            .map(|i| {
                row.get_value(i)
                    .map(display_value)
                    .map_err(|error| error.to_string())
            })
            .collect::<Result<Vec<_>, _>>()?;
        if set.truncated || !budget.reserve(row_size(&values), true) {
            set.truncated = true;
            continue;
        }
        set.rows.push(values);
    }
    let truncated = set.truncated;
    Ok(QueryResult {
        message: format!(
            "{} row(s) returned{}.",
            set.rows.len(),
            if truncated { " (truncated)" } else { "" }
        ),
        sets: vec![set],
        truncated,
        ..Default::default()
    })
}

pub(crate) fn display_value(value: ::turso::Value) -> String {
    let text = match value {
        ::turso::Value::Null => "NULL".into(),
        ::turso::Value::Integer(value) => value.to_string(),
        ::turso::Value::Real(value) => value.to_string(),
        ::turso::Value::Text(value) => value,
        ::turso::Value::Blob(bytes) => {
            use std::fmt::Write;
            let mut out = String::from("0x");
            for byte in bytes.iter().take(MAX_CELL_BYTES / 2) {
                let _ = write!(out, "{byte:02X}");
            }
            if bytes.len() > MAX_CELL_BYTES / 2 {
                out.push_str(" [truncated]");
            }
            out
        }
    };
    truncate_cell(&text)
}
