use crate::dbms::query::{
    MAX_CELL_BYTES, MAX_COLUMNS, QueryResult, ResultBudget, ResultSet, header_size, row_size,
    truncate_cell,
};
use std::path::Path;

/// Recognizes only unambiguous single-table reads; everything else goes to ODBC.
pub fn simple_read(sql: &str) -> Option<(bool, String)> {
    let sql = sql.trim().strip_suffix(';').unwrap_or(sql.trim()).trim();
    let (select, from) = sql.split_once(' ')?;
    if !select.eq_ignore_ascii_case("SELECT") {
        return None;
    }
    let from = from.trim_start();
    let (projection, table) = from.split_once(' ')?;
    let count = if projection.eq_ignore_ascii_case("COUNT(*)") {
        true
    } else if projection == "*" {
        false
    } else {
        return None;
    };
    let table = table.trim_start();
    let (keyword, identifier) = table.split_once(' ')?;
    if !keyword.eq_ignore_ascii_case("FROM") {
        return None;
    }
    let identifier = identifier.trim();
    let mut chars = identifier.chars();
    if chars.next()? != '[' {
        return None;
    }
    let mut name = String::new();
    while let Some(c) = chars.next() {
        if c != ']' {
            name.push(c);
            continue;
        }
        if chars.clone().next() == Some(']') {
            chars.next();
            name.push(']');
            continue;
        }
        return (chars.as_str().trim().is_empty() && !name.is_empty()).then_some((count, name));
    }
    None
}

pub fn read(path: &Path, table: &str, count: bool) -> Result<QueryResult, String> {
    let before = std::fs::metadata(path).map_err(|error| error.to_string())?;
    let modified = before
        .modified()
        .map_err(|error| format!("Cannot check database modification time: {error}"))?;
    check_lock(path)?;
    let mut reader = jetdb::PageReader::open(path).map_err(|error| error.to_string())?;
    let catalog = jetdb::read_catalog(&mut reader).map_err(|error| error.to_string())?;
    let entry = jetdb::find_table(&catalog, table).map_err(|error| error.to_string())?;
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
    let calculated = jetdb::calculated_column_types_in(&catalog, &definition);
    let mut rows = jetdb::TableRows::new(&definition, &calculated);
    if count {
        rows = rows.with_columns(&[]);
    }
    let columns = if count {
        vec!["COUNT(*)".into()]
    } else {
        definition
            .columns
            .iter()
            .map(|column| truncate_cell(&column.name))
            .collect()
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
        let values = row
            .values
            .into_iter()
            .map(value)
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
