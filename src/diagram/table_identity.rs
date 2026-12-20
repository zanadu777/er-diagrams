use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Hash, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableIdentity {
    pub schema_name: Option<String>,
    pub name: String,
}
