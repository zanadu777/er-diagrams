use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct IslandName {
    pub tables: Vec<u64>,
    pub name: String,
}
