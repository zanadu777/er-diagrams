use crate::diagram::Column;
use crate::physical_generation::LogicalKind;

pub const RESERVED: &str = "SELECT FROM WHERE TABLE CREATE INSERT UPDATE DELETE JOIN ORDER BY GROUP LIMIT ENGINE PRIMARY KEY DATABASE VIEW AS NULL";
pub const FUNCTIONS: &[&str] = &[
    "COUNT", "SUM", "AVG", "MIN", "MAX", "NOW", "TOSTRING", "TODATE",
];
pub const KEYWORDS: &[&str] = &[
    "MERGETREE",
    "ENGINE",
    "PARTITION",
    "PREWHERE",
    "LOWCARDINALITY",
    "NULLABLE",
];

pub fn type_declaration(column: &Column) -> Result<String, String> {
    let value = column.data_type.trim();
    if value.is_empty()
        || value.contains(';')
        || value.contains("--")
        || value.contains("/*")
        || column.length.is_some()
    {
        return Err("Invalid ClickHouse type declaration.".into());
    }
    let dialect = sqlparser::dialect::ClickHouseDialect {};
    let mut parser = sqlparser::parser::Parser::new(&dialect)
        .try_with_sql(value)
        .map_err(|e| e.to_string())?;
    parser
        .parse_data_type()
        .map_err(|e| format!("Invalid ClickHouse type: {e}"))?;
    if parser.peek_token().token != sqlparser::tokenizer::Token::EOF {
        return Err("Unexpected text after ClickHouse type.".into());
    }
    Ok(value.into())
}

pub fn native_type(kind: LogicalKind, decimal: Option<(u8, u8)>) -> String {
    match kind {
        LogicalKind::Text | LogicalKind::Binary | LogicalKind::Time => "String".into(),
        LogicalKind::Integer => "Int64".into(),
        LogicalKind::Real => "Float64".into(),
        LogicalKind::Boolean => "Bool".into(),
        LogicalKind::Date => "Date".into(),
        LogicalKind::DateTime => "DateTime".into(),
        LogicalKind::Uuid => "UUID".into(),
        LogicalKind::Decimal => decimal
            .map(|(p, s)| format!("Decimal({p}, {s})"))
            .unwrap_or_else(|| "Decimal(18, 2)".into()),
    }
}
