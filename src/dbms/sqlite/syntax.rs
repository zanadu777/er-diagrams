//! SQLite syntax checking. sqlparser's SQLiteDialect covers the grammar, so
//! the shared statement-by-statement checker is used unchanged.

use crate::dbms::syntax::{Diagnostic, check_statements};
use sqlparser::dialect::SQLiteDialect;

pub fn check_all(sql: &str) -> Vec<Diagnostic> {
    check_statements(&SQLiteDialect {}, sql)
}
