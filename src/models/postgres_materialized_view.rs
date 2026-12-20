use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PostgresMaterializedView {
    pub original_identity: super::ViewIdentity,
    pub original_definition: Option<String>,
    pub comment: Option<String>,
    pub owner: Option<String>,
    pub acl: Option<String>,
    pub grants: Vec<super::PostgresMaterializedGrant>,
    pub access_method: Option<String>,
    pub tablespace: Option<String>,
    pub storage_options: Vec<String>,
    pub toast_options: Vec<String>,
    pub columns: Vec<super::PostgresMaterializedColumn>,
    pub indexes: Vec<super::PostgresMaterializedIndex>,
}
