use crate::dbms::NativeTypeChoice;

pub(super) const CHOICES: &[NativeTypeChoice] = &[
    ("CHAR", "TEXT|UUID"), ("VARCHAR", "TEXT"), ("TINYTEXT", "TEXT"), ("TEXT", "TEXT"),
    ("MEDIUMTEXT", "TEXT"), ("LONGTEXT", "TEXT"),
    ("TINYINT", "INTEGER|BOOLEAN"), ("SMALLINT", "INTEGER"), ("MEDIUMINT", "INTEGER"),
    ("INT", "INTEGER"), ("BIGINT", "INTEGER"), ("DECIMAL", "DECIMAL"), ("NUMERIC", "DECIMAL"),
    ("FLOAT", "REAL"), ("DOUBLE", "REAL"), ("BOOLEAN", "BOOLEAN"), ("BIT", "BOOLEAN"),
    ("DATE", "DATE"), ("TIME", "TIME"), ("DATETIME", "DATETIME"), ("TIMESTAMP", "DATETIME"),
    ("BINARY", "BINARY"), ("VARBINARY", "BINARY"), ("TINYBLOB", "BINARY"), ("BLOB", "BINARY"),
    ("MEDIUMBLOB", "BINARY"), ("LONGBLOB", "BINARY"), ("JSON", ""), ("YEAR", ""),
];
