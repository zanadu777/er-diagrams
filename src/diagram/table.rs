use super::{Column, default_header_color};
use serde::{Deserialize, Serialize};

pub const DEFAULT_HEADER_COLOR: [u8; 3] = [220, 235, 246];

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Table {
    /// Native metadata imported from or scripted for the model's DBMS. The
    /// serialized name predates support for other database systems.
    #[serde(rename = "sql_server", default, skip_serializing_if = "Option::is_none")]
    pub native: Option<crate::ddl::metadata::TableDefinition>,
    pub id: u64,
    pub name: String,
    pub x: f32,
    pub y: f32,
    #[serde(default = "default_header_color")]
    pub header_color: [u8; 3],
    pub columns: Vec<Column>,
}
