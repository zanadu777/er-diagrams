use crate::dbms::NativeTypeChoice;

pub(super) const CHOICES: &[NativeTypeChoice] = &[
    ("TEXT", "TEXT"), ("INT8", "INTEGER"), ("INT16", "INTEGER"), ("INT32", "INTEGER"),
    ("INT", "INTEGER"), ("INT128", "INTEGER"), ("UINT8", "INTEGER"), ("UINT16", "INTEGER"),
    ("UINT32", "INTEGER"), ("UINT64", "INTEGER"), ("UINT128", "INTEGER"),
    ("DECIMAL", "DECIMAL"), ("FLOAT32", "REAL"), ("FLOAT", "REAL"), ("BOOLEAN", "BOOLEAN"),
    ("DATE", "DATE"), ("TIME", "TIME"), ("TIMESTAMP", "DATETIME"), ("BYTEA", "BINARY"),
    ("UUID", "UUID"), ("INET", ""), ("INTERVAL", ""), ("MAP", ""), ("LIST", ""), ("POINT", ""),
];
