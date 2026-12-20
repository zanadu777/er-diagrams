use super::{DatabaseSource, PhysicalModel, Schema};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportedModels {
    pub name: String,
    pub logical: Schema,
    pub physical_models: Vec<PhysicalModel>,
}

impl ImportedModels {
    pub fn has_source(&self, source: &DatabaseSource) -> bool {
        self.physical_models.iter().any(|physical| physical.actuals.iter().any(|actual| &actual.source == source))
    }

    pub fn add_physical(&mut self, system: &dyn crate::dbms::DatabaseSystem) -> Result<(), String> {
        let dbms = system.dbms();
        if self.physical_models.iter().any(|model| model.dbms == Some(dbms)) {
            return Err(format!("A {} physical model already exists.", dbms.label()));
        }
        let schema = crate::physical_generation::generate(&self.logical, system)?;
        schema.validate_native()?;
        self.physical_models.push(PhysicalModel { dbms: Some(dbms), schema, presentation: Default::default(), actuals: Vec::new() });
        Ok(())
    }
}
