use super::{ActualDatabase, Dbms, PhysicalPresentation, Schema};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PhysicalModel {
    pub dbms: Option<Dbms>,
    pub schema: Schema,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_properties: Option<crate::dbms::DatabaseCreationOptions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_creation: Option<crate::dbms::DatabaseCreationOptions>,
    #[serde(default)]
    pub presentation: PhysicalPresentation,
    #[serde(default)]
    pub actuals: Vec<ActualDatabase>,
}
