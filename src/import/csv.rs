use super::json::JsonColumn;
use chrono::NaiveDate;
use std::{collections::HashSet, path::Path};

#[derive(Clone, Debug)]
pub(crate) struct InferredColumn {
    pub(crate) name: String,
    pub(crate) data_type: String,
    pub(crate) length: Option<u32>,
    pub(crate) nullable: bool,
    pub(crate) primary_key: bool,
    pub(crate) json: JsonColumn,
}

#[derive(Clone, Debug)]
pub(crate) struct InferredTable {
    pub(crate) layout: super::layout::Layout,
    pub(crate) name: String,
    pub(crate) json_table_prefix: Option<String>,
    pub(crate) columns: Vec<InferredColumn>,
    pub(crate) rows: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Kind {
    #[default]
    Empty,
    Boolean,
    Integer,
    Decimal,
    Date,
    Text,
}

impl Kind {
    pub(super) fn for_value(value: &str) -> Self {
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

    pub(super) fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::Empty, kind) | (kind, Self::Empty) => kind,
            (a, b) if a == b => a,
            (Self::Integer, Self::Decimal) | (Self::Decimal, Self::Integer) => Self::Decimal,
            _ => Self::Text,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Boolean => "BOOLEAN",
            Self::Integer => "INTEGER",
            Self::Decimal => "DECIMAL",
            Self::Date => "DATE",
            Self::Text | Self::Empty => "TEXT",
        }
    }
}

pub(crate) fn infer_file(path: &Path) -> Result<InferredTable, String> {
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
        json_table_prefix: None,
        columns,
        rows,
    })
}

pub(super) fn table_name(path: &Path) -> Result<&str, String> {
    path.file_stem()
        .and_then(|name| name.to_str())
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| format!("Cannot use '{}' as a table name.", path.display()))
}

impl InferredTable {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("Enter a table name.".into());
        }

        let mut names = HashSet::new();
        for column in &self.columns {
            crate::logical_types::validate_length(&column.data_type, column.length)
                .map_err(|error| format!("{}: {error}", column.name))?;
            if column.name.trim().is_empty() {
                return Err("Column names cannot be empty.".into());
            }
            if !names.insert(column.name.trim().to_lowercase()) {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn infer(contents: &str) -> InferredTable {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input.csv");
        std::fs::write(&path, contents).unwrap();
        infer_file(&path).unwrap()
    }

    #[test]
    fn text_lengths_count_characters_across_all_rows_and_keep_whitespace() {
        let table = infer("text,mixed,empty,number\né,123,,1\n  界界界  ,word,,2\n");
        assert_eq!(table.columns[0].length, Some(7));
        assert_eq!(table.columns[1].length, Some(4));
        assert_eq!(table.columns[2].length, None);
        assert_eq!(table.columns[3].length, None);
    }

    #[test]
    fn infers_types_nullable_id_and_embedded_json_without_splitting() {
        let table = infer(
            "\u{feff}id,title,json,release_date,amount,flag,code\n\
            1,\"Film, One\",\"[{\"\"name\"\": \"\"A\"\"}]\",12/10/2009,3.5,true,001\n\
            2,\"Two\nLines\",\"[]\",2007-05-19,,false,002\n",
        );
        assert_eq!(table.rows, 2);
        assert_eq!(table.name, "input");
        assert_eq!(
            table
                .columns
                .iter()
                .map(|c| c.data_type.as_str())
                .collect::<Vec<_>>(),
            vec![
                "INTEGER", "TEXT", "TEXT", "DATE", "DECIMAL", "BOOLEAN", "TEXT"
            ]
        );
        assert!(table.columns[0].primary_key);
        assert!(!table.columns[0].nullable);
        assert!(table.columns[4].nullable);
        assert_eq!(table.columns.len(), 7);
        assert!(table.validate().is_ok());
    }

    #[test]
    fn conflicting_types_and_invalid_dates_are_text() {
        let table = infer("mixed,date,empty,id\n1,02/30/2020,,1\nword,2020-01-01,,1\n");
        assert_eq!(table.columns[0].data_type, "TEXT");
        assert_eq!(table.columns[1].data_type, "TEXT");
        assert_eq!(table.columns[2].data_type, "TEXT");
        assert!(table.columns[2].nullable);
        assert!(!table.columns[3].primary_key);
    }

    #[test]
    fn no_rows_has_no_inferred_key_or_required_columns() {
        let table = infer("id,name\n");
        assert_eq!(table.rows, 0);
        assert!(!table.columns[0].primary_key);
        assert!(
            table
                .columns
                .iter()
                .all(|c| c.nullable && c.data_type == "TEXT")
        );
    }

    #[test]
    fn malformed_records_fail_and_invalid_schema_can_be_corrected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("invalid.csv");
        std::fs::write(&path, "a,b\n1,2,3\n").unwrap();
        assert!(infer_file(&path).is_err());
        std::fs::write(&path, "a,A,\n1,2,3\n").unwrap();
        let mut table = infer_file(&path).unwrap();
        assert!(table.validate().is_err());
        table.columns[1].name = "b".into();
        table.columns[2].name = "c".into();
        assert!(table.validate().is_ok());
    }

    #[test]
    #[ignore = "set ER_IMPORT_SAMPLE to the supplied movie CSV to run"]
    fn infer_real_movie_sample() {
        let path = std::env::var_os("ER_IMPORT_SAMPLE").expect("ER_IMPORT_SAMPLE is required");
        let table = infer_file(Path::new(&path)).unwrap();
        assert_eq!(table.columns.len(), 20);
        assert_eq!(table.rows, 4803);
        let get = |name| table.columns.iter().find(|c| c.name == name).unwrap();
        assert!(get("id").primary_key);
        assert_eq!(get("id").data_type, "INTEGER");
        assert_eq!(get("genres").data_type, "TEXT");
        assert_eq!(get("production_companies").data_type, "TEXT");
        assert_eq!(get("release_date").data_type, "DATE");
        assert_eq!(get("popularity").data_type, "DECIMAL");
        assert!(table.validate().is_ok());
    }
}
