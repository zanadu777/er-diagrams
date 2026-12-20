use crate::dbms::query::{
    MAX_CELL_BYTES, MAX_COLUMNS, MAX_SETS, QueryBackend, QueryResult, ResultBudget, ResultSet,
    header_size, row_size, truncate_cell,
};
use gluesql::core::{
    data::Value,
    prelude::{Glue, Payload, PayloadVariable, parse, translate},
    store::Transaction,
};
use std::{collections::BTreeSet, path::PathBuf};

pub struct Backend {
    path: PathBuf,
    connected: bool,
}

impl Backend {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            connected: false,
        }
    }
}

impl QueryBackend for Backend {
    fn connect(&mut self) -> Result<(), String> {
        super::import::open(&self.path)?;
        self.connected = true;
        Ok(())
    }

    fn execute(&mut self, sql: &str) -> QueryResult {
        if !self.connected {
            return failure("Not connected to GlueSQL.".into());
        }
        run(&self.path, sql).unwrap_or_else(failure)
    }

    fn close(&mut self) {
        self.connected = false;
    }
}

fn failure(message: String) -> QueryResult {
    QueryResult {
        failed: true,
        message: format!("GlueSQL query failed: {message}"),
        ..Default::default()
    }
}

fn run(path: &std::path::Path, sql: &str) -> Result<QueryResult, String> {
    let statements = parse(sql).map_err(|error| error.to_string())?;
    if statements.is_empty() {
        return Err("Enter a GlueSQL statement.".into());
    }
    let mut glue = Glue::new(super::import::open(path)?);
    let mut result = QueryResult::default();
    let mut budget = ResultBudget::default();
    let mut messages = Vec::new();
    let mut transaction_open = false;
    macro_rules! add_result {
        ($labels:expr, $rows:expr) => {
            if let Err(error) = add_set(&mut result, &mut budget, $labels, $rows) {
                if transaction_open {
                    if let Err(rollback) = glue.storage.rollback() {
                        return Err(format!("{error} Rollback also failed: {rollback}"));
                    }
                    return Err(format!("{error} The open transaction was rolled back."));
                }
                return Err(error);
            }
        };
    }
    for (index, statement) in statements.iter().enumerate() {
        let payload =
            translate(statement).and_then(|statement| glue.execute_stmt(statement.into()));
        let payload = match payload {
            Ok(payload) => payload,
            Err(error) => {
                if transaction_open {
                    if let Err(rollback) = glue.storage.rollback() {
                        return Err(format!(
                            "Statement {} failed: {error}. Rollback also failed: {rollback}. Earlier statements may have committed; verify the database before retrying.",
                            index + 1
                        ));
                    }
                    transaction_open = false;
                    messages.push("Open transaction rolled back.".into());
                }
                result.failed = true;
                messages.push(format!(
                    "Statement {} failed: {error}. Earlier statements may have committed.",
                    index + 1
                ));
                break;
            }
        };
        match payload {
            Payload::StartTransaction => {
                transaction_open = true;
                messages.push("Transaction started.".into());
            }
            Payload::Commit => {
                transaction_open = false;
                messages.push("Transaction committed.".into());
            }
            Payload::Rollback => {
                transaction_open = false;
                messages.push("Transaction rolled back.".into());
            }
            Payload::Select { labels, rows } => {
                add_result!(labels, rows);
            }
            Payload::SelectMap(rows) => {
                let mut names = BTreeSet::new();
                for row in &rows {
                    for name in row.keys() {
                        names.insert(name.clone());
                        if names.len() > MAX_COLUMNS {
                            if transaction_open {
                                glue.storage.rollback().map_err(|error| format!("The result has too many columns and rollback failed: {error}. Earlier statements may have committed."))?;
                                return Err("The result has too many columns; the open transaction was rolled back. Earlier statements may have committed.".into());
                            }
                            return Err("The result has too many columns; earlier statements may have committed.".into());
                        }
                    }
                }
                let labels: Vec<_> = names.into_iter().collect();
                let rows = rows
                    .into_iter()
                    .map(|mut row| {
                        labels
                            .iter()
                            .map(|name| row.remove(name).unwrap_or(Value::Null))
                            .collect()
                    })
                    .collect();
                add_result!(labels, rows);
            }
            Payload::ShowColumns(columns) => {
                let rows = columns
                    .into_iter()
                    .map(|(name, kind)| vec![Value::Str(name), Value::Str(kind.to_string())])
                    .collect();
                add_result!(vec!["name".into(), "type".into()], rows);
            }
            Payload::ShowVariable(variable) => {
                let values = match variable {
                    PayloadVariable::Tables(values) | PayloadVariable::Functions(values) => values,
                    PayloadVariable::Version(value) => vec![value],
                };
                let rows = values
                    .into_iter()
                    .map(|value| vec![Value::Str(value)])
                    .collect();
                add_result!(vec!["value".into()], rows);
            }
            other => messages.push(format!("{other:?}")),
        }
    }
    if transaction_open {
        glue.storage
            .rollback()
            .map_err(|error| format!("Could not roll back the unfinished transaction: {error}"))?;
        result.failed = true;
        messages.push(
            "Unfinished transaction rolled back; include COMMIT or ROLLBACK in the same execution."
                .into(),
        );
    }
    if messages.is_empty() {
        messages.push("Query completed.".into());
    }
    result.message = messages.join("\n");
    result.transaction_open = Some(false);
    Ok(result)
}

