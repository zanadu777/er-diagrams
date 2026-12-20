use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PostgresMaterializedIndex {
    pub name: String,
    pub comment: Option<String>,
    pub definition: Option<String>,
    pub tablespace: Option<String>,
    pub valid: bool,
    pub ready: bool,
    pub live: bool,
}
