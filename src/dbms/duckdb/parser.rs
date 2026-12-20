use duckdb::ffi;
use std::ffi::{CStr, CString};
use std::ptr;

struct ParserConnection {
    database: ffi::duckdb_database,
    connection: ffi::duckdb_connection,
}

impl Drop for ParserConnection {
    fn drop(&mut self) {
        unsafe {
            if !self.connection.is_null() {
                ffi::duckdb_disconnect(&mut self.connection);
            }
            if !self.database.is_null() {
                ffi::duckdb_close(&mut self.database);
            }
        }
    }
}

struct Extracted(ffi::duckdb_extracted_statements);

impl Drop for Extracted {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() {
                ffi::duckdb_destroy_extracted(&mut self.0);
            }
        }
    }
}

pub(super) fn require_single_statement(sql: &str) -> Result<(), String> {
    let sql = CString::new(sql).map_err(|_| "DuckDB SQL cannot contain a NUL character.")?;
    let mut parser = ParserConnection {
        database: ptr::null_mut(),
        connection: ptr::null_mut(),
    };
    // The parser has its own in-memory database and never executes the supplied SQL.
    unsafe {
        if ffi::duckdb_open(ptr::null(), &mut parser.database) != ffi::DuckDBSuccess {
            return Err("Could not initialize the DuckDB SQL parser.".into());
        }
        if ffi::duckdb_connect(parser.database, &mut parser.connection) != ffi::DuckDBSuccess {
            return Err("Could not connect the DuckDB SQL parser.".into());
        }
        let mut extracted = Extracted(ptr::null_mut());
        let count =
            ffi::duckdb_extract_statements(parser.connection, sql.as_ptr(), &mut extracted.0);
        if extracted.0.is_null() {
            return Err("Could not extract DuckDB SQL statements.".into());
        }
        if count == 0 {
            let error = ffi::duckdb_extract_statements_error(extracted.0);
            if !error.is_null() {
                return Err(format!(
                    "DuckDB SQL parse failed: {}",
                    CStr::from_ptr(error).to_string_lossy()
                ));
            }
        }
        if count != 1 {
            return Err("Execute exactly one DuckDB statement at a time.".into());
        }
    }
    Ok(())
}
