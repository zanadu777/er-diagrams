//! PostgreSQL syntax checking. sqlparser's PostgreSqlDialect covers the grammar, so
//! the shared statement-by-statement checker is used unchanged.

use crate::dbms::syntax::{Diagnostic, check_statements};
use sqlparser::dialect::PostgreSqlDialect;

pub fn check_all(sql: &str) -> Vec<Diagnostic> {
    check_statements(&PostgreSqlDialect {}, sql)
}
