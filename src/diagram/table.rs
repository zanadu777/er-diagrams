use super::{Column, default_header_color};
use serde::{Deserialize, Serialize};

pub const DEFAULT_HEADER_COLOR: [u8; 3] = [220, 235, 246];

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Table {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sql_server: Option<crate::ddl::table_script::TableDefinition>,
    pub id: u64,
    pub name: String,
    pub x: f32,
    pub y: f32,
    #[serde(default = "default_header_color")]
    pub header_color: [u8; 3],
    pub columns: Vec<Column>,
}
