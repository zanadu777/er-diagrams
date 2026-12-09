use super::{DatabaseSource, Dbms, PhysicalModel, Schema};
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct SavedModels {
    pub name: String,
    pub logical: Schema,
    #[serde(default)]
    pub physical_models: Option<Vec<PhysicalModel>>,
    #[serde(default)]
    pub physical: Option<Schema>,
    #[serde(default)]
    pub physical_dbms: Option<Dbms>,
    #[serde(default)]
    pub source: Option<DatabaseSource>,
}
