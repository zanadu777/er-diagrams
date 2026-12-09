use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct DatabaseView {
    pub name: String,
    pub definition: Option<String>,
}
