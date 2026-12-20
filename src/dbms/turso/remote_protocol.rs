//! Incremental decoding for a single-step Turso SQL-over-HTTP cursor.
//!
//! The transport must validate the response's base URL before sending any
//! subsequent request, and redact credentials from errors shown to users.

use base64::{
    Engine,
    alphabet::STANDARD,
    engine::{DecodePaddingMode, general_purpose::GeneralPurpose},
};
use serde::Deserialize;
use serde_json::Value as JsonValue;

use crate::dbms::query::{MAX_COLUMNS, MAX_RESULT_BYTES};

const MAX_LINE_BYTES: usize = MAX_RESULT_BYTES;

pub enum CursorEvent {
    Header {
        baton: Option<String>,
        base_url: Option<String>,
    },
    Columns(Vec<Option<String>>),
    Row(Vec<::turso::Value>),
    StepEnd,
    Complete,
}

#[derive(Deserialize)]
struct Header {
    baton: Option<String>,
    base_url: Option<String>,
}

#[derive(Deserialize)]
struct Column {
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum WireValue {
    Null,
    Integer { value: String },
    Float { value: Option<f64> },
    Text { value: String },
    Blob { base64: String },
}

impl WireValue {
    fn decode(self) -> Result<::turso::Value, String> {
        Ok(match self {
            Self::Null => ::turso::Value::Null,
            Self::Integer { value } => {
                ::turso::Value::Integer(value.parse().map_err(|_| "Invalid Turso integer value.")?)
            }
            Self::Float { value } => ::turso::Value::Real(value.unwrap_or(f64::NAN)),
            Self::Text { value } => ::turso::Value::Text(value),
            Self::Blob { base64 } => {
                let engine = GeneralPurpose::new(
                    &STANDARD,
                    base64::engine::general_purpose::GeneralPurposeConfig::new()
                        .with_decode_padding_mode(DecodePaddingMode::Indifferent),
                );
                let bytes = engine
                    .decode(base64)
                    .map_err(|_| "Invalid Turso blob value.")?;
                ::turso::Value::Blob(bytes)
            }
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Header,
    Begin,
    Rows(usize),
    End,
    Complete,
    Failed,
}

pub struct CursorDecoder {
    state: State,
    line: Vec<u8>,
}

impl Default for CursorDecoder {
    fn default() -> Self {
        Self {
            state: State::Header,
            line: Vec::new(),
        }
    }
}

impl CursorDecoder {
    /// Decode arbitrary body chunks without retaining previous rows.
    pub fn push(
        &mut self,
        mut chunk: &[u8],
        mut emit: impl FnMut(CursorEvent) -> Result<(), String>,
    ) -> Result<(), String> {
        if self.state == State::Failed {
            return Err("The Turso cursor is no longer usable.".into());
        }
        while !chunk.is_empty() {
            let end = chunk.iter().position(|byte| *byte == b'\n');
            let count = end.unwrap_or(chunk.len());
            if self.line.len().saturating_add(count) > MAX_LINE_BYTES {
                self.state = State::Failed;
                return Err("A Turso cursor entry exceeds the size limit.".into());
            }
            self.line.extend_from_slice(&chunk[..count]);
            chunk = &chunk[count + usize::from(end.is_some())..];
            if end.is_some() {
                if let Err(error) = self.read_line(&mut emit) {
                    self.state = State::Failed;
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    /// Require both a completed step and the protocol's terminating entry.
    pub fn finish(
        &mut self,
        mut emit: impl FnMut(CursorEvent) -> Result<(), String>,
    ) -> Result<(), String> {
        if !self.line.is_empty() {
            if let Err(error) = self.read_line(&mut emit) {
                self.state = State::Failed;
                return Err(error);
            }
        }
        if self.state != State::Complete {
            self.state = State::Failed;
            return Err("The Turso cursor ended before its completion marker.".into());
        }
        Ok(())
    }

    fn read_line(
        &mut self,
        emit: &mut impl FnMut(CursorEvent) -> Result<(), String>,
    ) -> Result<(), String> {
        let line = std::mem::take(&mut self.line);
        if line.iter().all(u8::is_ascii_whitespace) {
            return Ok(());
        }
        if self.state == State::Complete {
            return Err("The Turso cursor returned data after its completion marker.".into());
        }
        let entry: JsonValue =
            serde_json::from_slice(&line).map_err(|_| "Invalid Turso cursor response.")?;
        if self.state == State::Header {
            let header: Header = serde_json::from_value(entry)
                .map_err(|_| "Invalid Turso cursor response header.")?;
            self.state = State::Begin;
            return emit(CursorEvent::Header {
                baton: header.baton,
                base_url: header.base_url,
            });
        }
        let kind = entry
            .get("type")
            .and_then(JsonValue::as_str)
            .ok_or("Missing Turso cursor entry type.")?;
        match kind {
            "step_begin" if self.state == State::Begin => {
                if entry.get("step").and_then(JsonValue::as_u64) != Some(0) {
                    return Err("Unexpected Turso cursor step.".into());
                }
                let columns: Vec<Column> = serde_json::from_value(
                    entry.get("cols").cloned().ok_or("Missing Turso columns.")?,
                )
                .map_err(|_| "Invalid Turso columns.")?;
                if columns.len() > MAX_COLUMNS {
                    return Err("The Turso result has too many columns.".into());
                }
                self.state = State::Rows(columns.len());
                emit(CursorEvent::Columns(
                    columns.into_iter().map(|column| column.name).collect(),
                ))
            }
            "row" => {
                let State::Rows(count) = self.state else {
                    return Err("Unexpected Turso cursor row.".into());
                };
                let values: Vec<WireValue> =
                    serde_json::from_value(entry.get("row").cloned().ok_or("Missing Turso row.")?)
                        .map_err(|_| "Invalid Turso row.")?;
                if values.len() != count {
                    return Err("The Turso row has an unexpected number of columns.".into());
                }
                let values = values
                    .into_iter()
                    .map(WireValue::decode)
                    .collect::<Result<Vec<_>, _>>()?;
                emit(CursorEvent::Row(values))
            }
            "step_end" if matches!(self.state, State::Rows(_)) => {
                self.state = State::End;
                emit(CursorEvent::StepEnd)
            }
            "step_error" | "error" => {
                if kind == "step_error"
                    && (entry.get("step").and_then(JsonValue::as_u64) != Some(0)
                        || !matches!(self.state, State::Begin | State::Rows(_)))
                {
                    return Err("Unexpected Turso cursor error step.".into());
                }
                let message = entry
                    .get("error")
                    .and_then(|error| error.get("message"))
                    .and_then(JsonValue::as_str)
                    .ok_or("Invalid Turso server error.")?;
                Err(format!("Turso server error: {message}"))
            }
            "replication_index" if self.state == State::End => {
                self.state = State::Complete;
                emit(CursorEvent::Complete)
            }
            "step_begin" | "step_end" | "replication_index" => {
                Err("Unexpected Turso cursor entry order.".into())
            }
            _ => Ok(()),
        }
    }
}
