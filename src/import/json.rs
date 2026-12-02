use super::csv::{InferredColumn, InferredTable, Kind};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

pub(crate) fn infer_file(path: &Path) -> Result<InferredTable, String> {
    let name = super::csv::table_name(path)?;
    let contents =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let value: Value = serde_json::from_str(contents.trim_start_matches('\u{feff}'))
        .map_err(|error| format!("{}: Invalid JSON: {error}", path.display()))?;
    if !value.is_object() && !value.is_array() {
        return Err("The JSON root must be an object or an array.".into());
    }
    let mut schema = JsonSchema::default();
    schema
        .observe(&value)
        .map_err(|error| format!("Cannot infer JSON structure: {error}"))?;
    Ok(schema.table(name))
}

#[derive(Clone, Debug, Default)]
pub(crate) struct JsonColumn {
    pub(crate) expand: bool,
    pub(crate) detected: bool,
    error: Option<String>,
    schema: JsonSchema,
    pub(crate) table: Option<Box<InferredTable>>,
}

impl JsonColumn {
    pub(super) fn observe(&mut self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        match serde_json::from_str::<Value>(text) {
            Ok(value @ (Value::Object(_) | Value::Array(_))) => {
                self.detected = true;
                if let Err(error) = self.schema.observe(&value) {
                    self.error.get_or_insert(error);
                }
            }
            Ok(Value::Null) => {}
            _ => {
                self.error
                    .get_or_insert("Some non-empty cells are not JSON objects or arrays.".into());
            }
        }
    }

    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub(crate) fn can_expand(&self) -> bool {
        self.detected && self.error.is_none()
    }

