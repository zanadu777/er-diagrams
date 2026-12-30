pub const TYPES: &[&str] = &[
    "TEXT", "INTEGER", "DECIMAL", "REAL", "BOOLEAN", "DATE", "TIME", "DATETIME", "BINARY", "UUID", "ROWVERSION",
];

pub fn supports_length(data_type: &str) -> bool {
    matches!(
        data_type.trim().to_ascii_uppercase().as_str(),
        "TEXT" | "BINARY"
    )
}

pub fn validate_definition(data_type: &str, length: Option<u32>) -> Result<(), String> {
    let name = data_type.trim().to_ascii_uppercase();
    if !TYPES.contains(&name.as_str()) && crate::physical_generation::parse_decimal(&name).is_none() {
        return Err(format!("'{data_type}' is not a database-independent logical type. Use a logical type or refresh the model to resolve imported database aliases."));
    }
    validate_length(data_type, length)
}

pub fn description(data_type: &str) -> &'static str {
    match data_type.trim().to_ascii_uppercase().as_str() {
        "TEXT" => "Database-independent text. Length is the maximum number of characters; blank means unspecified.",
        "BINARY" => "Database-independent binary data. Length is the maximum number of bytes; blank means unspecified.",
        "INTEGER" => "Database-independent whole number. The physical model chooses the database's native integer type.",
        "DECIMAL" => "Database-independent exact decimal. Optional parameters specify precision and scale, for example DECIMAL(18,2).",
        "REAL" => "Database-independent floating-point number.",
        "BOOLEAN" => "Database-independent true/false value.",
        "DATE" => "Database-independent calendar date.",
        "TIME" => "Database-independent time of day.",
        "DATETIME" => "Database-independent date and time.",
        "UUID" => "Database-independent universally unique identifier.",
        "ROWVERSION" => "Automatically generated row version for detecting changes. Physical support depends on the database.",
        _ if crate::physical_generation::parse_decimal(data_type).is_some() =>
            "Database-independent exact decimal with precision and scale.",
        _ => "Unresolved logical type. Database-specific names and aliases must be mapped to a database-independent logical type.",
    }
}

pub fn validate_length(data_type: &str, length: Option<u32>) -> Result<(), String> {
    if let Some(length) = length {
        if length == 0 || !supports_length(data_type) {
            return Err("Length must be positive and is only supported for TEXT or BINARY.".into());
        }
    }
    Ok(())
}
