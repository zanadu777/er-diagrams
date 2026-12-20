use super::csv::{InferredColumn, InferredTable, Kind};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

pub fn infer_file(path: &Path) -> Result<InferredTable, String> {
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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct JsonColumn {
    pub expand: bool,
    pub detected: bool,
    pub error: Option<String>,
    pub schema: JsonSchema,
    pub table: Option<Box<InferredTable>>,
}

impl JsonColumn {
    pub fn observe(&mut self, text: &str) {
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

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn can_expand(&self) -> bool {
        self.detected && self.error.is_none()
    }

    pub fn prepare(&mut self, name: &str) {
        if self.can_expand() {
            self.table = Some(Box::new(self.schema.table(name)));
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct JsonSchema {
    pub rows: usize,
    pub objects: bool,
    pub scalars: bool,
    pub null_elements: usize,
    pub fields: BTreeMap<String, JsonField>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct JsonField {
    pub present: usize,
    pub kind: Kind,
    pub scalar: bool,
    pub nested: Option<JsonSchema>,
    pub max_length: u32,
}

impl JsonField {
    pub fn observe(&mut self, value: &Value) -> Result<(), String> {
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
    pub fn observe(&mut self, value: &Value) -> Result<(), String> {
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

    pub fn table(&self, name: &str) -> InferredTable {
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
            schema_name: None,
            json_table_prefix: None,
            columns,
            rows: self.rows + self.null_elements,
        }
    }
}
