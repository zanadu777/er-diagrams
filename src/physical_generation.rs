use crate::dbms::Dialect;
use crate::diagram::models::Schema;

pub fn generate(logical: &Schema, dialect: &dyn Dialect) -> Result<Schema, String> {
    let mut physical = logical.clone();
    physical.refresh_baseline = None;

    for table in &mut physical.tables {
        for column in &mut table.columns {
            let logical_type = column.data_type.trim();
            let normalized = logical_type.to_ascii_uppercase();
            let decimal = if normalized.starts_with("DECIMAL") {
                parse_decimal(logical_type).ok_or_else(|| {
                    format!(
                        "Unsupported logical type '{}' for table '{}' column '{}'.",
                        column.data_type, table.name, column.name
                    )
                })?
            } else {
                None
            };

            let kind = if decimal.is_some() {
                LogicalKind::Decimal
            } else {
                match normalized.as_str() {
                    "TEXT" => LogicalKind::Text,
                    "INTEGER" => LogicalKind::Integer,
                    "DECIMAL" => LogicalKind::Decimal,
                    "REAL" => LogicalKind::Real,
                    "BOOLEAN" => LogicalKind::Boolean,
                    "DATE" => LogicalKind::Date,
                    "TIME" => LogicalKind::Time,
                    "DATETIME" => LogicalKind::DateTime,
                    "BINARY" => LogicalKind::Binary,
                    "UUID" => LogicalKind::Uuid,
                    _ => {
                        return Err(format!(
                            "Unsupported logical type '{}' for table '{}' column '{}'.",
                            column.data_type, table.name, column.name
                        ));
                    }
                }
            };

            crate::logical_types::validate_length(&column.data_type, column.length).map_err(
                |error| {
                    format!(
                        "Invalid type declaration for table '{}' column '{}': {error}",
                        table.name, column.name
                    )
                },
            )?;

            if column.length.is_some_and(|length| !dialect.supports_logical_length(kind, length)) {
                return Err(format!(
                    "Length of table '{}' column '{}' cannot be represented in a {} type without a separate constraint.",
                    table.name, column.name, dialect.label()
                ));
            }
            column.data_type = dialect.native_type(kind, decimal, column.length);
            column.length = None;
        }
    }

    Ok(physical)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogicalKind {
    Text,
    Integer,
    Decimal,
    Real,
    Boolean,
    Date,
    Time,
    DateTime,
    Binary,
    Uuid,
}

pub fn parse_decimal(data_type: &str) -> Option<Option<(u8, u8)>> {
    let upper = data_type.trim().to_ascii_uppercase();
    let rest = upper.strip_prefix("DECIMAL")?;
    let rest = rest.trim();
    if rest.is_empty() {
        return Some(None);
    }
    let parameters = rest.strip_prefix('(')?.strip_suffix(')')?;
    let (precision, scale) = parameters.split_once(',').unwrap_or((parameters, "0"));
    let precision = precision.trim().parse::<u8>().ok()?;
    let scale = scale.trim().parse::<u8>().ok()?;
    if !(1..=38).contains(&precision) || scale > precision {
        return None;
    }
    Some(Some((precision, scale)))
}
