use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PostgresMaterializedColumn {
    pub name: String,
    pub comment: Option<String>,
    pub acl: Option<String>,
    pub statistics_target: Option<i32>,
    pub storage: Option<String>,
    pub compression: Option<String>,
    pub options: Vec<String>,
}
