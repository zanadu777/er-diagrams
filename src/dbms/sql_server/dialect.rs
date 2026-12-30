use crate::dbms::sql_server::SQL_SERVER;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::{table_parts, type_declaration};
use crate::diagram::{Column, Table};

pub fn quote(name: &str) -> String {
    IdentifierQuoting::Always.quote(name, SQL_SERVER)
}

pub fn table_name(table: &Table, quoting: IdentifierQuoting) -> Result<String, String> {
    Ok(table_parts(table, SQL_SERVER)?
        .into_iter()
        .map(|name| quoting.quote(name, SQL_SERVER))
        .collect::<Vec<_>>()
        .join("."))
}

pub fn validate_type(
    raw: &str,
    words: &[String],
    params: Option<&[&str]>,
    length: Option<u32>,
) -> Result<(), String> {
    let (base, _) = split_type(raw);
    let base = base.trim();
    // Dots are only valid as separators between two identifiers, not as empty parts.
    let mut bracket = false;
    let mut parts = Vec::new();
    let mut start = 0;
    let mut chars = base.char_indices().peekable();
    while let Some((index, c)) = chars.next() {
        match c {
            '[' if !bracket => bracket = true,
            ']' if bracket => {
                if chars.peek().is_some_and(|(_, next)| *next == ']') {
                    chars.next();
                } else {
                    bracket = false;
                }
            }
            '.' if !bracket => {
                parts.push(base[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(base[start..].trim());
    if parts.len() > 2 || parts.iter().any(|part| part.is_empty()) {
        return Err("Invalid qualified SQL Server type name.".into());
    }
    let canonical = words
        .iter()
        .map(|word| word.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    let multiword_builtin = matches!(
        canonical.as_str(),
        "double precision"
            | "character varying"
            | "char varying"
            | "national character"
            | "national char"
            | "national character varying"
            | "national char varying"
    );
    if parts.len() == 1 && words.len() > 1 && !multiword_builtin {
        return Err("Invalid SQL Server type name; quote user-defined identifiers.".into());
    }
    if parts.len() == 2 && words.len() != 2 {
        return Err("Invalid qualified SQL Server type name.".into());
    }
    let effective = match (params, length) {
        (Some(params), _) => Some(params.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>()),
        (None, Some(n)) => Some(vec![n.to_string()]),
        _ => None,
    };
    let Some(params) = effective else {
        if matches!(
            canonical.as_str(),
            "varchar"
                | "nvarchar"
                | "varbinary"
                | "character varying"
                | "char varying"
                | "national character varying"
                | "national char varying"
        ) {
            return Err(format!(
                "Specify an explicit length for SQL Server type '{base}' (or use `max` for a variable-length column)."
            ));
        }
        return Ok(());
    };
    if parts.len() != 1 {
        return Err("Parameters on a qualified user-defined type are unsupported.".into());
    }
    let one_number = || params.len() == 1 && params[0].parse::<u32>().is_ok();
    let valid = match canonical.as_str() {
        "varchar" | "varbinary" | "nvarchar" => {
            params.len() == 1
                && (params[0].eq_ignore_ascii_case("max")
                    || params[0].parse::<u32>().is_ok_and(|n| {
                        n >= 1 && n <= if canonical == "nvarchar" { 4000 } else { 8000 }
                    }))
        }
        "char" | "binary" | "nchar" | "character" | "national char" | "national character" => {
            one_number()
                && params[0].parse::<u32>().is_ok_and(|n| {
                    n >= 1
                        && n <= if canonical.starts_with('n') {
                            4000
                        } else {
                            8000
                        }
                })
        }
        "character varying"
        | "char varying"
        | "national character varying"
        | "national char varying" => {
            params.len() == 1
                && (params[0].eq_ignore_ascii_case("max")
                    || params[0].parse::<u32>().is_ok_and(|n| {
                        n >= 1
                            && n <= if canonical.starts_with('n') {
                                4000
                            } else {
                                8000
                            }
                    }))
        }
        "decimal" | "numeric" => {
            let precision = params.first().and_then(|n| n.parse::<u32>().ok());
            let scale = if params.len() == 1 {
                Some(0)
            } else {
                params.get(1).and_then(|n| n.parse::<u32>().ok())
            };
            params.len() <= 2
                && precision.is_some_and(|p| (1..=38).contains(&p) && scale.is_some_and(|s| s <= p))
        }
        "time" | "datetime2" | "datetimeoffset" => {
            one_number() && params[0].parse::<u32>().is_ok_and(|n| n <= 7)
        }
        "float" => {
            one_number()
                && params[0]
                    .parse::<u32>()
                    .is_ok_and(|n| (1..=53).contains(&n))
        }
        _ => false,
    };
    if !valid {
        return Err(format!(
            "Invalid or unsupported SQL Server parameters for type '{base}'."
        ));
    }
    Ok(())
}

pub fn split_type(declaration: &str) -> (&str, &str) {
    let mut bracket = false;
    let mut chars = declaration.char_indices().peekable();
    while let Some((index, c)) = chars.next() {
        match c {
            '[' if !bracket => bracket = true,
            ']' if bracket => {
                if chars.peek().is_some_and(|(_, next)| *next == ']') {
                    chars.next();
                } else {
                    bracket = false;
                }
            }
            '(' if !bracket => return (&declaration[..index], &declaration[index + 1..]),
            _ => {}
        }
    }
    (declaration, "")
}

pub fn validate_key_type(column: &Column) -> Result<(), String> {
    let declaration = type_declaration(column, SQL_SERVER)?;
    let (base, params) = split_type(&declaration);
    let base = base
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    let params = params.trim_end_matches(')').trim();
    if matches!(
        base.as_str(),
        "text" | "ntext" | "image" | "xml" | "geography" | "geometry"
    ) || params.eq_ignore_ascii_case("max")
    {
        return Err(format!(
            "SQL Server type '{declaration}' cannot be used as a key."
        ));
    }
    Ok(())
}

pub fn compatible_types(source: &Column, target: &Column) -> Result<bool, String> {
    let source = type_declaration(source, SQL_SERVER)?;
    let target = type_declaration(target, SQL_SERVER)?;
    fn normalize(declaration: &str) -> (String, String) {
        let (base, params) = split_type(declaration);
        let base = base
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let params = params
            .trim_end_matches(')')
            .split_whitespace()
            .collect::<String>()
            .to_lowercase();
        (base, params)
    }
    let (a, ap) = normalize(&source);
    let (b, bp) = normalize(&target);
    if a != b {
        return Ok(false);
    }
    if matches!(
        a.as_str(),
        "char"
            | "varchar"
            | "nchar"
            | "nvarchar"
            | "binary"
            | "varbinary"
            | "character"
            | "character varying"
            | "char varying"
            | "national char"
            | "national character"
            | "national char varying"
            | "national character varying"
    ) {
        return Ok(true);
    }
    fn canonical_params(base: &str, params: &str) -> String {
        match (base, params) {
            ("decimal" | "numeric", "") => "18,0".into(),
            ("decimal" | "numeric", p) if !p.contains(',') => format!("{p},0"),
            ("time" | "datetime2" | "datetimeoffset", "") => "7".into(),
            ("float", "") => "53".into(),
            _ => params.to_owned(),
        }
    }
    Ok(canonical_params(&a, &ap) == canonical_params(&b, &bp))
}

pub const RESERVED: &str = "
ADD ALL ALTER AND ANY AS ASC AUTHORIZATION BACKUP BEGIN BETWEEN BREAK BROWSE BULK BY
CASCADE CASE CHECK CHECKPOINT CLOSE CLUSTERED COALESCE COLLATE COLUMN COMMIT COMPUTE
CONSTRAINT CONTAINS CONTAINSTABLE CONTINUE CONVERT CREATE CROSS CURRENT CURRENT_DATE
CURRENT_TIME CURRENT_TIMESTAMP CURRENT_USER CURSOR DATABASE DBCC DEALLOCATE DECLARE
DEFAULT DELETE DENY DESC DISK DISTINCT DISTRIBUTED DOUBLE DROP DUMP ELSE END ERRLVL
ESCAPE EXCEPT EXEC EXECUTE EXISTS EXIT EXTERNAL FETCH FILE FILLFACTOR FOR FOREIGN
FREETEXT FREETEXTTABLE FROM FULL FUNCTION GOTO GRANT GROUP HAVING HOLDLOCK IDENTITY
IDENTITY_INSERT IDENTITYCOL IF IN INDEX INNER INSERT INTERSECT INTO IS JOIN KEY KILL
LEFT LIKE LINENO LOAD MERGE NATIONAL NOCHECK NONCLUSTERED NOT NULL NULLIF OF OFF
OFFSETS ON OPEN OPENDATASOURCE OPENQUERY OPENROWSET OPENXML OPTION OR ORDER OUTER OVER
PERCENT PIVOT PLAN PRECISION PRIMARY PRINT PROC PROCEDURE PUBLIC RAISERROR READ
READTEXT RECONFIGURE REFERENCES REPLICATION RESTORE RESTRICT RETURN REVERT REVOKE
RIGHT ROLLBACK ROWCOUNT ROWGUIDCOL RULE SAVE SCHEMA SECURITYAUDIT SELECT
SEMANTICKEYPHRASETABLE SEMANTICSIMILARITYDETAILSTABLE SEMANTICSIMILARITYTABLE SESSION_USER
SET SETUSER SHUTDOWN SOME STATISTICS SYSTEM_USER TABLE TABLESAMPLE TEXTSIZE THEN TO
TOP TRAN TRANSACTION TRIGGER TRUNCATE TRY_CONVERT TSEQUAL UNION UNIQUE UNPIVOT UPDATE
UPDATETEXT USE USER VALUES VARYING VIEW WAITFOR WHEN WHERE WHILE WITH WITHIN WRITETEXT";

// PostgreSQL reserved key words, including those that may only be function or type names.

/// Built-in functions colored as functions in query tabs.
pub const HIGHLIGHT_FUNCTIONS: [&str; 14] = [
    "COUNT",
    "SUM",
    "AVG",
    "MIN",
    "MAX",
    "GETDATE",
    "SYSDATETIME",
    "ISNULL",
    "COALESCE",
    "CAST",
    "CONVERT",
    "DB_NAME",
    "OBJECT_ID",
    "NEWID",
];

/// Type names and batch words colored as keywords beyond sqlparser's list.
pub const HIGHLIGHT_KEYWORDS: [&str; 35] = [
    "TINYINT",
    "SMALLINT",
    "INT",
    "BIGINT",
    "BIT",
    "DECIMAL",
    "NUMERIC",
    "MONEY",
    "SMALLMONEY",
    "FLOAT",
    "REAL",
    "DATE",
    "TIME",
    "DATETIME",
    "DATETIME2",
    "SMALLDATETIME",
    "DATETIMEOFFSET",
    "CHAR",
    "VARCHAR",
    "NCHAR",
    "NVARCHAR",
    "TEXT",
    "NTEXT",
    "BINARY",
    "VARBINARY",
    "IMAGE",
    "UNIQUEIDENTIFIER",
    "XML",
    "SYSNAME",
    "HIERARCHYID",
    "GEOMETRY",
    "GEOGRAPHY",
    "SQL_VARIANT",
    "ROWVERSION",
    "GO",
];
