use crate::dbms::NativeTypeChoice;

pub(super) const CHOICES: &[NativeTypeChoice] = &[
    ("VARCHAR", "TEXT"), ("CHAR", "TEXT"), ("TEXT", "TEXT"),
    ("TINYINT", "INTEGER"), ("SMALLINT", "INTEGER"), ("INTEGER", "INTEGER"), ("BIGINT", "INTEGER"),
    ("HUGEINT", "INTEGER"), ("UTINYINT", "INTEGER"), ("USMALLINT", "INTEGER"),
    ("UINTEGER", "INTEGER"), ("UBIGINT", "INTEGER"), ("DECIMAL", "DECIMAL"),
    ("FLOAT", "REAL"), ("DOUBLE", "REAL"), ("BOOLEAN", "BOOLEAN"), ("DATE", "DATE"),
    ("TIME", "TIME"), ("TIMESTAMP", "DATETIME"), ("TIMESTAMPTZ", "DATETIME"),
    ("BLOB", "BINARY"), ("UUID", "UUID"), ("INTERVAL", ""), ("JSON", ""),
];
