use super::{ActualDatabase, DatabaseSource, PhysicalModel, Schema, saved_models::SavedModels};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize)]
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

impl<'de> Deserialize<'de> for ImportedModels {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let saved = SavedModels::deserialize(deserializer)?;
        let physical_models = if let Some(models) = saved.physical_models {
            models
        } else if let Some(schema) = saved.physical {
            let actuals = saved.source.into_iter().map(|source| ActualDatabase {
                name: source.default_name(),
                source,
            }).collect::<Vec<_>>();
            let dbms = saved.physical_dbms.or_else(|| actuals.first().map(|a| a.source.dbms()));
            vec![PhysicalModel { dbms, schema, presentation: Default::default(), actuals }]
        } else {
            return Err(serde::de::Error::custom("Model has no physical model data."));
        };
        Ok(Self { name: saved.name, logical: saved.logical, physical_models })
    }
}
