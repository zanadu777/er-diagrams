use crate::dbms::NativeTypeChoice;

pub(super) const CHOICES: &[NativeTypeChoice] = &[
    ("string", "TEXT"), ("int", "INTEGER"), ("decimal", "DECIMAL"), ("float", "REAL"),
    ("bool", "BOOLEAN"), ("date", "DATE"), ("time", "TIME"), ("datetime", "DATETIME"),
    ("bytes", "BINARY"), ("uuid", "UUID"), ("number", ""), ("duration", ""),
    ("object", ""), ("array", ""), ("record", ""), ("any", ""),
];
