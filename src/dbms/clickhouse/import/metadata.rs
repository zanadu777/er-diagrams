fn unwrap_type(mut native: &str) -> (&str, bool) {
    let mut nullable = false;
    loop {
        if let Some(inner) = native
            .strip_prefix("LowCardinality(")
            .and_then(|v| v.strip_suffix(')'))
        {
            native = inner;
        } else if let Some(inner) = native
            .strip_prefix("Nullable(")
            .and_then(|v| v.strip_suffix(')'))
        {
            native = inner;
            nullable = true;
        } else {
            return (native, nullable);
        }
    }
}

pub fn nullable(native: &str) -> bool {
    unwrap_type(native).1
}

pub fn logical_type(native: &str) -> &'static str {
    let ty = unwrap_type(native).0;
    if ty.starts_with("Int") || ty.starts_with("UInt") {
        "INTEGER"
    } else if ty.starts_with("Decimal") {
        "DECIMAL"
    } else if ty.starts_with("Float") {
        "REAL"
    } else if ty.starts_with("DateTime") {
        "DATETIME"
    } else if ty.starts_with("Date") {
        "DATE"
    } else if ty == "UUID" {
        "UUID"
    } else if ty == "Bool" {
        "BOOLEAN"
    } else {
        "TEXT"
    }
}
