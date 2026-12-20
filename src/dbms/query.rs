//! Database-neutral query execution used by query tabs.

pub const MAX_ROWS: usize = 10_000;
pub const MAX_CELL_BYTES: usize = 16_384;
pub const MAX_RESULT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_SETS: usize = 100;
pub const MAX_COLUMNS: usize = 512;

/// Accept one SQLite-family statement without requiring the generic parser to
/// understand every engine-specific construct. Compound statements still need
/// to be recognized by the parser to distinguish their internal semicolons.
pub fn is_single_sqlite_statement(sql: &str) -> bool {
    if sql.as_bytes().contains(&0) {
        return false;
    }
    if let Ok(statements) =
        sqlparser::parser::Parser::parse_sql(&sqlparser::dialect::SQLiteDialect {}, sql)
    {
        return statements.len() == 1;
    }

    let bytes = sql.as_bytes();
    let mut i = 0;
    let mut has_statement = false;
    let mut terminated = false;
    while i < bytes.len() {
        match bytes[i] {
            b' ' | b'\t' | b'\r' | b'\n' | 0x0b | 0x0c => i += 1,
            b'-' if bytes.get(i + 1) == Some(&b'-') => {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < bytes.len() && &bytes[i..i + 2] != b"*/" {
                    i += 1;
                }
                if i + 1 >= bytes.len() {
                    return false;
                }
                i += 2;
            }
            b';' => {
                if has_statement {
                    terminated = true;
                }
                i += 1;
            }
            quote @ (b'\'' | b'"' | b'`' | b'[') => {
                if terminated {
                    return false;
                }
                has_statement = true;
                let end = if quote == b'[' { b']' } else { quote };
                i += 1;
                let mut closed = false;
                while i < bytes.len() {
                    if bytes[i] == end {
                        i += 1;
                        if quote != b'[' && bytes.get(i) == Some(&end) {
                            i += 1;
                        } else {
                            closed = true;
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                if !closed {
                    return false;
                }
            }
            _ => {
                if terminated {
                    return false;
                }
                has_statement = true;
                i += 1;
            }
        }
    }
    has_statement
}

/// A database-query backend owned by a worker thread.
/// Successful results must report transaction state, or leave it unknown.
/// Closing must release the connection and any open transaction.
pub trait QueryBackend: Send {
    fn connect(&mut self) -> Result<(), String>;
    fn execute(&mut self, sql: &str) -> QueryResult;
    fn close(&mut self);
}

pub fn count_table_rows(
    backend: &mut dyn QueryBackend,
    dialect: &dyn crate::dbms::Dialect,
    schema: Option<&str>,
    table: &str,
) -> Result<u64, String> {
    let name = crate::ddl::table_identity_parts(schema, table, dialect)?
        .into_iter()
        .map(|part| dialect.quote_identifier(part))
        .collect::<Vec<_>>()
        .join(".");
    let sql = format!("SELECT {} FROM {name}", dialect.row_count_expression());
    backend.connect()?;
    let result = backend.execute(&sql);
    backend.close();
    if result.failed {
        return Err(result.message);
    }
    if result.truncated
        || result.sets.len() != 1
        || result.sets[0].columns.len() != 1
        || result.sets[0].rows.len() != 1
        || result.sets[0].rows[0].len() != 1
    {
        return Err("The database returned an unexpected row count result.".into());
    }
    result.sets[0].rows[0][0]
        .parse::<u64>()
        .map_err(|error| format!("The database returned an invalid row count: {error}"))
}

#[derive(Default)]
pub struct QueryResult {
    pub sets: Vec<ResultSet>,
    pub message: String,
    pub failed: bool,
    pub truncated: bool,
    pub transaction_open: Option<bool>,
    pub transaction_check_error: Option<String>,
}

#[derive(Clone, Default, PartialEq)]
pub struct ResultSet {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub truncated: bool,
}

#[derive(Default)]
pub struct ResultBudget {
    pub rows: usize,
    pub bytes: usize,
}

impl ResultBudget {
    pub fn reserve(&mut self, size: usize, row: bool) -> bool {
        if (row && self.rows >= MAX_ROWS) || self.bytes.saturating_add(size) > MAX_RESULT_BYTES {
            return false;
        }
        self.bytes += size;
        self.rows += usize::from(row);
        true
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

/// Size a result row occupies in the result budget.
pub fn row_size(values: &[String]) -> usize {
    values
        .iter()
        .map(|v| v.len() + std::mem::size_of::<String>())
        .sum::<usize>()
        + std::mem::size_of::<Vec<String>>()
}

/// Size a result-set header occupies in the result budget.
pub fn header_size<'a>(names: impl Iterator<Item = &'a str>) -> usize {
    names
        .map(|name| name.len().min(MAX_CELL_BYTES) + std::mem::size_of::<String>())
        .sum()
}
