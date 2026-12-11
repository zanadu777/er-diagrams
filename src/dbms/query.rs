//! Database-neutral query execution used by query tabs.

pub const MAX_ROWS: usize = 10_000;
pub const MAX_CELL_BYTES: usize = 16_384;
pub const MAX_RESULT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_SETS: usize = 100;
pub const MAX_COLUMNS: usize = 512;

/// A database-query backend owned by a worker thread.
/// Successful results must report transaction state, or leave it unknown.
/// Closing must release the connection and any open transaction.
pub trait QueryBackend: Send {
    fn connect(&mut self) -> Result<(), String>;
    fn execute(&mut self, sql: &str) -> QueryResult;
    fn close(&mut self);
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
    values.iter().map(|v| v.len() + std::mem::size_of::<String>()).sum::<usize>()
        + std::mem::size_of::<Vec<String>>()
}

/// Size a result-set header occupies in the result budget.
pub fn header_size<'a>(names: impl Iterator<Item = &'a str>) -> usize {
    names.map(|name| name.len().min(MAX_CELL_BYTES) + std::mem::size_of::<String>()).sum()
}
