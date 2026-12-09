use crate::diagram::models::{Dbms, Schema};

pub fn generate(logical: &Schema, dbms: Dbms) -> Result<Schema, String> {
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

            if dbms == Dbms::SqlServer
                && column.length.is_some_and(|length| match kind {
                    LogicalKind::Text => length > 4000,
                    LogicalKind::Binary => length > 8000,
                    _ => false,
                })
            {
                return Err(format!(
                    "Length of table '{}' column '{}' cannot be represented in a SQL Server type without a separate constraint.",
                    table.name, column.name
                ));
            }
            column.data_type = native_type(kind, decimal, column.length, dbms);
            column.length = None;
        }
    }

    Ok(physical)
}

#[derive(Clone, Copy)]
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

pub fn native_type(
    kind: LogicalKind,
    decimal: Option<(u8, u8)>,
    length: Option<u32>,
    dbms: Dbms,
) -> String {
    match dbms {
        Dbms::Sqlite => match kind {
            LogicalKind::Text => length
                .map(|n| format!("VARCHAR({n})"))
                .unwrap_or_else(|| "TEXT".into()),
            LogicalKind::Date | LogicalKind::Time | LogicalKind::DateTime | LogicalKind::Uuid => {
                "TEXT".into()
            }
            LogicalKind::Integer | LogicalKind::Boolean => "INTEGER".into(),
            LogicalKind::Decimal => decimal
                .map(|(precision, scale)| format!("DECIMAL({precision},{scale})"))
                .unwrap_or_else(|| "DECIMAL".into()),
            LogicalKind::Real => "REAL".into(),
            LogicalKind::Binary => length
                .map(|n| format!("BLOB({n})"))
                .unwrap_or_else(|| "BLOB".into()),
        },
        Dbms::SqlServer => match kind {
            LogicalKind::Text => match length {
                Some(length @ 1..=4000) => format!("nvarchar({length})"),
                _ => "nvarchar(max)".into(),
            },
            LogicalKind::Integer => "int".into(),
            LogicalKind::Decimal => decimal
                .map(|(precision, scale)| format!("decimal({precision},{scale})"))
                .unwrap_or_else(|| "decimal".into()),
            LogicalKind::Real => "float".into(),
            LogicalKind::Boolean => "bit".into(),
            LogicalKind::Date => "date".into(),
            LogicalKind::Time => "time".into(),
            LogicalKind::DateTime => "datetime2".into(),
            LogicalKind::Binary => match length {
                Some(length @ 1..=8000) => format!("varbinary({length})"),
                _ => "varbinary(max)".into(),
            },
            LogicalKind::Uuid => "uniqueidentifier".into(),
        },
    }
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
