use super::{ActualDatabase, Dbms, PhysicalPresentation, Schema};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PhysicalModel {
    pub dbms: Option<Dbms>,
    pub schema: Schema,
    #[serde(default)]
    pub presentation: PhysicalPresentation,
    #[serde(default)]
    pub actuals: Vec<ActualDatabase>,
}
