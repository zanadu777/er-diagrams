use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PostgresMaterializedGrant {
    pub column: Option<String>,
    pub grantor: String,
    /// None represents PUBLIC, which is not the same as a role named "public".
    pub grantee: Option<String>,
    pub privilege: String,
    pub grantable: bool,
}
