use crate::dbms::postgres::POSTGRES;
use crate::ddl::identifier_quoting::IdentifierQuoting;

pub fn table_name(table: &crate::diagram::Table, quoting: IdentifierQuoting) -> Result<String, String> {
    format_table_identity(table.schema_name.as_deref(), &table.name, quoting)
}

pub fn structured_table_name(
    identity: &crate::diagram::TableIdentity,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    format_table_identity(identity.schema_name.as_deref(), &identity.name, quoting)
}

pub fn format_table_identity(
    schema: Option<&str>,
    name: &str,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let mut parts = Vec::new();
    if let Some(schema) = schema {
        crate::ddl::identifier(schema, POSTGRES)?;
        parts.push(quoting.quote(schema, POSTGRES));
    }
    crate::ddl::identifier(name, POSTGRES)?;
    parts.push(quoting.quote(name, POSTGRES));
    Ok(parts.join("."))
}

/// Accepts PostgreSQL type names as printed by `format_type`: multiword names, schema
/// qualification, quoted identifiers, numeric modifiers and array suffixes, never SQL clauses.
pub fn validate_type(raw: &str) -> Result<(), String> {
    const CLAUSES: &[&str] = &[
        "null",
        "not",
        "primary",
        "key",
        "foreign",
        "references",
        "unique",
        "check",
        "default",
        "constraint",
        "collate",
        "generated",
        "as",
        "on",
        "identity",
        "using",
    ];
    let mut chars = raw.chars().peekable();
    let mut expect_name = true;
    let mut seen_name = false;
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {}
            '"' => {
                let mut closed = false;
                let mut contents = String::new();
                while let Some(ch) = chars.next() {
                    if ch == '"' {
                        if chars.peek() == Some(&'"') {
                            chars.next();
                            contents.push('"');
                        } else {
                            closed = true;
                            break;
                        }
                    } else {
                        contents.push(ch);
                    }
                }
                if !closed {
                    return Err("Unclosed quoted type name.".into());
                }
                crate::ddl::identifier(&contents, POSTGRES)?;
                seen_name = true;
                expect_name = false;
            }
            '.' => {
                if expect_name {
                    return Err("Invalid qualified PostgreSQL type name.".into());
                }
                expect_name = true;
            }
            '(' => {
                if !seen_name {
                    return Err("Type name is missing.".into());
                }
                let mut inner = String::new();
                loop {
                    match chars.next() {
                        Some(')') => break,
                        Some(ch)
                            if ch.is_ascii_digit()
                                || ch == ','
                                || ch == '-'
                                || ch.is_whitespace() =>
                        {
                            inner.push(ch)
                        }
                        _ => return Err("Invalid type parameters.".into()),
                    }
                }
                if inner.split(',').any(|part| {
                    part.trim().trim_start_matches('-').is_empty()
                        || !part
                            .trim()
                            .trim_start_matches('-')
                            .bytes()
                            .all(|b| b.is_ascii_digit())
                }) {
                    return Err("Invalid type parameters.".into());
                }
            }
            '[' => {
                if !seen_name {
                    return Err("Type name is missing.".into());
                }
                loop {
                    match chars.next() {
                        Some(']') => break,
                        Some(ch) if ch.is_ascii_digit() => {}
                        _ => return Err("Invalid array type suffix.".into()),
                    }
                }
            }
            c if c.is_alphabetic() || c == '_' => {
                let mut word = String::from(c);
                while chars
                    .peek()
                    .is_some_and(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '$'))
                {
                    word.push(chars.next().expect("peeked"));
                }
                if CLAUSES
                    .iter()
                    .any(|clause| word.eq_ignore_ascii_case(clause))
                {
                    return Err(format!("SQL clause '{word}' is not allowed in a type."));
                }
                seen_name = true;
                expect_name = false;
            }
            _ => return Err(format!("Unexpected character '{c}' in type.")),
        }
    }
    if !seen_name || expect_name {
        return Err("Type name is missing.".into());
    }
    Ok(())
}

pub const RESERVED: &str = "
ALL ANALYSE ANALYZE AND ANY ARRAY AS ASC ASYMMETRIC AUTHORIZATION BINARY BOTH CASE CAST
CHECK COLLATE COLLATION COLUMN CONCURRENTLY CONSTRAINT CREATE CROSS CURRENT_CATALOG
CURRENT_DATE CURRENT_ROLE CURRENT_SCHEMA CURRENT_TIME CURRENT_TIMESTAMP CURRENT_USER
DEFAULT DEFERRABLE DESC DISTINCT DO ELSE END EXCEPT FALSE FETCH FOR FOREIGN FREEZE FROM
FULL GRANT GROUP HAVING ILIKE IN INITIALLY INNER INTERSECT INTO IS ISNULL JOIN LATERAL
LEADING LEFT LIKE LIMIT LOCALTIME LOCALTIMESTAMP NATURAL NOT NOTNULL NULL OFFSET ON ONLY
OR ORDER OUTER OVERLAPS PLACING PRIMARY REFERENCES RETURNING RIGHT SELECT SESSION_USER
SIMILAR SOME SYMMETRIC SYSTEM_USER TABLE TABLESAMPLE THEN TO TRAILING TRUE UNION UNIQUE
USER USING VARIADIC VERBOSE WHEN WHERE WINDOW WITH";

/// Built-in functions colored as functions in query tabs.
pub const HIGHLIGHT_FUNCTIONS: [&str; 18] = [
    "COUNT",
    "SUM",
    "AVG",
    "MIN",
    "MAX",
    "NOW",
    "CURRENT_DATE",
    "CURRENT_TIMESTAMP",
    "COALESCE",
    "NULLIF",
    "CAST",
    "GREATEST",
    "LEAST",
    "STRING_AGG",
    "ARRAY_AGG",
    "GEN_RANDOM_UUID",
    "NEXTVAL",
    "CURRVAL",
];

/// Type names and batch words colored as keywords beyond sqlparser's list.
pub const HIGHLIGHT_KEYWORDS: [&str; 30] = [
    "SMALLINT",
    "INTEGER",
    "INT",
    "BIGINT",
    "SERIAL",
    "BIGSERIAL",
    "SMALLSERIAL",
    "BOOLEAN",
    "NUMERIC",
    "DECIMAL",
    "REAL",
    "MONEY",
    "DATE",
    "TIME",
    "TIMESTAMP",
    "TIMESTAMPTZ",
    "INTERVAL",
    "CHAR",
    "VARCHAR",
    "TEXT",
    "BYTEA",
    "UUID",
    "JSON",
    "JSONB",
    "XML",
    "INET",
    "CIDR",
    "MACADDR",
    "TSVECTOR",
    "TSQUERY",
];