fn add_set(
    result: &mut QueryResult,
    budget: &mut ResultBudget,
    labels: Vec<String>,
    rows: Vec<Vec<Value>>,
) -> Result<(), String> {
    if labels.len() > MAX_COLUMNS {
        return Err(
            "The result has too many columns; earlier statements may have committed.".into(),
        );
    }
    if result.sets.len() >= MAX_SETS {
        result.truncated = true;
        return Ok(());
    }
    if !budget.reserve(header_size(labels.iter().map(String::as_str)), false) {
        return Err(
            "Result headers exceed the size limit; earlier statements may have committed.".into(),
        );
    }
    let mut set = ResultSet {
        columns: labels.iter().map(|label| truncate_cell(label)).collect(),
        truncated: labels.iter().any(|label| label.len() > MAX_CELL_BYTES),
        ..Default::default()
    };
    for row in rows {
        if row.len() != labels.len() {
            return Err(
                "Invalid GlueSQL result row width; earlier statements may have committed.".into(),
            );
        }
        let values = row.into_iter().map(format_value).collect::<Vec<_>>();
        if !budget.reserve(row_size(&values), true) {
            set.truncated = true;
            break;
        }
        set.rows.push(values);
    }
    result.truncated |= set.truncated;
    result.sets.push(set);
    Ok(())
}

fn format_value(value: Value) -> String {
    let text = match value {
        Value::Null => "NULL".into(),
        Value::Str(value) => value,
        Value::Bool(v) => v.to_string(),
        Value::I8(v) => v.to_string(),
        Value::I16(v) => v.to_string(),
        Value::I32(v) => v.to_string(),
        Value::I64(v) => v.to_string(),
        Value::I128(v) => v.to_string(),
        Value::U8(v) => v.to_string(),
        Value::U16(v) => v.to_string(),
        Value::U32(v) => v.to_string(),
        Value::U64(v) => v.to_string(),
        Value::U128(v) => v.to_string(),
        Value::F32(v) => v.to_string(),
        Value::F64(v) => v.to_string(),
        Value::Decimal(v) => v.to_string(),
        Value::Inet(v) => v.to_string(),
        Value::Date(v) => v.to_string(),
        Value::Timestamp(v) => v.to_string(),
        Value::Time(v) => v.to_string(),
        Value::Uuid(v) => format!(
            "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
            v >> 96,
            (v >> 80) & 0xffff,
            (v >> 64) & 0xffff,
            (v >> 48) & 0xffff,
            v & 0xffffffffffff
        ),
        Value::Bytea(bytes) => {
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
        other => format!("{other:?}"),
    };
    truncate_cell(&text)
}
