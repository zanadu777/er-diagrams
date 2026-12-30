use crate::dbms::NativeTypeChoice;

pub(super) const CHOICES: &[NativeTypeChoice] = &[
    ("TEXT", "TEXT"), ("MEMO", "TEXT"), ("BYTE", "INTEGER"), ("SHORT", "INTEGER"),
    ("LONG", "INTEGER"), ("DECIMAL", "DECIMAL"), ("CURRENCY", "DECIMAL"),
    ("SINGLE", "REAL"), ("DOUBLE", "REAL"), ("YESNO", "BOOLEAN"),
    ("DATETIME", "DATE|TIME|DATETIME"), ("OLEOBJECT", "BINARY"), ("UNIQUEIDENTIFIER", "UUID"),
];
