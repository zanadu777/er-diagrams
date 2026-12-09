use super::DatabaseSource;
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ActualDatabase {
    pub name: String,
    pub source: DatabaseSource,
}
