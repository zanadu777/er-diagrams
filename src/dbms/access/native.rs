use crate::dbms::query::{
    MAX_CELL_BYTES, MAX_COLUMNS, QueryResult, ResultBudget, ResultSet, header_size, row_size,
    truncate_cell,
};
use std::path::Path;

#[derive(Debug, PartialEq, Eq)]
pub enum SimpleProjection {
    All,
    Count,
    Columns(Vec<String>),
}

pub const LINKED_TABLE_REQUIRES_ODBC: &str =
    "Linked Access tables require the Microsoft Access ODBC driver.";

/// Recognizes only unambiguous single-table reads; everything else goes to ODBC.
pub fn simple_read(sql: &str) -> Option<(SimpleProjection, String)> {
    let sql = sql.trim().strip_suffix(';').unwrap_or(sql.trim()).trim();
    let mut parser = SimpleReadParser {
        chars: sql.chars().collect(),
        position: 0,
    };
    if !parser.keyword("SELECT") || !parser.whitespace() {
        return None;
    }

    let projection = if parser.punctuation('*') {
        SimpleProjection::All
    } else if parser.keyword("COUNT(*)") {
        SimpleProjection::Count
    } else {
        let mut columns = vec![parser.identifier()?];
        loop {
            let separated = parser.whitespace();
            if parser.punctuation(',') {
                parser.whitespace();
                if columns.len() >= MAX_COLUMNS {
                    return None;
                }
                columns.push(parser.identifier()?);
            } else {
                if !separated {
                    return None;
                }
                break;
            }
        }
        SimpleProjection::Columns(columns)
    };

    if !matches!(projection, SimpleProjection::Columns(_)) && !parser.whitespace() {
        return None;
    }
    if !parser.keyword("FROM") || !parser.whitespace() {
        return None;
    }
    let table = parser.identifier()?;
    if parser.whitespace() || parser.position != parser.chars.len() {
        return None;
    }
    Some((projection, table))
}

struct SimpleReadParser {
    chars: Vec<char>,
    position: usize,
}

impl SimpleReadParser {
    fn keyword(&mut self, keyword: &str) -> bool {
        let length = keyword.chars().count();
        let Some(candidate) = self.chars.get(self.position..self.position + length) else {
            return false;
        };
        if !candidate
            .iter()
            .collect::<String>()
            .eq_ignore_ascii_case(keyword)
        {
            return false;
        }
        self.position += length;
        true
    }

    fn whitespace(&mut self) -> bool {
        let start = self.position;
        while self
            .chars
            .get(self.position)
            .is_some_and(|character| character.is_whitespace())
        {
            self.position += 1;
        }
        self.position != start
    }

    fn punctuation(&mut self, punctuation: char) -> bool {
        if self.chars.get(self.position) != Some(&punctuation) {
            return false;
        }
        self.position += 1;
        true
    }

    fn identifier(&mut self) -> Option<String> {
        if !self.punctuation('[') {
            return None;
        }
        let mut name = String::new();
        while let Some(&character) = self.chars.get(self.position) {
            self.position += 1;
            match character {
                ']' if self.chars.get(self.position) == Some(&']') => {
                    self.position += 1;
                    name.push(']');
                }
                ']' if !name.is_empty() => return Some(name),
                ']' => return None,
                _ => name.push(character),
            }
        }
        None
    }
}