    pub(super) fn prepare(&mut self, name: &str) {
        if self.can_expand() {
            self.table = Some(Box::new(self.schema.table(name)));
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct JsonSchema {
    rows: usize,
    objects: bool,
    scalars: bool,
    null_elements: usize,
    fields: BTreeMap<String, JsonField>,
}

#[derive(Clone, Debug, Default)]
struct JsonField {
    present: usize,
    kind: Kind,
    scalar: bool,
    nested: Option<JsonSchema>,
    max_length: u32,
}

impl JsonField {
    fn observe(&mut self, value: &Value) -> Result<(), String> {
        if value.is_null() {
            return Ok(());
        }
        self.present += 1;
        let length = if let Value::String(text) = value {
            text.chars().count()
        } else {
            value.to_string().chars().count()
        };
        self.max_length = self.max_length.max(
            u32::try_from(length).map_err(|_| "A JSON value is too long to measure.".to_owned())?,
        );
        if value.is_object() || value.is_array() {
            if self.scalar {
                return Err("A JSON field mixes nested structures with scalar values.".into());
            }
            self.nested.get_or_insert_default().observe(value)
        } else {
            if self.nested.is_some() {
                return Err("A JSON field mixes nested structures with scalar values.".into());
            }
            self.scalar = true;
            let kind = match value {
                Value::Bool(_) => Kind::Boolean,
                Value::Number(number) if number.is_i64() || number.is_u64() => Kind::Integer,
                Value::Number(_) => Kind::Decimal,
                Value::String(text) => {
                    // JSON strings are text, except recognizable dates.
                    if Kind::for_value(text) == Kind::Date {
                        Kind::Date
                    } else {
                        Kind::Text
                    }
                }
                _ => unreachable!("null and structured values were handled above"),
            };
            self.kind = self.kind.merge(kind);
            Ok(())
        }
    }
}

impl JsonSchema {
    fn observe(&mut self, value: &Value) -> Result<(), String> {
        match value {
            Value::Array(values) => {
                for value in values {
                    if value.is_null() {
                        self.null_elements += 1;
                        continue;
                    }

                    if value.is_array() {
                        return Err("Arrays directly containing arrays cannot be expanded.".into());
                    }
                    self.observe(value)?;
                }
            }
            Value::Object(fields) => {
                if self.scalars {
                    return Err("A JSON array mixes objects with scalar elements.".into());
                }
                self.objects = true;
                self.rows += 1;
                for (name, value) in fields {
                    self.fields
                        .entry(name.clone())
                        .or_default()
                        .observe(value)
                        .map_err(|error| format!("Field '{name}': {error}"))?;
                }
            }
            value => {
                if self.objects {
                    if value.is_null() {
                        return Ok(());
                    }
                    return Err("A JSON array mixes objects with scalar elements.".into());
                }
                // Null elements alone do not determine an array's element shape.
                if value.is_null() {
                    return Ok(());
                }
                self.scalars = true;
                self.rows += 1;
                self.fields
                    .entry("value".into())
                    .or_default()
                    .observe(value)?;
            }
        }
        Ok(())
    }

    fn table(&self, name: &str) -> InferredTable {
        let mut columns: Vec<_> = self
            .fields
            .iter()
            .map(|(name, field)| InferredColumn {
                name: name.clone(),
                data_type: if field.nested.is_some() {
                    "TEXT"
                } else {
                    field.kind.name()
                }
                .into(),
                nullable: field.present
                    < self.rows + if self.scalars { self.null_elements } else { 0 }
                    || field.kind == Kind::Empty,
                primary_key: false,
                length: if (field.nested.is_some() || field.kind == Kind::Text)
                    && field.max_length > 0
                {
                    Some(field.max_length)
                } else {
                    None
                },
                json: if let Some(nested) = &field.nested {
                    JsonColumn {
                        expand: true,
                        detected: true,
                        table: Some(Box::new(nested.table(name))),
                        ..Default::default()
                    }
                } else {
                    JsonColumn::default()
                },
            })
            .collect();
        super::plan::ensure_key(&mut columns);
        InferredTable {
            layout: super::layout::Layout::default(),
            name: name.into(),
            json_table_prefix: None,
            columns,
            rows: self.rows + self.null_elements,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn infer(contents: &str) -> Result<InferredTable, String> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.json");
        std::fs::write(&path, contents).unwrap();
        infer_file(&path)
    }

    #[test]
    fn infers_report_and_all_nested_rows_with_length_and_nullability() {
        let preview = infer(r#"{
          "edition": "Q3 2026",
          "bulk_file_dated": "2026-08-25",
          "minimum_complaints_per_vehicle": 10,
          "rows": [
            {"rank": 1, "vehicle": "2010 Ford Fusion", "make": "Ford", "complaints": 5126},
            {"rank": 2, "vehicle": "2011 Hyundai Sonata", "make": "Hyundai", "model": "Sonata", "complaints": 3374}
          ]
        }"#).unwrap();
        assert_eq!(preview.name, "report");
        assert_eq!(preview.rows, 1);
        let get = |table: &InferredTable, name: &str| {
            table
                .columns
                .iter()
                .find(|c| c.name == name)
                .unwrap()
                .clone()
        };
        assert_eq!(get(&preview, "bulk_file_dated").data_type, "DATE");
        assert_eq!(get(&preview, "edition").length, Some(7));
        assert_eq!(
            get(&preview, "minimum_complaints_per_vehicle").data_type,
            "INTEGER"
        );
        let rows = get(&preview, "rows");
        assert!(rows.json.expand);
        let child = rows.json.table.unwrap();
        assert_eq!(child.rows, 2);
        assert_eq!(get(&child, "vehicle").length, Some(19));
        assert_eq!(get(&child, "make").length, Some(7));
        assert!(get(&child, "model").nullable);
        assert!(!get(&child, "rank").nullable);
        let plan = preview.plan().unwrap();
        assert_eq!(plan.tables.len(), 2);
        assert_eq!(plan.links.len(), 1);
        assert_eq!(plan.tables[1].name, "report_rows");
        let link = &plan.links[0];
        assert_eq!(
            plan.tables[link.parent].columns[link.primary_key].name,
            "_row_id"
        );
        assert_eq!(
            plan.tables[link.child].columns[link.foreign_key].name,
            "report__row_id"
        );
    }

    #[test]
    fn arrays_and_objects_handle_null_empty_nested_and_scalar_values() {
        let table =
            infer(r#"[{"name":"a","items":[1,2]}, {"name":null,"items":[3,null],"extra":true}]"#)
                .unwrap();
        assert_eq!(table.rows, 2);
        assert!(
            table
                .columns
                .iter()
                .find(|c| c.name == "name")
                .unwrap()
                .nullable
        );
        assert!(
            table
                .columns
                .iter()
                .find(|c| c.name == "extra")
                .unwrap()
                .nullable
        );
        let plan = table.plan().unwrap();
        assert_eq!(plan.tables.len(), 2);
        let value = plan.tables[1]
            .columns
            .iter()
            .find(|c| c.name == "value")
            .unwrap();
        assert_eq!(value.data_type, "INTEGER");
        assert!(value.nullable);
        let empty = infer("\u{feff}[]").unwrap();
        assert_eq!(empty.rows, 0);
        assert!(empty.plan().is_ok());
        let scalars = infer(r#"["a","abcd",null]"#).unwrap();
        let value = scalars.columns.iter().find(|c| c.name == "value").unwrap();
        assert_eq!(value.length, Some(4));
        assert!(value.nullable);
        assert_eq!(scalars.rows, 3);
    }

    #[test]
    fn invalid_or_incompatible_json_is_reported() {
        for contents in ["{broken", "42", "null", r#"[{"x":1}, 2]"#, "[[1]]"] {
            assert!(infer(contents).is_err(), "{contents}");
        }
        let error = infer(r#"{"rows":[{"details":1},{"details":{}}]}"#).unwrap_err();
        assert!(error.contains("Field 'rows': Field 'details':"), "{error}");
    }
}
