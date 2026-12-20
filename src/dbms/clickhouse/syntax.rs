use crate::dbms::syntax::{Diagnostic, check_statements};

pub fn check_all(sql: &str) -> Vec<Diagnostic> {
    check_statements(&sqlparser::dialect::ClickHouseDialect {}, sql)
}
