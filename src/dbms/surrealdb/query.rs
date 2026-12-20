use crate::dbms::query::{
    MAX_CELL_BYTES, MAX_COLUMNS, MAX_ROWS, MAX_SETS, QueryBackend, QueryResult, ResultBudget,
    ResultSet, header_size, row_size, truncate_cell,
};
use crate::vault::Profile;
use serde_json::Value;
use std::collections::BTreeSet;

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

impl QueryBackend for Backend {
    fn connect(&mut self) -> Result<(), String> {
        let runtime = super::runtime()?;
        let connection = super::Connection::new(&self.profile)?;
        runtime.block_on(connection.info("INFO FOR DB;"))?;
        self.runtime = Some(runtime);
        Ok(())
    }

    fn execute(&mut self, sql: &str) -> QueryResult {
        if sql.trim().is_empty() {
            return QueryResult {
                failed: true,
                message: "Enter a SurrealQL query.".into(),
                ..Default::default()
            };
        }
        let result = (|| {
            let runtime = self.runtime.as_ref().ok_or("Not connected to SurrealDB.")?;
            let connection = super::Connection::new(&self.profile)?;
            let responses = runtime.block_on(connection.execute(sql)).map_err(|error| {
                format!("{error} The query may already have changed the database; verify its state before retrying.")
            })?;
            render(responses, &self.profile.password)
        })();
        match result {
            Ok(result) => result,
            Err(error) => QueryResult {
                failed: true,
                message: format!("SurrealDB query failed: {error}"),
                ..Default::default()
            },
        }
    }

    fn close(&mut self) {
        self.runtime = None;
    }
}

fn render(responses: Vec<Value>, password: &str) -> Result<QueryResult, String> {
    if responses.is_empty() {
        return Err(
            "The server returned no statement results; verify database state before retrying."
                .into(),
        );
    }
    let mut result = QueryResult::default();
    let mut budget = ResultBudget::default();
    let mut errors = Vec::new();
    let count = responses.len();
    for (index, response) in responses.iter().enumerate() {
        match response.get("status").and_then(Value::as_str) {
            Some("OK") => {
                let value = response.get("result").ok_or_else(|| {
                    format!(
                        "Statement {} returned no result; verify database state before retrying.",
                        index + 1
                    )
                })?;
                if result.sets.len() >= MAX_SETS {
                    result.truncated = true;
                    continue;
                }
                let set = render_set(value, &mut budget).map_err(|error| {
                    format!("Statement {}: {error} The query may already have changed the database; verify its state before retrying.", index + 1)
                })?;
                result.truncated |= set.truncated;
                result.sets.push(set);
            }
            Some("ERR") => {
                let error = response.get("result").and_then(Value::as_str)
                    .ok_or_else(|| format!("Statement {} returned an invalid error; verify database state before retrying.", index + 1))?;
                errors.push(format!(
                    "Statement {}: {}",
                    index + 1,
                    error.replace(password, "[redacted]")
                ));
            }
            _ => {
                return Err(format!(
                    "Statement {} returned an invalid status; verify database state before retrying.",
                    index + 1
                ));
            }
        }
    }
    result.failed = !errors.is_empty();
    result.message = if errors.is_empty() {
        format!(
            "{count} statement result(s) returned{}.",
            if result.truncated { " (truncated)" } else { "" }
        )
    } else {
        format!(
            "{} Other statements may have succeeded; verify database state before retrying.",
            errors.join("\n")
        )
    };
    Ok(result)
}

fn render_set(value: &Value, budget: &mut ResultBudget) -> Result<ResultSet, String> {
    let single = [value];
    let rows: Vec<&Value> = match value {
        Value::Array(values) => values.iter().take(MAX_ROWS + 1).collect(),
        _ => single.to_vec(),
    };
    let object_rows = rows.iter().all(|row| row.is_object());
    let mut names = BTreeSet::new();
    if object_rows {
        for row in rows.iter().take(MAX_ROWS) {
            for name in row.as_object().expect("checked object rows").keys() {
                names.insert(name.as_str());
                if names.len() > MAX_COLUMNS {
                    return Err("The result has too many columns.".into());
                }
            }
        }
    } else {
        names.insert("value");
    }
    if !budget.reserve(header_size(names.iter().copied()), false) {
        return Err("Result headers exceed the size limit.".into());
    }
    let mut set = ResultSet {
        columns: names.iter().map(|name| truncate_cell(name)).collect(),
        truncated: rows.len() > MAX_ROWS || names.iter().any(|name| name.len() > MAX_CELL_BYTES),
        ..Default::default()
    };
    for row in rows.iter().take(MAX_ROWS) {
        let cells = if object_rows {
            let object = row.as_object().expect("checked object rows");
            names
                .iter()
                .map(|name| {
                    object
                        .get(*name)
                        .map_or_else(|| ("NONE".to_owned(), false), display_value)
                })
                .collect::<Vec<_>>()
        } else {
            vec![display_value(row)]
        };
        let cell_truncated = cells.iter().any(|(_, truncated)| *truncated);
        let values = cells
            .into_iter()
            .map(|(value, _)| value)
            .collect::<Vec<_>>();
        if !budget.reserve(row_size(&values), true) {
            set.truncated = true;
            break;
        }
        set.truncated |= cell_truncated;
        set.rows.push(values);
    }
    Ok(set)
}

fn display_value(value: &Value) -> (String, bool) {
    let text = match value {
        Value::String(text) => std::borrow::Cow::Borrowed(text.as_str()),
        value => std::borrow::Cow::Owned(value.to_string()),
    };
    (truncate_cell(&text), text.len() > MAX_CELL_BYTES)
}
