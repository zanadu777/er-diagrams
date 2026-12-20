use crate::dbms::query::{
    QueryBackend, QueryResult, ResultBudget, ResultSet, header_size, row_size, truncate_cell,
};
use crate::dbms::turso::remote_protocol::CursorEvent;
use crate::dbms::turso::remote_transport::Connection;
use crate::vault::Profile;

pub struct Backend {
    profile: Profile,
    runtime: Option<tokio::runtime::Runtime>,
    connection: Option<Connection>,
}

impl Backend {
    pub fn new(profile: Profile) -> Self {
        Self {
            profile,
            runtime: None,
            connection: None,
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.close();
    }
}

impl QueryBackend for Backend {
    fn connect(&mut self) -> Result<(), String> {
        if self.runtime.is_some() {
            return Ok(());
        }
        let runtime = super::runtime()?;
        let mut connection = super::open(&self.profile)?;
        runtime.block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(30), async {
                let mut row = false;
                connection
                    .query("SELECT 1", |event| {
                        if matches!(event, CursorEvent::Row(_)) {
                            row = true;
                        }
                        Ok(())
                    })
                    .await?;
                if !row {
                    connection.close().await?;
                    return Err::<(), String>("Turso connection check returned no rows.".into());
                }
                Ok(())
            })
            .await
            .map_err(|_| "Turso connection check timed out.".to_owned())?
        })?;
        self.runtime = Some(runtime);
        self.connection = Some(connection);
        Ok(())
    }

    fn execute(&mut self, sql: &str) -> QueryResult {
        if !crate::dbms::query::is_single_sqlite_statement(sql) {
            return QueryResult {
                failed: true,
                message: "Execute exactly one Turso statement. Compound statements with internal semicolons must be supported by the local SQL parser. If the query session disconnects, an open transaction is rolled back only if the server receives the close request.".into(),
                ..Default::default()
            };
        }
        let result: Result<QueryResult, String> = match (&self.runtime, &mut self.connection) {
            (Some(runtime), Some(connection)) => runtime.block_on(async {
                tokio::time::timeout(std::time::Duration::from_secs(120), async {
                    let mut result = run(connection, sql).await?;
                    result.transaction_open = Some(!connection.is_autocommit().await?);
                    Ok(result)
                })
                .await
                .map_err(|_| "Turso query timed out; the connection was discarded.".to_owned())?
            }),
            _ => Err("Not connected to Turso.".into()),
        };
        match result {
            Ok(result) => result,
            Err(error) => {
                self.connection = None;
                self.runtime = None;
                QueryResult {
                    failed: true,
                    message: format!(
                        "Turso query failed: {error}. The statement may have changed the database; verify its state before retrying. An open server-side transaction may remain until the session expires."
                    ),
                    ..Default::default()
                }
            }
        }
    }

    fn close(&mut self) {
        if let (Some(runtime), Some(mut connection)) = (&self.runtime, self.connection.take()) {
            let result = runtime.block_on(async {
                tokio::time::timeout(std::time::Duration::from_secs(5), connection.close()).await
            });
            match result {
                Ok(Ok(())) => {}
                Ok(Err(error)) => eprintln!(
                    "Could not close remote Turso session: {error}; an open transaction may remain until expiry."
                ),
                Err(_) => eprintln!(
                    "Closing remote Turso session timed out; an open transaction may remain until expiry."
                ),
            }
        }
        self.runtime = None;
    }
}

async fn run(connection: &mut Connection, sql: &str) -> Result<QueryResult, String> {
    let mut budget = ResultBudget::default();
    let mut set = ResultSet::default();
    let mut has_columns = false;
    connection
        .query(sql, |event| {
            match event {
                CursorEvent::Columns(columns) => {
                    let names = columns
                        .into_iter()
                        .map(|name| name.unwrap_or_default())
                        .collect::<Vec<_>>();
                    if !budget.reserve(header_size(names.iter().map(String::as_str)), false) {
                        return Err("Result headers exceed the size limit.".into());
                    }
                    has_columns = !names.is_empty();
                    set.columns = names.iter().map(|name| truncate_cell(name)).collect();
                }
                CursorEvent::Row(values) if !set.truncated => {
                    let values = values
                        .into_iter()
                        .map(crate::dbms::turso::query::display_value)
                        .collect::<Vec<_>>();
                    if budget.reserve(row_size(&values), true) {
                        set.rows.push(values);
                    } else {
                        set.truncated = true;
                    }
                }
                _ => {}
            }
            Ok(())
        })
        .await?;
    let truncated = set.truncated;
    Ok(QueryResult {
        message: if has_columns {
            format!(
                "{} row(s) returned{}.",
                set.rows.len(),
                if truncated { " (truncated)" } else { "" }
            )
        } else {
            "Statement completed.".into()
        },
        sets: if has_columns { vec![set] } else { Vec::new() },
        truncated,
        ..Default::default()
    })
}
