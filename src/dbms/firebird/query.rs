use crate::dbms::query::{
    MAX_COLUMNS, QueryBackend, QueryResult, ResultBudget, ResultSet, header_size, row_size,
    truncate_cell,
};
use crate::diagram::models::DatabaseSource;
use crate::vault::Profile;
use rsfbclient::{Execute, SimpleConnection, SqlType};
use std::fmt::Write;

pub fn connect(profile: &Profile) -> Result<SimpleConnection, String> {
    if profile.host.trim().is_empty()
        || profile.database.trim().is_empty()
        || profile.username.trim().is_empty()
    {
        return Err("Enter the Firebird server host, database path or alias, and username.".into());
    }
    let port = profile
        .port
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|p| *p != 0)
        .ok_or("Enter a valid Firebird TCP port.")?;
    rsfbclient::builder_pure_rust()
        .host(profile.host.trim())
        .port(port)
        .db_name(&profile.database)
        .user(&profile.username)
        .pass(&profile.password)
        .connect()
        .map(Into::into)
        .map_err(|error| format!("Could not connect to Firebird: {error}"))
}
pub fn connect_source(
    source: &DatabaseSource,
    profile: Option<&Profile>,
) -> Result<SimpleConnection, String> {
    match source {
        DatabaseSource::Firebird { .. } => {
            connect(profile.ok_or("The Firebird connection profile is missing.")?)
        }
        DatabaseSource::FirebirdFile { path } => super::embedded::connect(path),
        _ => Err("The source is not a Firebird database.".into()),
    }
}
pub struct Backend {
    source: DatabaseSource,
    profile: Option<Profile>,
    connection: Option<SimpleConnection>,
    transaction_open: bool,
}
impl Backend {
    pub fn new(source: DatabaseSource, profile: Option<Profile>) -> Self {
        Self {
            source,
            profile,
            connection: None,
            transaction_open: false,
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
        if self.connection.is_none() {
            self.connection = Some(connect_source(&self.source, self.profile.as_ref())?);
        }
        Ok(())
    }
    fn execute(&mut self, sql: &str) -> QueryResult {
        let statements =
            match sqlparser::parser::Parser::parse_sql(&sqlparser::dialect::GenericDialect {}, sql)
            {
                Ok(s) if s.len() == 1 => s,
                Ok(_) => {
                    return QueryResult {
                        failed: true,
                        message: "Execute exactly one Firebird statement at a time.".into(),
                        ..Default::default()
                    };
                }
                Err(error) => {
                    return QueryResult {
                        failed: true,
                        message: format!("Cannot safely classify Firebird statement: {error}"),
                        ..Default::default()
                    };
                }
            };
        let control = match &statements[0] {
            sqlparser::ast::Statement::StartTransaction {
                modes,
                statements,
                has_end_keyword,
                modifier,
                ..
            } if modes.is_empty()
                && statements.is_empty()
                && !has_end_keyword
                && modifier.is_none() =>
            {
                Some("begin")
            }
            sqlparser::ast::Statement::Commit {
                chain: false,
                modifier: None,
                ..
            } => Some("commit"),
            sqlparser::ast::Statement::Rollback {
                chain: false,
                savepoint: None,
            } => Some("rollback"),
            _ => None,
        };
        if control.is_none()
            && matches!(
                statements[0],
                sqlparser::ast::Statement::StartTransaction { .. }
                    | sqlparser::ast::Statement::Commit { .. }
                    | sqlparser::ast::Statement::Rollback { .. }
                    | sqlparser::ast::Statement::Savepoint { .. }
                    | sqlparser::ast::Statement::ReleaseSavepoint { .. }
                    | sqlparser::ast::Statement::Set(sqlparser::ast::Set::SetTransaction { .. })
            )
        {
            return QueryResult { failed: true, message: "Firebird supports BEGIN, COMMIT, and ROLLBACK in query tabs, but transaction options, chaining, and savepoints are not supported.".into(), ..Default::default() };
        }
        let Some(connection) = self.connection.as_mut() else {
            return QueryResult {
                failed: true,
                message: "Not connected to Firebird.".into(),
                ..Default::default()
            };
        };
        if let Some(control) = control {
            if control == "begin" && self.transaction_open {
                return QueryResult {
                    failed: true,
                    message: "A Firebird transaction is already open.".into(),
                    ..Default::default()
                };
            }
            if control != "begin" && !self.transaction_open {
                return QueryResult {
                    failed: true,
                    message: "No Firebird transaction is open.".into(),
                    ..Default::default()
                };
            }
            let result = match control {
                "begin" => connection.begin_transaction(),
                "commit" => connection.commit(),
                _ => connection.rollback(),
            };
            return match result {
                Ok(()) => {
                    self.transaction_open = control == "begin";
                    QueryResult {
                        message: format!("Firebird transaction {control} completed."),
                        transaction_open: Some(self.transaction_open),
                        ..Default::default()
                    }
                }
                Err(error) => {
                    let rollback = if self.transaction_open {
                        connection.rollback().err().map(|error| error.to_string())
                    } else {
                        None
                    };
                    self.transaction_open = false;
                    self.connection = None;
                    let cleanup = rollback.map(|error| format!(" Rollback also failed: {error}; the server transaction may remain open until disconnect.")).unwrap_or_default();
                    QueryResult {
                        failed: true,
                        message: format!(
                            "Firebird transaction {control} failed: {error}.{cleanup} The outcome may be uncertain; verify the database before retrying."
                        ),
                        ..Default::default()
                    }
                }
            };
        }
        let returning = match &statements[0] {
            sqlparser::ast::Statement::Insert(insert) => insert.returning.is_some(),
            sqlparser::ast::Statement::Update { returning, .. } => returning.is_some(),
            sqlparser::ast::Statement::Delete(delete) => delete.returning.is_some(),
            _ => false,
        };
        let outcome = if returning {
            if self.transaction_open {
                returning_rows(connection, sql)
            } else {
                run_returning_transaction(connection, sql)
            }
        } else if matches!(statements[0], sqlparser::ast::Statement::Query(_)) {
            if self.transaction_open {
                read_rows(connection, sql)
            } else {
                read_rows_transaction(connection, sql)
            }
        } else {
            connection
                .execute(sql, ())
                .map(|count| QueryResult {
                    message: format!("Statement completed ({count} rows affected)."),
                    transaction_open: Some(false),
                    ..Default::default()
                })
                .map_err(|e| e.to_string())
        };
        match outcome {
            Ok(mut result) => {
                result.transaction_open = Some(self.transaction_open);
                result
            }
            Err(error) => {
                let rollback = if self.transaction_open {
                    connection.rollback().err().map(|error| error.to_string())
                } else {
                    None
                };
                self.transaction_open = false;
                self.connection = None;
                let cleanup = rollback.map(|error| format!(" Rollback also failed: {error}; the server transaction may remain open until disconnect.")).unwrap_or_default();
                QueryResult {
                    failed: true,
                    message: format!(
                        "Firebird query failed: {error}.{cleanup} Changes may have been committed; verify the database before retrying."
                    ),
                    ..Default::default()
                }
            }
        }
    }
    fn close(&mut self) {
        if self.transaction_open {
            if let Some(connection) = &mut self.connection {
                if let Err(error) = connection.rollback() {
                    eprintln!(
                        "Firebird transaction rollback failed: {error}; the server transaction may remain open until disconnect."
                    );
                }
            }
        }
        self.transaction_open = false;
        self.connection = None;
    }
}
fn run_returning_transaction(
    connection: &mut SimpleConnection,
    sql: &str,
) -> Result<QueryResult, String> {
    connection
        .begin_transaction()
        .map_err(|error| error.to_string())?;
    match returning_rows(connection, sql) {
        Ok(result) => {
            connection
                .commit()
                .map_err(|error| format!("Could not commit statement: {error}"))?;
            Ok(result)
        }
        Err(error) => match connection.rollback() {
            Ok(()) => Err(error),
            Err(rollback) => Err(format!("{error}; rollback also failed: {rollback}")),
        },
    }
}

fn returning_rows(connection: &mut SimpleConnection, sql: &str) -> Result<QueryResult, String> {
    let description = connection
        .describe_statement(sql, false)
        .map_err(|error| error.to_string())?;
    if description.columns.len() > MAX_COLUMNS {
        return Err("The result has too many columns.".into());
    }
    let names = description
        .columns
        .iter()
        .map(|column| column.name.as_str());
    let mut budget = ResultBudget::default();
    if !budget.reserve(header_size(names), false) {
        return Err("Result headers exceed the size limit.".into());
    }
    match description.statement_type {
        rsfbclient::StmtType::Select | rsfbclient::StmtType::SelectForUpd => {
            read_rows(connection, sql)
        }
        rsfbclient::StmtType::ExecProcedure => {
            let row: rsfbclient::Row = connection
                .execute_returnable(sql, ())
                .map_err(|error| error.to_string())?;
            if row.cols.len() != description.columns.len() {
                return Err("Firebird returned an unexpected number of columns.".into());
            }
            let values = row
                .cols
                .into_iter()
                .map(|column| display(column.value))
                .collect::<Result<Vec<_>, _>>()?;
            let fits = budget.reserve(row_size(&values), true);
            Ok(QueryResult {
                sets: vec![ResultSet {
                    columns: description
                        .columns
                        .iter()
                        .map(|column| truncate_cell(&column.name))
                        .collect(),
                    rows: if fits { vec![values] } else { Vec::new() },
                    truncated: !fits,
                }],
                truncated: !fits,
                message: if fits {
                    "1 row returned.".into()
                } else {
                    "Result truncated.".into()
                },
                ..Default::default()
            })
        }
        _ => Err("The Firebird driver cannot safely return rows for this statement.".into()),
    }
}

fn read_rows_transaction(
    connection: &mut SimpleConnection,
    sql: &str,
) -> Result<QueryResult, String> {
    connection
        .begin_transaction()
        .map_err(|error| error.to_string())?;
    match read_rows(connection, sql) {
        Ok(result) => {
            connection
                .commit()
                .map_err(|error| format!("Could not commit statement: {error}"))?;
            Ok(result)
        }
        Err(error) => match connection.rollback() {
            Ok(()) => Err(error),
            Err(rollback) => Err(format!("{error}; rollback also failed: {rollback}")),
        },
    }
}
fn read_rows(connection: &mut SimpleConnection, sql: &str) -> Result<QueryResult, String> {
    let mut names = Vec::new();
    let rows = connection
        .query_iter_with_columns::<_, rsfbclient::Row>(sql, (), &mut names)
        .map_err(|e| e.to_string())?;
    if names.len() > MAX_COLUMNS {
        return Err("The result has too many columns.".into());
    }
    let mut budget = ResultBudget::default();
    if !budget.reserve(header_size(names.iter().map(String::as_str)), false) {
        return Err("Result headers exceed the size limit.".into());
    }
    let mut set = ResultSet {
        columns: names.into_iter().map(|name| truncate_cell(&name)).collect(),
        ..Default::default()
    };
    for row in rows {
        let row = row.map_err(|e| e.to_string())?;
        if set.truncated {
            continue;
        }
        let values = row
            .cols
            .into_iter()
            .map(|column| display(column.value))
            .collect::<Result<Vec<_>, _>>()?;
        if !budget.reserve(row_size(&values), true) {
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
        transaction_open: Some(false),
        ..Default::default()
    })
}
fn display(value: SqlType) -> Result<String, String> {
    Ok(truncate_cell(&match value {
        SqlType::Null => "NULL".into(),
        SqlType::Text(v) | SqlType::TextBlob(v) => v,
        SqlType::Integer(v) => v.to_string(),
        SqlType::Int128(v) => v.to_string(),
        SqlType::Floating(v) => v.to_string(),
        SqlType::Decimal(v) => v.to_string(),
        SqlType::Timestamp(v) => v.to_string(),
        SqlType::Boolean(v) => v.to_string(),
        SqlType::Binary(v) | SqlType::Octets(v) => {
            let mut out = String::from("0x");
            for byte in v.iter().take(crate::dbms::query::MAX_CELL_BYTES / 2) {
                let _ = write!(out, "{byte:02X}");
            }
            if v.len() > crate::dbms::query::MAX_CELL_BYTES / 2 {
                out.push_str(" [truncated]");
            }
            out
        }
        SqlType::Array(_) => return Err("Firebird array values are not supported.".into()),
    }))
}
