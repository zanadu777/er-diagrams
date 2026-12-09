use super::query::{MAX_CELL_BYTES, MAX_COLUMNS, MAX_RESULT_BYTES, MAX_ROWS, MAX_SETS};
use super::query_backend::QueryBackend;
use super::query_session::{ResultBudget, ResultSet};
#[cfg(feature = "test-support")]
use super::query_session::SessionEvent;
use crate::{editor::query_session::QueryResult, import::sql_server, vault::Profile};
use futures_util::TryStreamExt;
use std::time::Duration;
use tiberius::Client;
use tokio::runtime::{Builder, Runtime};

#[cfg(feature = "test-support")]
pub fn spawn_session(
    profile: Profile,
    ctx: eframe::egui::Context,
) -> (
    std::sync::mpsc::Sender<String>,
    std::sync::mpsc::Receiver<SessionEvent>,
) {
    super::query_session::spawn(Box::new(SqlServerBackend::new(profile)), ctx)
}

type SqlServerClient = Client<tokio_util::compat::Compat<tokio::net::TcpStream>>;

/// SQL Server query backend. The Tokio runtime and client stay on the worker
/// thread, while the public interface remains synchronous.
pub struct SqlServerBackend {
    profile: Option<Profile>,
    runtime: Option<Runtime>,
    client: Option<SqlServerClient>,
}

impl SqlServerBackend {
    pub fn new(profile: Profile) -> Self {
        Self {
            profile: Some(profile),
            runtime: None,
            client: None,
        }
    }

    fn close(&mut self) {
        drop(self.client.take());
        drop(self.runtime.take());
    }

    pub fn connect(&mut self) -> Result<(), String> {
        if self.client.is_some() {
            return Ok(());
        }
        self.close();

        let runtime = Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| format!("Could not start SQL runtime: {error}"))?;

