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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mysql: Option<MySqlTrigger>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsupported: Vec<String>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MySqlTrigger {
    pub timing: String,
    pub event: String,
    pub action_order: u64,
    pub statement: String,
    pub sql_mode: String,
    pub character_set_client: String,
    pub collation_connection: String,
    pub database_collation: String,
}
