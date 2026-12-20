use crate::dbms::query::{
    MAX_COLUMNS, MAX_RESULT_BYTES, MAX_ROWS, MAX_SETS, QueryBackend, QueryResult, ResultBudget,
    ResultSet, header_size, row_size, truncate_cell,
};
use rusqlite::{Batch, Connection, OpenFlags, types::ValueRef};
use std::fmt::Write;
use std::path::PathBuf;
use std::time::Duration;

/// SQLite query backend. The file is opened read-write but never created, so a
/// moved or deleted database is reported instead of silently replaced.
pub struct SqliteBackend {
    path: PathBuf,
    connection: Option<Connection>,
    read_only: bool,
}

impl SqliteBackend {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            connection: None,
            read_only: false,
        }
    }

    pub fn read_only(path: PathBuf) -> Self {
        Self {
            path,
            connection: None,
            read_only: true,
        }
    }
}

impl Drop for SqliteBackend {
    fn drop(&mut self) {
        self.close();
    }
}

impl QueryBackend for SqliteBackend {
    fn connect(&mut self) -> Result<(), String> {
        if self.connection.is_some() {
            return Ok(());
        }
        if !self.path.is_file() {
            return Err(format!(
                "SQLite database '{}' does not exist.",
                self.path.display()
            ));
        }
        let guard = super::spatialite::lock()?;
        let connection = Connection::open_with_flags(
            &self.path,
            (if self.read_only {
                OpenFlags::SQLITE_OPEN_READ_ONLY
            } else {
                OpenFlags::SQLITE_OPEN_READ_WRITE
            }) | OpenFlags::SQLITE_OPEN_URI
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|error| {
            format!(
                "Could not open SQLite database '{}': {error}",
                self.path.display()
            )
        })?;
        super::spatialite::initialize(&connection, &guard)?;
        connection
            .busy_timeout(Duration::from_secs(5))
            .map_err(|error| format!("Could not configure SQLite database: {error}"))?;
        self.connection = Some(connection);
        Ok(())
    }

    fn execute(&mut self, sql: &str) -> QueryResult {
        let guard = match super::spatialite::lock() {
            Ok(guard) => guard,
            Err(error) => {
                return QueryResult {
                    message: error,
                    failed: true,
                    ..Default::default()
                };
            }
        };
        if let Err(error) = super::spatialite::configure_thread(&guard) {
            return QueryResult {
                message: error,
                failed: true,
                ..Default::default()
            };
        }
        let Some(connection) = &self.connection else {
            return QueryResult {
                message: "Not connected to SQLite.".into(),
                failed: true,
                ..Default::default()
            };
        };
        let mut result = run_sql(connection, sql);
        result.transaction_open = Some(!connection.is_autocommit());
        drop(guard);
        if result.failed {
            self.close();
        }
        result
    }

    fn close(&mut self) {
        let _guard = super::spatialite::lock_for_cleanup();
        drop(self.connection.take());
    }
}

/// Outcome summary shown under the results.
pub fn completion_message(
    outcome: Result<(), String>,
    had_results: bool,
    rows_returned: u64,
    rows_affected: Option<u64>,
    completed: chrono::DateTime<chrono::Utc>,
) -> (String, bool) {
    let (message, failed) = match outcome {
        Ok(()) if had_results => (format!("({rows_returned} rows returned)"), false),
        Ok(()) => match rows_affected {
            Some(count) => (
                format!("({count} rows affected)\nCommands completed successfully."),
                false,
            ),
            None => ("Commands completed successfully.".into(), false),
        },
        Err(error) => (
            format!(
                "Query failed: {error}\nEarlier statements may have completed. The connection will be closed; any open transaction is rolled back by SQLite."
            ),
            true,
        ),
    };
    (
        format!("{message}\n\nCompletion time: {}", completed.to_rfc3339()),
        failed,
    )
}

/// Text shown for a SQLite value: NULL, the number, the text, or blobs as hex.
pub fn display_value(value: ValueRef<'_>) -> String {
    match value {
        ValueRef::Null => "NULL".into(),
        ValueRef::Integer(number) => number.to_string(),
        ValueRef::Real(number) => number.to_string(),
        ValueRef::Text(text) => truncate_cell(&String::from_utf8_lossy(text)),
        ValueRef::Blob(bytes) => {
            // Each byte takes two characters; stop once the cell limit is reached.
            let shown = bytes.len().min(crate::dbms::query::MAX_CELL_BYTES / 2);
            let mut text = String::with_capacity(2 + shown * 2);
            text.push_str("0x");
            for byte in &bytes[..shown] {
                let _ = write!(text, "{byte:02X}");
            }
            truncate_cell(&text)
        }
    }
}

/// Runs each statement of `sql` in order, collecting result sets from
/// statements that return columns and counting rows changed by the others.
pub fn run_sql(connection: &Connection, sql: &str) -> QueryResult {
    let mut result = QueryResult::default();
    let mut rows_returned: u64 = 0;
    let mut rows_affected: Option<u64> = None;
    let mut had_results = false;
    let outcome = (|| -> Result<(), String> {
        let mut batch = Batch::new(connection, sql);
        let mut budget = ResultBudget::default();
        while let Some(mut statement) = batch.next().map_err(|error| error.to_string())? {
            if statement.column_count() == 0 {
                let before = connection.total_changes();
                statement.raw_execute().map_err(|error| error.to_string())?;
                let changed = connection.total_changes().saturating_sub(before);
                if changed > 0 || !statement.readonly() {
                    *rows_affected.get_or_insert(0) += changed;
                }
                continue;
            }
            had_results = true;
            let names = statement
                .column_names()
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>();
            let mut current_set = None;
            if result.sets.len() < MAX_SETS
                && names.len() <= MAX_COLUMNS
                && budget.reserve(header_size(names.iter().map(String::as_str)), false)
            {
                result.sets.push(ResultSet {
                    columns: names.iter().map(|name| truncate_cell(name)).collect(),
                    ..Default::default()
                });
                current_set = Some(result.sets.len() - 1);
            } else {
                result.truncated = true;
            }
            let count = names.len();
            let mut rows = statement.raw_query();
            while let Some(row) = rows.next().map_err(|error| error.to_string())? {
                rows_returned = rows_returned.saturating_add(1);
                let Some(index) = current_set else { continue };
                let set = &mut result.sets[index];
                if budget.rows >= MAX_ROWS || budget.bytes >= MAX_RESULT_BYTES {
                    set.truncated = true;
                    result.truncated = true;
                    continue;
                }
                let values = (0..count)
                    .map(|column| {
                        row.get_ref(column)
                            .map(display_value)
                            .map_err(|error| error.to_string())
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                if !budget.reserve(row_size(&values), true) {
                    set.truncated = true;
                    result.truncated = true;
                    continue;
                }
                set.rows.push(values);
            }
        }
        Ok(())
    })();
    let completed = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    (result.message, result.failed) = completion_message(
        outcome,
        had_results,
        rows_returned,
        rows_affected,
        completed,
    );
    result
}
