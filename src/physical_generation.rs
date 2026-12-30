use crate::dbms::{Dialect, RowVersion};
use crate::diagram::models::{Dbms, Schema};
use std::collections::HashMap;

pub type TypeMappings = HashMap<Dbms, HashMap<String, String>>;

pub(crate) fn split_single_precision(declaration: &str) -> Option<(String, &str)> {
    let (prefix, rest) = declaration.trim().split_once('(')?;
    let (parameters, suffix) = rest.split_once(')')?;
    if prefix.trim().is_empty() || parameters.contains('(') || suffix.contains(['(', ')']) {
        return None;
    }
    let base = if suffix.trim().is_empty() {
        prefix.trim().to_owned()
    } else {
        format!("{} {}", prefix.trim(), suffix.trim())
    };
    Some((base, parameters.trim()))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MappingParts {
    pub native: String,
    pub size: String,
    pub precision: String,
    pub scale: String,
}

impl MappingParts {
    pub fn from_declaration(kind: LogicalKind, declaration: &str) -> Self {
        let declaration = declaration.trim();
        let mut parts = Self { native: declaration.to_owned(), ..Default::default() };
        let Some((base, parameters)) = declaration.split_once('(') else { return parts };
        let Some(parameters) = parameters.strip_suffix(')') else { return parts };
        let base = base.trim();
        if base.is_empty() || parameters.contains(['(', ')']) { return parts; }
        match kind {
            LogicalKind::Text | LogicalKind::Binary
                if parameters.trim().eq_ignore_ascii_case("max") || parameters.trim().parse::<u32>().is_ok() =>
            {
                parts.native = base.to_owned();
                parts.size = parameters.trim().to_owned();
            }
            LogicalKind::Decimal => {
                let mut values = parameters.split(',');
                let precision = values.next().unwrap_or("").trim();
                let scale = values.next().map(str::trim);
                if precision.parse::<u8>().is_ok()
                    && scale.is_none_or(|value| value.parse::<u8>().is_ok())
                    && values.next().is_none()
                {
                    parts.native = base.to_owned();
                    parts.precision = precision.to_owned();
                    parts.scale = scale.unwrap_or("").to_owned();
                }
            }
            _ => {}
        }
        parts
    }

    pub fn from_declaration_for_dialect(kind: LogicalKind, declaration: &str, dialect: &dyn Dialect) -> Self {
        if let Some((base, parameters)) = split_single_precision(declaration)
            && dialect.mapped_precision(&base.to_ascii_uppercase()).is_some()
            && parameters.parse::<u8>().is_ok()
        {
            return Self { native: base, precision: parameters.to_owned(), ..Default::default() };
        }
        Self::from_declaration(kind, declaration)
    }

    pub fn declaration(&self) -> Result<String, String> {
        self.declaration_with_precision_range(1..=38, None)
    }

    pub fn declaration_for_dialect(&self, dialect: &dyn Dialect) -> Result<String, String> {
        let base = self.native.split('(').next().unwrap_or(&self.native).trim().to_ascii_uppercase();
        let precision_info = dialect.mapped_precision(&base);
        let range = precision_info.as_ref().map_or(1..=38, |(range, _)| range.clone());
        self.declaration_with_precision_range(range, precision_info.is_some().then_some(dialect))
    }

    fn declaration_with_precision_range(
        &self, precision_range: std::ops::RangeInclusive<u8>, dialect: Option<&dyn Dialect>,
    ) -> Result<String, String> {
        let native = self.native.trim();
        if native.is_empty() { return Err("Native type is required.".into()); }
        let size = self.size.trim();
        let precision = self.precision.trim();
        let scale = self.scale.trim();
        if !size.is_empty() {
            if !size.eq_ignore_ascii_case("max") && !size.parse::<u32>().is_ok_and(|value| value > 0) {
                return Err("Size must be a positive whole number or max.".into());
            }
            if !precision.is_empty() || !scale.is_empty() || native.contains('(') {
                return Err("The native type has conflicting parameters.".into());
            }
            return Ok(format!("{native}({size})"));
        }
        if !precision.is_empty() || !scale.is_empty() {
            let precision = precision.parse::<u8>().ok().filter(|value| precision_range.contains(value))
                .ok_or_else(|| format!("Precision must be between {} and {}.", precision_range.start(), precision_range.end()))?;
            if native.contains('(') { return Err("The native type has conflicting parameters.".into()); }
            if scale.is_empty() {
                return Ok(dialect.map_or_else(|| format!("{native}({precision})"),
                    |dialect| dialect.format_mapped_precision(native, precision)));
            }
            let scale = scale.parse::<u8>().ok().filter(|value| *value <= precision)
                .ok_or("Scale must be a non-negative whole number no greater than precision.")?;
            return Ok(format!("{native}({precision},{scale})"));
        }
        Ok(native.to_owned())
    }
}

pub fn generate(logical: &Schema, dialect: &dyn Dialect) -> Result<Schema, String> {
    generate_with_mappings(logical, dialect, &TypeMappings::new())
}

pub fn generate_with_mappings(
    logical: &Schema, dialect: &dyn Dialect, mappings: &TypeMappings,
) -> Result<Schema, String> {
    generate_with_mapping_sizes(logical, dialect, mappings, true)
}

pub fn generate_with_mapping_sizes(
    logical: &Schema, dialect: &dyn Dialect, mappings: &TypeMappings, use_size: bool,
) -> Result<Schema, String> {
    let mut physical = logical.clone();
    physical.refresh_baseline = None;

    for table in &mut physical.tables {
        let row_versions = table.columns.iter()
            .filter(|column| column.data_type.trim().eq_ignore_ascii_case("ROWVERSION"))
            .count();
        if let RowVersion::Native { max_per_table: Some(limit), .. } = dialect.row_version()
            && row_versions > limit
        {
            let count = if limit == 1 { "one".to_owned() } else { limit.to_string() };
            let columns = if limit == 1 { "column" } else { "columns" };
            return Err(format!("Table '{}' has more than {count} ROWVERSION {columns}; {} permits only {count}.", table.name, dialect.label()));
        }
        for column in &mut table.columns {
            let logical_type = column.data_type.trim();
            let normalized = logical_type.to_ascii_uppercase();
            if normalized == "ROWVERSION" {
                crate::logical_types::validate_definition(logical_type, column.length)
                    .map_err(|error| format!("Invalid type for '{}.{}': {error}", table.name, column.name))?;
                match dialect.row_version() {
                    RowVersion::Native { data_type, .. } => column.data_type = data_type.into(),
                    RowVersion::Trigger { data_type } => {
                        if column.primary_key {
                            return Err(format!("{} row version column '{}.{}' cannot be a primary key.", dialect.label(), table.name, column.name));
                        }
                        column.data_type = data_type.into();
                        column.nullable = false;
                        table.row_version_columns.insert(column.id);
                    }
                    RowVersion::Unsupported => return Err(format!(
                            "ROWVERSION for '{}.{}' cannot yet be generated for {}; automatic versioning is not implemented for this database.",
                            table.name, column.name, dialect.label()
                        )),
                }
                continue;
            }
            column.data_type = mapped_column_type(column, dialect, mappings, use_size)
                .map_err(|error| format!("Invalid mapping for table '{}' column '{}': {error}", table.name, column.name))?;
            column.length = None;
        }
    }

    Ok(physical)
}

pub fn mapped_column_type(
    column: &crate::diagram::Column, dialect: &dyn Dialect, mappings: &TypeMappings, use_size: bool,
) -> Result<String, String> {
    let logical_type = column.data_type.trim();
    let normalized = logical_type.to_ascii_uppercase();
    let decimal = if normalized.starts_with("DECIMAL") {
        parse_decimal(logical_type).ok_or_else(|| format!("Unsupported logical type '{}'.", column.data_type))?
    } else {
        None
    };
    let kind = if decimal.is_some() {
        LogicalKind::Decimal
    } else {
        match normalized.as_str() {
            "TEXT" => LogicalKind::Text, "INTEGER" => LogicalKind::Integer,
            "DECIMAL" => LogicalKind::Decimal, "REAL" => LogicalKind::Real,
            "BOOLEAN" => LogicalKind::Boolean, "DATE" => LogicalKind::Date,
            "TIME" => LogicalKind::Time, "DATETIME" => LogicalKind::DateTime,
            "BINARY" => LogicalKind::Binary, "UUID" => LogicalKind::Uuid,
            _ => return Err(format!("Unsupported logical type '{}'.", column.data_type)),
        }
    };
    crate::logical_types::validate_length(&column.data_type, column.length)?;
    let configured = mappings.get(&dialect.dbms()).and_then(|types| types.get(kind.name()));
    if configured.is_none() && column.length.is_some_and(|length| !dialect.supports_logical_length(kind, length)) {
        return Err(format!("Length cannot be represented in a {} type without a separate constraint.", dialect.label()));
    }
    if let Some(native) = configured {
        let parts = MappingParts::from_declaration_for_dialect(kind, native, dialect);
        if !use_size && column.length.is_none() && decimal.is_none() && parts.native != native.trim() {
            dialect.mapped_type(kind, native, None, None)?;
            Ok(parts.native)
        } else {
            dialect.mapped_type(kind, native, decimal, column.length)
        }
    } else {
        let native = dialect.native_type(kind, decimal, column.length);
        let parts = MappingParts::from_declaration_for_dialect(kind, &native, dialect);
        if !use_size && column.length.is_none() && decimal.is_none() && parts.native != native {
            dialect.mapped_type(kind, &native, None, None)?;
            Ok(parts.native)
        } else {
            Ok(native)
        }
    }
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

impl LogicalKind {
    pub const ALL: [Self; 10] = [
        Self::Text, Self::Integer, Self::Decimal, Self::Real, Self::Boolean,
        Self::Date, Self::Time, Self::DateTime, Self::Binary, Self::Uuid,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "TEXT", Self::Integer => "INTEGER", Self::Decimal => "DECIMAL",
            Self::Real => "REAL", Self::Boolean => "BOOLEAN", Self::Date => "DATE",
            Self::Time => "TIME", Self::DateTime => "DATETIME", Self::Binary => "BINARY",
            Self::Uuid => "UUID",
        }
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
