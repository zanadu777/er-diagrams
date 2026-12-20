use super::{Column, default_header_color};
use serde::{Deserialize, Serialize};

pub const DEFAULT_HEADER_COLOR: [u8; 3] = [220, 235, 246];

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Table {
    /// Native metadata imported from or scripted for the model's DBMS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native: Option<crate::ddl::metadata::TableDefinition>,
    pub id: u64,
    pub name: String,
    /// Explicit schema for structured table names; absent for legacy combined names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_name: Option<String>,
    pub x: f32,
    pub y: f32,
    #[serde(default = "default_header_color")]
    pub header_color: [u8; 3],
    pub columns: Vec<Column>,
}

impl Table {
    pub fn identity(&self) -> super::TableIdentity {
        super::TableIdentity { schema_name: self.schema_name.clone(), name: self.name.clone() }
    }

    pub fn qualified_name(&self) -> String {
        super::qualified_display_name(self.schema_name.as_deref(), &self.name)
    }
}
