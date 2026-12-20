use super::import;
use crate::dbms::query::{
    MAX_COLUMNS, MAX_RESULT_BYTES, MAX_ROWS, MAX_SETS, QueryBackend, QueryResult, ResultBudget,
    ResultSet, header_size, row_size, truncate_cell,
};
use crate::vault::Profile;
use futures_util::TryStreamExt;
use std::time::Duration;
use tokio::runtime::{Builder, Runtime};
use tokio_postgres::{Client, SimpleQueryMessage};

/// PostgreSQL query backend. The Tokio runtime drives the connection task only
/// while a query runs, so it stays on the worker thread with the client.
pub struct PostgresBackend {
    profile: Option<Profile>,
    runtime: Option<Runtime>,
    client: Option<Client>,
}

impl PostgresBackend {
    pub fn new(profile: Profile) -> Self {
        Self {
            profile: Some(profile),
            runtime: None,
            client: None,
        }
    }
}

impl QueryBackend for PostgresBackend {
    fn connect(&mut self) -> Result<(), String> {
        if self.client.is_some() {
            return Ok(());
        }
        self.close();
        let profile = self
            .profile
            .take()
            .ok_or("PostgreSQL connection profile is no longer available.")?;
        import::validate(&profile)?;
        let runtime = Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| format!("Could not start SQL runtime: {error}"))?;
        let client = match runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(60), import::connect(&profile)).await
        }) {
            Ok(Ok(client)) => client,
            Ok(Err(error)) => return Err(error),
            Err(_) => return Err("Connection timed out.".into()),
        };
        self.runtime = Some(runtime);
        self.client = Some(client);
        Ok(())
    }

    fn execute(&mut self, sql: &str) -> QueryResult {
        let (Some(runtime), Some(client)) = (&self.runtime, &self.client) else {
            return QueryResult {
                message: "Not connected to PostgreSQL.".into(),
                failed: true,
                ..Default::default()
            };
        };
        let mut result = runtime.block_on(run_sql(client, sql));
        if !result.failed {
            let check = runtime.block_on(async {
                tokio::time::timeout(Duration::from_secs(5), transaction_open(client)).await
            });
            match check {
                Ok(Ok(open)) => result.transaction_open = Some(open),
                Ok(Err(error)) => {
                    result
                        .message
                        .push_str(&format!("\n\nTransaction state is unknown: {error}"));
                    result.transaction_check_error = Some(error);
                }
                Err(_) => {
                    let error = "Transaction-state check timed out.".to_owned();
                    result
                        .message
                        .push_str(&format!("\n\nTransaction state is unknown: {error}"));
                    result.transaction_check_error = Some(error);
                }
            }
        }
        if result.failed {
            self.close();
        }
        result
    }

    fn close(&mut self) {
        drop(self.client.take());
        drop(self.runtime.take());
    }
}

impl Drop for PostgresBackend {
    fn drop(&mut self) {
        self.close();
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
                "Query failed: {error}\nEarlier statements may have completed. The connection will be closed; any open transaction will be rolled back by PostgreSQL."
            ),
            true,
        ),
    };
    (
        format!("{message}\n\nCompletion time: {}", completed.to_rfc3339()),
        failed,
    )
}

pub async fn run_sql(client: &Client, sql: &str) -> QueryResult {
    let mut result = QueryResult::default();
    let mut rows_returned: u64 = 0;
    let mut rows_affected: Option<u64> = None;
    let mut had_results = false;
    let outcome: Result<(), String> = async {
        let stream = client
            .simple_query_raw(sql)
            .await
            .map_err(|error| import::describe(&error))?;
        futures_util::pin_mut!(stream);
        let mut budget = ResultBudget::default();
        let mut current_set = None;
        let mut in_set = false;
        while let Some(message) = stream
            .try_next()
            .await
            .map_err(|error| import::describe(&error))?
        {
            match message {
                SimpleQueryMessage::RowDescription(columns) => {
                    had_results = true;
                    in_set = true;
                    current_set = None;
                    if result.sets.len() >= MAX_SETS
                        || columns.len() > MAX_COLUMNS
                        || !budget.reserve(header_size(columns.iter().map(|c| c.name())), false)
                    {
                        result.truncated = true;
                        continue;
                    }
                    result.sets.push(ResultSet {
                        columns: columns.iter().map(|c| truncate_cell(c.name())).collect(),
                        ..Default::default()
                    });
                    current_set = Some(result.sets.len() - 1);
                }
                SimpleQueryMessage::Row(row) => {
                    rows_returned = rows_returned.saturating_add(1);
                    let Some(index) = current_set else {
                        result.truncated = true;
                        continue;
                    };
                    let set = &mut result.sets[index];
                    if budget.rows >= MAX_ROWS || budget.bytes >= MAX_RESULT_BYTES {
                        set.truncated = true;
                        result.truncated = true;
                        continue;
                    }
                    let values: Vec<String> = (0..row.len())
                        .map(|i| row.get(i).map_or_else(|| "NULL".into(), truncate_cell))
                        .collect();
                    if !budget.reserve(row_size(&values), true) {
                        set.truncated = true;
                        result.truncated = true;
                        continue;
                    }
                    set.rows.push(values);
                }
                SimpleQueryMessage::CommandComplete(count) => {
                    // Commands without a row count (DDL) also report zero.
                    if !std::mem::take(&mut in_set) && count > 0 {
                        *rows_affected.get_or_insert(0) += count;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    .await;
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

/// Inside an explicit transaction `now()` is fixed at its start, while each
/// statement gets a new timestamp. An aborted transaction rejects the check.
pub async fn transaction_open(client: &Client) -> Result<bool, String> {
    match client
        .simple_query("SELECT now() <> statement_timestamp()")
        .await
    {
        Ok(messages) => messages
            .iter()
            .find_map(|message| match message {
                SimpleQueryMessage::Row(row) => Some(row.get(0)),
                _ => None,
            })
            .ok_or("Transaction-state check returned no row.")?
            .map(|value| value == "t")
            .ok_or_else(|| "Transaction-state check returned NULL.".into()),
        Err(error)
            if error.code()
                == Some(&tokio_postgres::error::SqlState::IN_FAILED_SQL_TRANSACTION) =>
        {
            Ok(true)
        }
        Err(error) => Err(import::describe(&error)),
    }
}
