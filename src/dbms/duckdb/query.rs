use crate::dbms::query::{
    MAX_COLUMNS, QueryBackend, QueryResult, ResultBudget, ResultSet, header_size, row_size,
    truncate_cell,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};

type SharedConnection = Arc<Mutex<duckdb::Connection>>;
static DATABASES: OnceLock<Mutex<HashMap<PathBuf, Weak<Mutex<duckdb::Connection>>>>> =
    OnceLock::new();

pub struct DbConnection {
    connection: duckdb::Connection,
    _database: SharedConnection,
}
impl std::ops::Deref for DbConnection {
    type Target = duckdb::Connection;
    fn deref(&self) -> &Self::Target {
        &self.connection
    }
}

pub fn open(path: &Path) -> Result<DbConnection, String> {
    if !path.is_file() {
        return Err(format!(
            "DuckDB database '{}' does not exist.",
            path.display()
        ));
    }
    let path = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
    let mut databases = DATABASES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .map_err(|_| "DuckDB connection registry is unavailable.")?;
    databases.retain(|_, database| database.strong_count() > 0);
    let database = match databases.get(&path).and_then(Weak::upgrade) {
        Some(database) => database,
        None => {
            let connection = duckdb::Connection::open(&path)
                .map_err(|e| format!("Could not open DuckDB database '{}': {e}", path.display()))?;
            let database = Arc::new(Mutex::new(connection));
            databases.insert(path, Arc::downgrade(&database));
            database
        }
    };
    let connection = database
        .lock()
        .map_err(|_| "DuckDB connection is unavailable.")?
        .try_clone()
        .map_err(|e| e.to_string())?;
    Ok(DbConnection {
        connection,
        _database: database,
    })
}
pub struct Backend {
    path: PathBuf,
    connection: Option<DbConnection>,
    transaction_open: Option<bool>,
}
impl Backend {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            connection: None,
            transaction_open: Some(false),
        }
    }
}
impl QueryBackend for Backend {
    fn connect(&mut self) -> Result<(), String> {
        if self.connection.is_none() {
            self.connection = Some(open(&self.path)?);
        }
        Ok(())
    }
    fn execute(&mut self, sql: &str) -> QueryResult {
        if let Err(error) = super::parser::require_single_statement(sql) {
            return QueryResult {
                failed: true,
                message: error,
                ..Default::default()
            };
        }
        let statement = match sqlparser::parser::Parser::parse_sql(
            &sqlparser::dialect::DuckDbDialect {},
            sql,
        ) {
            Ok(mut statements) if statements.len() == 1 => Some(statements.remove(0)),
            _ => None,
        };
        let result = match &self.connection {
            Some(connection) => run(connection, sql),
            None => Err("Not connected to DuckDB.".into()),
        };
        match result {
            Ok(mut result) => {
                match statement {
                    Some(sqlparser::ast::Statement::StartTransaction { .. }) => {
                        self.transaction_open = Some(true);
                    }
                    Some(sqlparser::ast::Statement::Commit { chain, .. })
                    | Some(sqlparser::ast::Statement::Rollback {
                        chain,
                        savepoint: None,
                    }) => {
                        self.transaction_open = Some(chain);
                    }
                    None => self.transaction_open = None,
                    _ => {}
                }
                result.transaction_open = self.transaction_open;
                result
            }
            Err(error) => {
                self.close();
                QueryResult {
                    failed: true,
                    message: format!("DuckDB query failed: {error}"),
                    ..Default::default()
                }
            }
        }
    }
    fn close(&mut self) {
        self.connection = None;
        self.transaction_open = Some(false);
    }
}
fn run(connection: &duckdb::Connection, sql: &str) -> Result<QueryResult, String> {
    let mut statement = connection.prepare(sql).map_err(|e| e.to_string())?;
    let mut stream = statement.stream_arrow([]).map_err(|e| e.to_string())?;
    let schema = stream.get_schema();
    let names: Vec<_> = schema.fields().iter().map(|f| f.name().clone()).collect();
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
    for batch in &mut stream {
        let batch = batch.map_err(|e| e.to_string())?;
        if set.truncated {
            continue;
        }
        for row in 0..batch.num_rows() {
            let values = batch
                .columns()
                .iter()
                .map(|column| {
                    if column.is_null(row) {
                        Ok("NULL".into())
                    } else {
                        duckdb::arrow::util::display::array_value_to_string(column.as_ref(), row)
                            .map(|s| truncate_cell(&s))
                            .map_err(|e| e.to_string())
                    }
                })
                .collect::<Result<Vec<_>, String>>()?;
            if !budget.reserve(row_size(&values), true) {
                set.truncated = true;
                break;
            }
            set.rows.push(values);
        }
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
