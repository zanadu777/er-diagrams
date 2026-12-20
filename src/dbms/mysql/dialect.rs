use crate::diagram::Column;
use crate::physical_generation::LogicalKind;
use sqlparser::{dialect::MySqlDialect, parser::Parser, tokenizer::Token};

pub fn type_declaration(column: &Column) -> Result<String, String> {
    let raw = column.data_type.trim();
    if raw.is_empty()
        || raw.contains(';')
        || raw.contains("--")
        || raw.contains("/*")
        || raw.contains('#')
    {
        return Err("Invalid MySQL type declaration.".into());
    }
    if column.length == Some(0) || (column.length.is_some() && raw.contains('(')) {
        return Err("Invalid or duplicate type length.".into());
    }
    let declaration = crate::ddl::with_length(raw, column.length);
    let dialect = MySqlDialect {};
    let mut parser = Parser::new(&dialect)
        .try_with_sql(&declaration)
        .map_err(|e| e.to_string())?;
    parser
        .parse_data_type()
        .map_err(|e| format!("Invalid MySQL type: {e}"))?;
    if parser.peek_token().token != Token::EOF {
        return Err("Unexpected text after MySQL type.".into());
    }
    Ok(declaration)
}

pub fn native_type(kind: LogicalKind, decimal: Option<(u8, u8)>, length: Option<u32>) -> String {
    match kind {
        LogicalKind::Text => length
            .map(|n| format!("VARCHAR({n})"))
            .unwrap_or_else(|| "TEXT".into()),
        LogicalKind::Integer => "INT".into(),
        LogicalKind::Decimal => decimal
            .map(|(p, s)| format!("DECIMAL({p},{s})"))
            .unwrap_or_else(|| "DECIMAL".into()),
        LogicalKind::Real => "DOUBLE".into(),
        LogicalKind::Boolean => "BOOLEAN".into(),
        LogicalKind::Date => "DATE".into(),
        LogicalKind::Time => "TIME".into(),
        LogicalKind::DateTime => "DATETIME".into(),
        LogicalKind::Binary => "BLOB".into(),
        LogicalKind::Uuid => "CHAR(36)".into(),
    }
}

pub const RESERVED: &str = "ADD ALL ALTER ANALYZE AND AS ASC BEFORE BETWEEN BIGINT BINARY BLOB BOTH BY CALL CASCADE CASE CHANGE CHAR CHARACTER CHECK COLLATE COLUMN CONSTRAINT CREATE CROSS CURRENT_DATE CURRENT_TIME CURRENT_TIMESTAMP CURRENT_USER DATABASE DATABASES DAY_HOUR DEC DECIMAL DEFAULT DELETE DESC DESCRIBE DISTINCT DISTINCTROW DIV DOUBLE DROP DUAL ELSE ELSEIF ENCLOSED ESCAPED EXISTS EXPLAIN FALSE FETCH FLOAT FOR FORCE FOREIGN FROM FULLTEXT GENERATED GRANT GROUP HAVING HIGH_PRIORITY IF IGNORE IN INDEX INNER INOUT INSERT INT INTEGER INTERVAL INTO IS ITERATE JOIN KEY KEYS KILL LEADING LEFT LIKE LIMIT LINEAR LINES LOAD LOCALTIME LOCALTIMESTAMP LOCK LONG LONGBLOB LONGTEXT LOOP LOW_PRIORITY MATCH MEDIUMBLOB MEDIUMINT MEDIUMTEXT MOD MODIFIES NATURAL NOT NULL NUMERIC ON OPTIMIZE OPTION OR ORDER OUT OUTER OUTFILE PARTITION PRECISION PRIMARY PROCEDURE PURGE RANGE READ REFERENCES REGEXP RELEASE RENAME REPLACE REQUIRE RESTRICT RETURN REVOKE RIGHT RLIKE SCHEMA SCHEMAS SELECT SET SHOW SMALLINT SPATIAL SPECIFIC SQL SQLEXCEPTION SQLSTATE SQLWARNING TABLE TERMINATED THEN TINYBLOB TINYINT TINYTEXT TO TRAILING TRIGGER TRUE UNDO UNION UNIQUE UNLOCK UNSIGNED UPDATE USAGE USE USING UTC_DATE UTC_TIME UTC_TIMESTAMP VALUES VARBINARY VARCHAR VARYING WHEN WHERE WHILE WITH WRITE XOR YEAR_MONTH ZEROFILL";
pub const FUNCTIONS: &[&str] = &[
    "COUNT",
    "SUM",
    "AVG",
    "MIN",
    "MAX",
    "NOW",
    "COALESCE",
    "IFNULL",
    "CAST",
    "CONCAT",
    "GROUP_CONCAT",
    "DATE_FORMAT",
    "JSON_EXTRACT",
    "LAST_INSERT_ID",
];
pub const KEYWORDS: &[&str] = &[
    "AUTO_INCREMENT",
    "UNSIGNED",
    "ZEROFILL",
    "ENUM",
    "TINYINT",
    "MEDIUMINT",
    "INT",
    "BIGINT",
    "VARCHAR",
    "TEXT",
    "BLOB",
    "JSON",
    "DATETIME",
];