pub fn read(
    path: &Path,
    password: Option<&str>,
    table: &str,
    projection: &SimpleProjection,
) -> Result<QueryResult, String> {
    let before = std::fs::metadata(path).map_err(|error| error.to_string())?;
    let modified = before
        .modified()
        .map_err(|error| format!("Cannot check database modification time: {error}"))?;
    check_lock(path)?;
    let mut reader =
        jetdb::PageReader::open_with_password(path, password).map_err(|error| error.to_string())?;
    let catalog = jetdb::read_catalog(&mut reader).map_err(|error| error.to_string())?;
    let entry = catalog
        .iter()
        .find(|entry| {
            entry.name.eq_ignore_ascii_case(table)
                && matches!(
                    entry.object_type,
                    jetdb::ObjectType::Table
                        | jetdb::ObjectType::LinkedTable
                        | jetdb::ObjectType::LinkedOdbcTable
                )
                && !entry.is_system_or_hidden()
        })
        .ok_or_else(|| format!("Access table '{table}' does not exist."))?;
    if matches!(
        entry.object_type,
        jetdb::ObjectType::LinkedTable | jetdb::ObjectType::LinkedOdbcTable
    ) {
        return Err(LINKED_TABLE_REQUIRES_ODBC.into());
    }
    if entry.object_type != jetdb::ObjectType::Table || entry.is_system_or_hidden() {
        return Err(format!(
            "'{table}' is not an accessible local Access table."
        ));
    }
    let definition = jetdb::read_table_def(&mut reader, &entry.name, entry.table_page)
        .map_err(|error| error.to_string())?;
    if definition.columns.len() > MAX_COLUMNS {
        return Err("The table has too many columns.".into());
    }
    let selected_columns = match projection {
        SimpleProjection::All => (0..definition.columns.len()).collect::<Vec<_>>(),
        SimpleProjection::Count => Vec::new(),
        SimpleProjection::Columns(names) => names
            .iter()
            .map(|name| {
                definition
                    .columns
                    .iter()
                    .position(|column| column.name.eq_ignore_ascii_case(name))
                    .ok_or_else(|| format!("Access column '{name}' does not exist in '{table}'."))
            })
            .collect::<Result<Vec<_>, _>>()?,
    };
    let count = matches!(projection, SimpleProjection::Count);
    let calculated = jetdb::calculated_column_types_in(&catalog, &definition);
    let mut rows = jetdb::TableRows::new(&definition, &calculated).with_columns(&selected_columns);
    let columns = match projection {
        SimpleProjection::All => definition
            .columns
            .iter()
            .map(|column| truncate_cell(&column.name))
            .collect(),
        SimpleProjection::Count => vec!["COUNT(*)".into()],
        SimpleProjection::Columns(names) => selected_columns
            .iter()
            .zip(names)
            .map(|(&index, _)| truncate_cell(&definition.columns[index].name))
            .collect(),
    };
    let mut set = ResultSet {
        columns,
        ..Default::default()
    };
    let mut budget = ResultBudget::default();
    if !budget.reserve(header_size(set.columns.iter().map(String::as_str)), false) {
        return Err("Result headers exceed the size limit.".into());
    }
    let mut count_rows = 0u64;
    while let Some(row) = rows
        .next_row(&mut reader)
        .map_err(|error| error.to_string())?
    {
        count_rows += 1;
        if count {
            continue;
        }
        let values = selected_columns
            .iter()
            .map(|&index| value(row.values[index].clone()))
            .collect::<Result<Vec<_>, _>>()?;
        if !budget.reserve(row_size(&values), true) {
            set.truncated = true;
            break;
        }
        set.rows.push(values);
    }
    if rows.skipped_rows() != 0 {
        return Err(format!(
            "Could not read {} row(s) from '{table}'.",
            rows.skipped_rows()
        ));
    }
    check_lock(path)?;
    let after = std::fs::metadata(path).map_err(|error| error.to_string())?;
    if before.len() != after.len()
        || modified != after.modified().map_err(|error| error.to_string())?
    {
        return Err("The Access database changed while it was being read. Retry when it is not being modified.".into());
    }
    if count {
        set.rows.push(vec![count_rows.to_string()]);
    }
    let truncated = set.truncated;
    Ok(QueryResult {
        message: format!(
            "{} row(s) returned using the Rust Access reader{}.",
            set.rows.len(),
            if truncated { " (truncated)" } else { "" }
        ),
        sets: vec![set],
        truncated,
        ..Default::default()
    })
}

fn check_lock(path: &Path) -> Result<(), String> {
    let extension = if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mdb"))
    {
        "ldb"
    } else {
        "laccdb"
    };
    let lock = path.with_extension(extension);
    match std::fs::metadata(&lock) {
        Ok(_) => Err(format!(
            "Access lock file '{}' exists. Close other connections before using the Rust reader; a stale lock file may need to be removed.",
            lock.display()
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "Cannot check Access lock file '{}': {error}",
            lock.display()
        )),
    }
}

fn value(value: jetdb::Value) -> Result<String, String> {
    use jetdb::Value;
    Ok(truncate_cell(&match value {
        Value::Null => "NULL".into(),
        Value::Bool(v) => v.to_string(),
        Value::Byte(v) => v.to_string(),
        Value::Int(v) => v.to_string(),
        Value::Long(v) => v.to_string(),
        Value::BigInt(v) => v.to_string(),
        Value::Float(v) => v.to_string(),
        Value::Double(v) => v.to_string(),
        Value::Text(v)
        | Value::Money(v)
        | Value::Numeric(v)
        | Value::Guid(v)
        | Value::DateTimeExtended(v) => v,
        Value::Timestamp(v) => jetdb::timestamp::format_timestamp(v, "%Y-%m-%d %H:%M:%S"),
        Value::Binary(v) => {
            use std::fmt::Write;
            let mut out = String::from("0x");
            for byte in v.iter().take(MAX_CELL_BYTES / 2) {
                let _ = write!(out, "{byte:02X}");
            }
            if v.len() > MAX_CELL_BYTES / 2 {
                out.push_str(" [truncated]");
            }
            out
        }
        other => return Err(format!("Unsupported Access value: {other:?}")),
    }))
}
