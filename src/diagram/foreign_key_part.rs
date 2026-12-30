use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ForeignKeyPart {
    pub group: String,
    pub ordinal: usize,
    pub count: usize,
    pub from_table: u64,
    pub from_column: u64,
    pub to_table: u64,
    pub to_column: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub show_multiple_connectors: bool,
}
