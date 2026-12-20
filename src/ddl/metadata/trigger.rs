use serde::{Deserialize, Serialize};

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TriggerDefinition {
    pub schema: String,
    pub name: String,
    pub sql: Option<String>,
    pub ansi: bool,
    pub quoted: bool,
    pub disabled: bool,
    pub orders: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsupported: Vec<String>,
}
