use crate::diagram::TableIdentity;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SequenceOwner {
    pub table: TableIdentity,
    pub column: String,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SequenceDefinition {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mariadb_definition: Option<String>,
    pub schema: String,
    pub name: String,
    pub data_type: String,
    pub start: String,
    pub increment: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_value: Option<String>,
    pub minimum: String,
    pub maximum: String,
    pub cycle: bool,
    pub cache: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsupported: Vec<String>,
    /// PostgreSQL `OWNED BY` table identity and column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owned_by: Option<SequenceOwner>,
}

impl SequenceDefinition {
    pub fn qualified_name(&self) -> String {
        if self.schema.is_empty() {
            self.name.clone()
        } else {
            format!("{}.{}", self.schema, self.name)
        }
    }
}
