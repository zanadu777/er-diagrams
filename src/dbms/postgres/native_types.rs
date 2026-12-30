use crate::dbms::NativeTypeChoice;

pub(super) const CHOICES: &[NativeTypeChoice] = &[
    ("char", "TEXT"), ("varchar", "TEXT"), ("text", "TEXT"),
    ("smallint", "INTEGER"), ("integer", "INTEGER"), ("bigint", "INTEGER"),
    ("numeric", "DECIMAL"), ("decimal", "DECIMAL"), ("money", "DECIMAL"),
    ("real", "REAL"), ("double precision", "REAL"), ("boolean", "BOOLEAN"),
    ("date", "DATE"), ("time", "TIME"), ("time with time zone", "TIME"),
    ("timestamp", "DATETIME"), ("timestamp with time zone", "DATETIME"),
    ("bytea", "BINARY"), ("uuid", "UUID"), ("json", ""), ("jsonb", ""),
    ("xml", ""), ("interval", ""), ("inet", ""), ("cidr", ""), ("macaddr", ""),
];