        let profile = self
            .profile
            .take()
            .ok_or("SQL Server connection profile is no longer available.")?;
        let connection = runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(60), sql_server::connect(&profile)).await
        });
        let client = match connection {
            Ok(Ok(client)) => client,
            Ok(Err(error)) => return Err(error),
            Err(_) => return Err("Connection timed out.".into()),
        };

        self.runtime = Some(runtime);
        self.client = Some(client);
        Ok(())
    }

    pub fn execute(&mut self, sql: &str) -> QueryResult {
        let (Some(runtime), Some(client)) = (&self.runtime, &mut self.client) else {
            return QueryResult {
                message: "Not connected to SQL Server.".into(),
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
                check => {
                    let error = match check {
                        Ok(Err(error)) => error,
                        Err(_) => "Transaction-state check timed out.".into(),
                        Ok(Ok(_)) => unreachable!(),
                    };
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
}

impl QueryBackend for SqlServerBackend {
    fn connect(&mut self) -> Result<(), String> {
        SqlServerBackend::connect(self)
    }

    fn execute(&mut self, sql: &str) -> QueryResult {
        SqlServerBackend::execute(self, sql)
    }

    fn close(&mut self) {
        SqlServerBackend::close(self)
    }
}

impl Drop for SqlServerBackend {
    fn drop(&mut self) {
        self.close();
    }
}

pub fn truncate_cell(value: &str) -> String {
    if value.len() <= MAX_CELL_BYTES {
        return value.to_owned();
    }
    let mut end = MAX_CELL_BYTES - " [truncated]".len();
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    format!("{} [truncated]", &value[..end])
}

pub fn display_cell(row: &tiberius::Row, index: usize) -> Result<String, String> {
    use tiberius::ColumnData;
    let data = row.cells().nth(index).ok_or("Missing result column.")?.1;
    macro_rules! text {
        ($v:expr) => {
            $v.as_ref()
                .map(ToString::to_string)
                .unwrap_or_else(|| "NULL".into())
        };
    }
    let value = match data {
        ColumnData::U8(v) => text!(v),
        ColumnData::I16(v) => text!(v),
        ColumnData::I32(v) => text!(v),
        ColumnData::I64(v) => text!(v),
        ColumnData::F32(v) => text!(v),
        ColumnData::F64(v) => text!(v),
        ColumnData::Bit(v) => v
            .map(|v| if v { "1" } else { "0" }.to_owned())
            .unwrap_or_else(|| "NULL".into()),
        ColumnData::String(v) => v
            .as_ref()
            .map(|v| truncate_cell(v))
            .unwrap_or_else(|| "NULL".into()),
        ColumnData::Guid(v) => text!(v),
        ColumnData::Numeric(v) => text!(v),
        ColumnData::Xml(v) => text!(v),
        ColumnData::Binary(v) => v
            .as_ref()
            .map(|bytes| {
                let mut out = String::from("0x");
                for byte in bytes.iter().take(MAX_CELL_BYTES / 2) {
                    use std::fmt::Write;
                    let _ = write!(out, "{byte:02X}");
                }
                if bytes.len() > MAX_CELL_BYTES / 2 {
                    out.push_str(" [truncated]");
                }
                out
            })
            .unwrap_or_else(|| "NULL".into()),
        ColumnData::DateTime(_) | ColumnData::SmallDateTime(_) | ColumnData::DateTime2(_) => row
            .try_get::<chrono::NaiveDateTime, _>(index)
            .map_err(|e| e.to_string())?
            .map(|v| v.to_string())
            .unwrap_or_else(|| "NULL".into()),
        ColumnData::Date(_) => row
            .try_get::<chrono::NaiveDate, _>(index)
            .map_err(|e| e.to_string())?
            .map(|v| v.to_string())
            .unwrap_or_else(|| "NULL".into()),
        ColumnData::Time(_) => row
            .try_get::<chrono::NaiveTime, _>(index)
            .map_err(|e| e.to_string())?
            .map(|v| v.to_string())
            .unwrap_or_else(|| "NULL".into()),
        ColumnData::DateTimeOffset(_) => row
            .try_get::<chrono::DateTime<chrono::FixedOffset>, _>(index)
            .map_err(|e| e.to_string())?
            .map(|v| v.to_string())
            .unwrap_or_else(|| "NULL".into()),
    };
    Ok(truncate_cell(&value))
}

pub fn completion_message(
    outcome: Result<(), String>,
    had_results: bool,
    rows_returned: u64,
    completed: chrono::DateTime<chrono::Utc>,
) -> (String, bool) {
    let (message, failed) = match outcome {
        Ok(()) if had_results => (format!("({rows_returned} rows returned)"), false),
        Ok(()) => (
            "Commands completed successfully.\nAffected-row counts are unavailable.".into(),
            false,
        ),
        Err(error) => (
            format!(
                "Query failed: {error}\nEarlier statements may have completed. The connection will be closed; any open transaction will be rolled back by SQL Server."
            ),
            true,
        ),
    };
    (
        format!("{message}\n\nCompletion time: {}", completed.to_rfc3339()),
        failed,
    )
}

pub async fn run_sql(
    client: &mut tiberius::Client<tokio_util::compat::Compat<tokio::net::TcpStream>>,
    sql: &str,
) -> QueryResult {
    let mut result = QueryResult::default();
    let mut rows_returned: u64 = 0;
    let mut had_results = false;
    let outcome: Result<(), String> = async {
        let mut stream = client.simple_query(sql).await.map_err(|e| e.to_string())?;
        let mut budget = ResultBudget::default();
        let mut current_set = None;
        while let Some(item) = stream.try_next().await.map_err(|e| e.to_string())? {
            match item {
                tiberius::QueryItem::Metadata(meta) => {
                    had_results = true;
                    current_set = None;
                    let columns = meta.columns();
                    let size = columns
                        .iter()
                        .map(|c| c.name().len().min(MAX_CELL_BYTES) + std::mem::size_of::<String>())
                        .sum::<usize>();
                    if result.sets.len() >= MAX_SETS
                        || columns.len() > MAX_COLUMNS
                        || !budget.reserve(size, false)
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
                tiberius::QueryItem::Row(row) => {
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
                    let values = (0..row.len())
                        .map(|i| display_cell(&row, i))
                        .collect::<Result<Vec<_>, _>>()?;
                    let size = values
                        .iter()
                        .map(|v| v.len() + std::mem::size_of::<String>())
                        .sum::<usize>()
                        + std::mem::size_of::<Vec<String>>();
                    if !budget.reserve(size, true) {
                        set.truncated = true;
                        result.truncated = true;
                        continue;
                    }
                    set.rows.push(values);
                }
            }
        }
        Ok(())
    }
    .await;
    let completed = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
    (result.message, result.failed) =
        completion_message(outcome, had_results, rows_returned, completed);
    result
}

pub async fn transaction_open(
    client: &mut tiberius::Client<tokio_util::compat::Compat<tokio::net::TcpStream>>,
) -> Result<bool, String> {
    let row = client
        .simple_query("SELECT XACT_STATE()")
        .await
        .map_err(|error| error.to_string())?
        .into_row()
        .await
        .map_err(|error| error.to_string())?
        .ok_or("Transaction-state check returned no row.")?;
    let state: i32 = row
        .try_get(0)
        .map_err(|error| error.to_string())?
        .ok_or("Transaction-state check returned NULL.")?;
    match state {
        -1 | 1 => Ok(true),
        0 => Ok(false),
        _ => Err(format!("Unexpected transaction state: {state}")),
    }
}
