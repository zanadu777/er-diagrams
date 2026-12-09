use crate::diagram::models::Dbms;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum IdentifierQuoting {
    #[default]
    WhenNeeded,
    Always,
}

impl IdentifierQuoting {
    pub fn quote(self, name: &str, dbms: Dbms) -> String {
        if self == Self::WhenNeeded && can_be_unquoted(name, dbms) {
            return name.into();
        }
        match dbms {
            Dbms::SqlServer => format!("[{}]", name.replace(']', "]]")),
            Dbms::Sqlite => format!("\"{}\"", name.replace('"', "\"\"")),
        }
    }

    // Only use on identifier/type fragments, never on stored SQL expressions or scripts.
    pub fn format_type(self, sql: &str, dbms: Dbms) -> Result<String, String> {
        let bytes = sql.as_bytes();
        let qualified = dbms == Dbms::SqlServer && sql.contains('.');
        let mut output = String::with_capacity(sql.len());
        let mut cursor = 0;
        while cursor < bytes.len() {
            let start = cursor;
            if bytes[cursor..].starts_with(b"--") {
                cursor += 2;
                while cursor < bytes.len() && bytes[cursor] != b'\n' {
                    cursor += 1;
                }
            } else if bytes[cursor..].starts_with(b"/*") {
                cursor += 2;
                let mut depth = 1;
                while cursor < bytes.len() && depth > 0 {
                    if bytes[cursor..].starts_with(b"/*") {
                        depth += 1;
                        cursor += 2;
                    } else if bytes[cursor..].starts_with(b"*/") {
                        depth -= 1;
                        cursor += 2;
                    } else {
                        cursor += 1;
                    }
                }
                if depth != 0 {
                    return Err("Unterminated SQL comment.".into());
                }
            } else if matches!(bytes[cursor], b'\'' | b'"' | b'`' | b'[') {
                let opening = bytes[cursor];
                let closing = if opening == b'[' { b']' } else { opening };
                cursor += 1;
                loop {
                    if cursor >= bytes.len() {
                        return Err("Unterminated quoted SQL token.".into());
                    }
                    if bytes[cursor] == closing {
                        cursor += 1;
                        if cursor < bytes.len() && bytes[cursor] == closing {
                            cursor += 1;
                        } else {
                            break;
                        }
                    } else {
                        cursor += 1;
                    }
                }
                let identifier =
                    opening == b'[' || (dbms == Dbms::Sqlite && matches!(opening, b'"' | b'`'));
                if identifier {
                    let name = sql[start + 1..cursor - 1].replace(
                        &format!("{}{}", closing as char, closing as char),
                        &(closing as char).to_string(),
                    );
                    if can_be_unquoted(&name, dbms) {
                        output.push_str(&self.quote(&name, dbms));
                        continue;
                    }
                }
            } else if qualified
                && sql[cursor..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphabetic() || c == '_')
            {
                while let Some(c) = sql[cursor..].chars().next() {
                    if !c.is_alphanumeric() && !matches!(c, '_' | '$' | '#') {
                        break;
                    }
                    cursor += c.len_utf8();
                }
                output.push_str(&self.quote(&sql[start..cursor], dbms));
                continue;
            } else {
                cursor += sql[cursor..].chars().next().expect("within SQL").len_utf8();
            }
            output.push_str(&sql[start..cursor]);
        }
        Ok(output)
    }
}

pub fn can_be_unquoted(name: &str, dbms: Dbms) -> bool {
    let mut chars = name.chars();
    if !chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        || !chars.all(|c| {
            c.is_ascii_alphanumeric()
                || c == '_'
                || (dbms == Dbms::SqlServer && matches!(c, '$' | '#'))
        })
    {
        return false;
    }
    !reserved(name, dbms)
}

pub fn reserved(name: &str, dbms: Dbms) -> bool {
    let reserved = match dbms {
        Dbms::SqlServer => SQL_SERVER_RESERVED,
        Dbms::Sqlite => SQLITE_RESERVED,
    };
    reserved
        .split_ascii_whitespace()
        .any(|keyword| keyword.eq_ignore_ascii_case(name))
}

const SQL_SERVER_RESERVED: &str = "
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

const SQLITE_RESERVED: &str = "
ABORT ACTION ADD AFTER ALL ALTER ALWAYS ANALYZE AND AS ASC ATTACH AUTOINCREMENT BEFORE
BEGIN BETWEEN BY CASCADE CASE CAST CHECK COLLATE COLUMN COMMIT CONFLICT CONSTRAINT
CREATE CROSS CURRENT CURRENT_DATE CURRENT_TIME CURRENT_TIMESTAMP DATABASE DEFAULT
DEFERRABLE DEFERRED DELETE DESC DETACH DISTINCT DO DROP EACH ELSE END ESCAPE EXCEPT
EXCLUDE EXCLUSIVE EXISTS EXPLAIN FAIL FILTER FIRST FOLLOWING FOR FOREIGN FROM FULL
GENERATED GLOB GROUP GROUPS HAVING IF IGNORE IMMEDIATE IN INDEX INDEXED INITIALLY
INNER INSERT INSTEAD INTERSECT INTO IS ISNULL JOIN KEY LAST LEFT LIKE LIMIT MATCH
MATERIALIZED NATURAL NO NOT NOTHING NOTNULL NULL NULLS OF OFFSET ON OR ORDER OTHERS
OUTER OVER PARTITION PLAN PRAGMA PRECEDING PRIMARY QUERY RAISE RANGE RECURSIVE
REFERENCES REGEXP REINDEX RELEASE RENAME REPLACE RESTRICT RETURNING RIGHT ROLLBACK
ROW ROWS SAVEPOINT SELECT SET TABLE TEMP TEMPORARY THEN TIES TO TRANSACTION TRIGGER
UNBOUNDED UNION UNIQUE UPDATE USING VACUUM VALUES VIEW VIRTUAL WHEN WHERE WINDOW WITH WITHOUT";
