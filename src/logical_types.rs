pub(crate) const TYPES: &[&str] = &[
    "TEXT", "INTEGER", "DECIMAL", "REAL", "BOOLEAN", "DATE", "TIME", "DATETIME", "BINARY", "UUID",
];

pub(crate) fn supports_length(data_type: &str) -> bool {
    matches!(
        data_type.trim().to_ascii_uppercase().as_str(),
        "TEXT" | "BINARY"
    )
}

pub(crate) fn validate_length(data_type: &str, length: Option<u32>) -> Result<(), String> {
    if let Some(length) = length {
        if length == 0 || !supports_length(data_type) {
            return Err("Length must be positive and is only supported for TEXT or BINARY.".into());
        }
    }
    Ok(())
}
