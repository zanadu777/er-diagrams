use super::json::JsonColumn;
use chrono::NaiveDate;
use std::{collections::HashSet, path::Path};

#[derive(Clone, Debug, PartialEq)]
pub struct InferredColumn {
    pub name: String,
    pub data_type: String,
    pub length: Option<u32>,
    pub nullable: bool,
    pub primary_key: bool,
    pub json: JsonColumn,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InferredTable {
    pub layout: super::layout::Layout,
    pub name: String,
    /// Schema as a separate identifier, or None for legacy combined names.
    pub schema_name: Option<String>,
    pub json_table_prefix: Option<String>,
    pub columns: Vec<InferredColumn>,
    pub rows: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Empty,
    Boolean,
    Integer,
    Decimal,
    Date,
    Text,
}

impl Kind {
    pub fn for_value(value: &str) -> Self {
        let value = value.trim();
        if value.is_empty() {
            return Self::Empty;
        }
        if value.eq_ignore_ascii_case("true") || value.eq_ignore_ascii_case("false") {
            return Self::Boolean;
        }
        let digits = value.strip_prefix(['-', '+']).unwrap_or(value);
        if digits.len() > 1 && digits.starts_with('0') && digits.as_bytes()[1].is_ascii_digit() {
            return Self::Text;
        }
        if value.parse::<i64>().is_ok() {
            return Self::Integer;
        }
        if value.parse::<f64>().is_ok_and(f64::is_finite)
            && value.chars().any(|c| matches!(c, '.' | 'e' | 'E'))
        {
            return Self::Decimal;
        }
        if ["%Y-%m-%d", "%m/%d/%Y"]
            .iter()
            .any(|format| NaiveDate::parse_from_str(value, format).is_ok())
        {
            return Self::Date;
        }
        Self::Text
    }

    pub fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::Empty, kind) | (kind, Self::Empty) => kind,
            (a, b) if a == b => a,
            (Self::Integer, Self::Decimal) | (Self::Decimal, Self::Integer) => Self::Decimal,
            _ => Self::Text,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Boolean => "BOOLEAN",
            Self::Integer => "INTEGER",
            Self::Decimal => "DECIMAL",
            Self::Date => "DATE",
            Self::Text | Self::Empty => "TEXT",
        }
    }
}

pub fn infer_file(path: &Path) -> Result<InferredTable, String> {
    let name = table_name(path)?;
    let mut reader = csv::ReaderBuilder::new()
        .from_path(path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let headers = reader
        .headers()
        .map_err(|error| format!("Could not read CSV headers: {error}"))?
        .clone();
    if headers.is_empty() {
        return Err("The CSV file must contain a header row.".into());
    }
    let names: Vec<String> = headers
        .iter()
        .enumerate()
        .map(|(index, name)| {
            if index == 0 {
                name.trim_start_matches('\u{feff}').to_owned()
            } else {
                name.to_owned()
            }
        })
        .collect();
    let mut kinds = vec![Kind::Empty; names.len()];
    let mut nullable = vec![false; names.len()];
    let mut lengths = vec![0_u32; names.len()];
    let mut json = vec![JsonColumn::default(); names.len()];
    let id_index = names
        .iter()
        .position(|name| name.trim().eq_ignore_ascii_case("id"));
    let mut id_values = HashSet::new();
    let mut unique_id = true;
    let mut rows = 0;
    for result in reader.records() {
        let row = result.map_err(|error| format!("Could not read CSV record: {error}"))?;
        rows += 1;
        for (index, value) in row.iter().enumerate() {
            let kind = Kind::for_value(value);
            nullable[index] |= kind == Kind::Empty;
            kinds[index] = kinds[index].merge(kind);
            if !value.trim().is_empty() {
                let length = u32::try_from(value.chars().count()).map_err(|_| {
                    format!(
                        "Column '{}' contains a value too long to measure.",
                        names[index]
                    )
                })?;
                lengths[index] = lengths[index].max(length);
            }
            json[index].observe(value);
            if Some(index) == id_index
                && (kind == Kind::Empty || !id_values.insert(value.trim().to_owned()))
            {
                unique_id = false;
            }
        }
    }
    let columns = names
        .into_iter()
        .zip(json)
        .enumerate()
        .map(|(index, (name, mut json))| {
            json.prepare(&name);
            InferredColumn {
                name,
                data_type: kinds[index].name().to_owned(),
                length: if matches!(kinds[index], Kind::Text | Kind::Empty) && lengths[index] > 0 {
                    Some(lengths[index])
                } else {
                    None
                },
                nullable: rows == 0 || nullable[index],
                primary_key: Some(index) == id_index && rows > 0 && unique_id,
                json,
            }
        })
        .collect();
    Ok(InferredTable {
        layout: super::layout::Layout::default(),
        name: name.to_owned(),
        schema_name: None,
        json_table_prefix: None,
        columns,
        rows,
    })
}

pub fn table_name(path: &Path) -> Result<&str, String> {
    path.file_stem()
        .and_then(|name| name.to_str())
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| format!("Cannot use '{}' as a table name.", path.display()))
}

impl InferredTable {
    pub fn identity_key(&self, case_sensitive: bool) -> (Option<String>, String) {
        let normalize = |name: &str| if case_sensitive { name.to_owned() } else { name.to_lowercase() };
        (
            self.schema_name.as_deref().map(normalize),
            normalize(&self.name),
        )
    }

    pub fn validate(&self) -> Result<(), String> {
        self.validate_names(false)
    }

    pub fn validate_names(&self, case_sensitive: bool) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("Enter a table name.".into());
        }
        if self.schema_name.as_ref().is_some_and(|schema| schema.trim().is_empty() || schema.contains('\0'))
            || self.name.contains('\0')
        {
            return Err("Schema and table names must not be empty or contain NUL.".into());
        }

        let mut names = HashSet::new();
        for column in &self.columns {
            crate::logical_types::validate_length(&column.data_type, column.length)
                .map_err(|error| format!("{}: {error}", column.name))?;
            if column.name.trim().is_empty() {
                return Err("Column names cannot be empty.".into());
            }
            let key = if case_sensitive { column.name.clone() } else { column.name.trim().to_lowercase() };
            if !names.insert(key) {
                return Err(format!("Column name '{}' is duplicated.", column.name));
            }
            if column.data_type.trim().is_empty() {
                return Err(format!("Enter a type for column '{}'.", column.name));
            }
            if column.primary_key && column.nullable {
                return Err(format!(
                    "Primary-key column '{}' cannot allow nulls.",
                    column.name
                ));
            }
        }
        Ok(())
    }
}
