use crate::dbms::query::{
    MAX_COLUMNS, QueryBackend, QueryResult, ResultBudget, ResultSet, header_size, row_size,
    truncate_cell,
};
use crate::dbms::turso::metadata_connection::Row;
use crate::vault::Profile;

pub struct Backend {
    profile: Profile,
    runtime: Option<tokio::runtime::Runtime>,
    connection: Option<::libsql::Connection>,
    query_timeout: std::time::Duration,
}

impl Backend {
    pub fn new(profile: Profile) -> Self {
        Self {
            profile,
            runtime: None,
            connection: None,
            query_timeout: std::time::Duration::from_secs(120),
        }
    }

    #[cfg(feature = "test-support")]
    pub fn with_query_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.query_timeout = timeout;
        self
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
        let runtime = super::transport::runtime()?;
        let connection = runtime.block_on(super::transport::open(&self.profile))?;
        runtime
            .block_on(async {
                tokio::time::timeout(std::time::Duration::from_secs(30), async {
                    let mut rows = connection
                        .query("SELECT 1", ())
                        .await
                        .map_err(|error| error.to_string())?;
                    rows.next()
                        .await
                        .map_err(|error| error.to_string())?
                        .ok_or("libSQL connection check returned no rows.")?;
                    Ok::<_, String>(())
                })
                .await
                .map_err(|_| "libSQL connection check timed out.".to_owned())?
            })
            .map_err(|error| super::transport::redact(error, &self.profile.password))?;
        self.runtime = Some(runtime);
        self.connection = Some(connection);
        Ok(())
    }

    fn execute(&mut self, sql: &str) -> QueryResult {
        if !crate::dbms::query::is_single_sqlite_statement(sql) {
            return QueryResult {
                failed: true,
                message: "Execute exactly one libSQL statement. Compound statements with internal semicolons must be supported by the local SQL parser.".into(),
                ..Default::default()
            };
        }
        let mut timed_out = false;
        let result = match (&self.runtime, &self.connection) {
            (Some(runtime), Some(connection)) => runtime.block_on(async {
                match tokio::time::timeout(self.query_timeout, run(connection, sql)).await {
                    Ok(result) => result,
                    Err(_) => {
                        timed_out = true;
                        Err("The query timed out and disconnected. It may have changed the database; verify its state before retrying. An open server-side transaction may remain until the session expires.".to_owned())
                    }
                }
            }),
            _ => Err("Not connected to libSQL.".into()),
        };
        if timed_out || result.is_err() {
            self.close();
        }
        match result {
            Ok(result) => result,
            Err(error) => QueryResult {
                failed: true,
                message: format!(
                    "libSQL query failed: {}. The connection was discarded; the statement may have changed the database, and an open server-side transaction may remain until the session expires. Verify the database before retrying",
                    super::transport::redact(error, &self.profile.password)
                ),
                ..Default::default()
            },
        }
    }

    fn close(&mut self) {
        self.connection = None;
        self.runtime = None;
    }
}

async fn run(connection: &::libsql::Connection, sql: &str) -> Result<QueryResult, String> {
    let statement = connection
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
            transaction_open: Some(!connection.is_autocommit()),
            ..Default::default()
        });
    }
    let mut rows = statement
        .query(())
        .await
        .map_err(|error| error.to_string())?;
    let count = usize::try_from(rows.column_count()).map_err(|_| "Invalid libSQL column count.")?;
    if count > MAX_COLUMNS {
        return Err("The result has too many columns.".into());
    }
    let names = (0..count)
        .map(|index| {
            rows.column_name(index as i32)
                .map(str::to_owned)
                .ok_or("Missing libSQL result column name.".to_owned())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut budget = ResultBudget::default();
    if !budget.reserve(header_size(names.iter().map(String::as_str)), false) {
        return Err("Result headers exceed the size limit.".into());
    }
    let mut set = ResultSet {
        columns: names.iter().map(|name| truncate_cell(name)).collect(),
        ..Default::default()
    };
    while let Some(row) = rows.next().await.map_err(|error| error.to_string())? {
        let values = (0..count)
            .map(|index| {
                row.value(index)
                    .map(crate::dbms::turso::query::display_value)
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
        // Cursor queries do not update libSQL's cached server transaction state.
        transaction_open: None,
        ..Default::default()
    })
}
