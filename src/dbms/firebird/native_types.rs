use crate::dbms::NativeTypeChoice;

pub(super) const CHOICES: &[NativeTypeChoice] = &[
    ("CHAR", "TEXT|UUID"), ("VARCHAR", "TEXT"), ("BLOB SUB_TYPE TEXT", "TEXT"),
    ("SMALLINT", "INTEGER"), ("INTEGER", "INTEGER"), ("BIGINT", "INTEGER"), ("INT128", "INTEGER"),
    ("DECIMAL", "DECIMAL"), ("NUMERIC", "DECIMAL"), ("FLOAT", "REAL"),
    ("DOUBLE PRECISION", "REAL"), ("BOOLEAN", "BOOLEAN"), ("DATE", "DATE"), ("TIME", "TIME"),
    ("TIMESTAMP", "DATETIME"), ("BLOB SUB_TYPE BINARY", "BINARY"),
];
