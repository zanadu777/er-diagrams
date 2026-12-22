use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct SqlServerView {
    pub original_identity: super::ViewIdentity,
    pub ansi_nulls: bool,
    pub quoted_identifier: bool,
}
