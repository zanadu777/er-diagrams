use serde_json::{Value, json};
use std::path::Path;

pub const CURRENT: u64 = 0;
const VERSION_FIELD: &str = "format_version";

pub fn migrate(document: Value, _path: &Path) -> Result<Value, String> {
    let root = document
        .as_object()
        .ok_or("Diagram file must contain a JSON object.")?;
    let version = root
        .get(VERSION_FIELD)
        .ok_or("Diagram format version is missing; unversioned prerelease files are not supported.")?
        .as_u64()
        .ok_or("Diagram format version must be a non-negative integer.")?;
    if version > CURRENT {
        return Err(format!(
            "Diagram format version {version} is newer than the supported version {CURRENT}."
        ));
    }
    Ok(document)
}

pub fn encode(diagram: &crate::diagram::Diagram) -> Result<String, String> {
    let mut value = serde_json::to_value(diagram).map_err(|error| error.to_string())?;
    value
        .as_object_mut()
        .ok_or("Diagram did not serialize as a JSON object.")?
        .insert(VERSION_FIELD.into(), json!(CURRENT));
    serde_json::to_string_pretty(&value).map_err(|error| error.to_string())
}
