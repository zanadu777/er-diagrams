use crate::dbms::NativeTypeChoice;

pub(super) const CHOICES: &[NativeTypeChoice] = &[
    ("TEXT", "TEXT|DATE|TIME|DATETIME|UUID"), ("VARCHAR", "TEXT"), ("CHAR", "TEXT"),
    ("INTEGER", "INTEGER|BOOLEAN"), ("INT", "INTEGER"), ("BIGINT", "INTEGER"), ("SMALLINT", "INTEGER"),
    ("REAL", "REAL"), ("DOUBLE", "REAL"), ("FLOAT", "REAL"), ("NUMERIC", "DECIMAL"),
    ("DECIMAL", "DECIMAL"), ("BLOB", "BINARY"),
];
