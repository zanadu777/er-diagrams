use crate::dbms::NativeTypeChoice;

pub(super) const CHOICES: &[NativeTypeChoice] = &[
    ("String", "TEXT|BINARY|TIME"), ("FixedString(1)", "TEXT|BINARY"),
    ("Int8", "INTEGER"), ("Int16", "INTEGER"), ("Int32", "INTEGER"), ("Int64", "INTEGER"),
    ("UInt8", "INTEGER"), ("UInt16", "INTEGER"), ("UInt32", "INTEGER"), ("UInt64", "INTEGER"),
    ("Decimal(18, 2)", "DECIMAL"), ("Float32", "REAL"), ("Float64", "REAL"), ("Bool", "BOOLEAN"),
    ("Date", "DATE"), ("Date32", "DATE"), ("DateTime", "DATETIME"), ("DateTime64(3)", "DATETIME"),
    ("UUID", "UUID"), ("IPv4", ""), ("IPv6", ""),
];
