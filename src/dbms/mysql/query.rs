use crate::dbms::query::{
    MAX_COLUMNS, MAX_SETS, QueryBackend, QueryResult, ResultBudget, ResultSet, header_size,
    row_size, truncate_cell,
};
use crate::diagram::models::Dbms;
use crate::vault::Profile;
use mysql_async::{Conn, Value, prelude::Queryable};

pub struct MySqlBackend {
    profile: Option<Profile>,
    expected: Dbms,
    runtime: Option<tokio::runtime::Runtime>,
    conn: Option<Conn>,
}

impl MySqlBackend {
    pub fn new(profile: Profile, expected: Dbms) -> Self {
        Self {
            profile: Some(profile),
            expected,
            runtime: None,
            conn: None,
        }
    }
}

impl QueryBackend for MySqlBackend {
    fn connect(&mut self) -> Result<(), String> {
        if self.conn.is_some() {
            return Ok(());
        }
        let profile = self
            .profile
            .take()
            .ok_or("Connection profile is no longer available.")?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("Could not start SQL runtime: {e}"))?;
        let conn = runtime
            .block_on(async {
                tokio::time::timeout(
                    std::time::Duration::from_secs(60),
                    super::import::connect(&profile, self.expected),
                )
                .await
            })
            .map_err(|_| "Connection timed out.")??;
        self.runtime = Some(runtime);
        self.conn = Some(conn);
        Ok(())
    }

    fn execute(&mut self, sql: &str) -> QueryResult {
        let (Some(runtime), Some(conn)) = (&self.runtime, &mut self.conn) else {
            return QueryResult {
                failed: true,
                message: "Not connected.".into(),
                ..Default::default()
            };
        };
        let result = runtime.block_on(run_sql(conn, sql));
        if result.failed {
            self.close();
        }
        result
    }

    fn close(&mut self) {
        if let (Some(runtime), Some(conn)) = (&self.runtime, self.conn.take()) {
            let _ = runtime.block_on(conn.disconnect());
        }
        self.runtime = None;
    }
}

impl Drop for MySqlBackend {
    fn drop(&mut self) {
        self.close();
    }
}

async fn run_sql(conn: &mut Conn, sql: &str) -> QueryResult {
    let mut output = QueryResult::default();
    let run: Result<(), String> = async {
        let mut result = conn.query_iter(sql).await.map_err(|e| e.to_string())?;
        let mut budget = ResultBudget::default();
        let mut rows = 0u64;
        let affected = result.affected_rows();
        while !result.is_empty() {
            let columns: Vec<String> = result
                .columns_ref()
                .iter()
                .map(|c| c.name_str().into_owned())
                .collect();
            let retain = !columns.is_empty()
                && output.sets.len() < MAX_SETS
                && columns.len() <= MAX_COLUMNS
                && budget.reserve(header_size(columns.iter().map(String::as_str)), false);
            let mut set = ResultSet {
                columns: columns.iter().map(|s| truncate_cell(s)).collect(),
                ..Default::default()
            };
            if !retain && !columns.is_empty() {
                output.truncated = true;
            }
            while let Some(row) = result.next().await.map_err(|e| e.to_string())? {
                rows = rows.saturating_add(1);
                if !retain {
                    continue;
                }
                let values: Vec<String> = row.unwrap().into_iter().map(display_value).collect();
                if budget.reserve(row_size(&values), true) {
                    set.rows.push(values);
                } else {
                    set.truncated = true;
                    output.truncated = true;
                }
            }
            if retain {
                output.sets.push(set);
            }
        }
        result.drop_result().await.map_err(|e| e.to_string())?;
        output.message = if output.sets.is_empty() {
            format!("({affected} rows affected)")
        } else {
            format!("({rows} rows returned)")
        };
        Ok(())
    }
    .await;
    if let Err(error) = run {
        output.failed = true;
        output.message = format!(
            "Query failed: {error}\nEarlier statements may have completed. The connection is closed."
        );
    }
    output
}

fn display_value(value: Value) -> String {
    let text = match value {
        Value::NULL => "NULL".into(),
        Value::Bytes(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Value::Int(n) => n.to_string(),
        Value::UInt(n) => n.to_string(),
        Value::Float(n) => n.to_string(),
        Value::Double(n) => n.to_string(),
        Value::Date(y, m, d, h, min, s, micros) => {
            format!("{y:04}-{m:02}-{d:02} {h:02}:{min:02}:{s:02}.{micros:06}")
        }
        Value::Time(negative, days, h, min, s, micros) => format!(
            "{}{:02}:{min:02}:{s:02}.{micros:06}",
            if negative { "-" } else { "" },
            days * 24 + u32::from(h)
        ),
    };
    truncate_cell(&text)
}
