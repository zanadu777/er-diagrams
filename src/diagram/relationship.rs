use super::ForeignKeyPart;
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Relationship {
    pub id: u64,
    pub from_table: u64,
    pub from_column: u64,
    pub to_table: u64,
    pub to_column: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreign_key: Option<ForeignKeyPart>,
}
