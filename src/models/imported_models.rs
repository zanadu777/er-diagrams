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
        self.add_physical_with_mappings(system, &Default::default())
    }

    pub fn add_physical_with_mappings(
        &mut self, system: &dyn crate::dbms::DatabaseSystem,
        mappings: &crate::physical_generation::TypeMappings,
    ) -> Result<(), String> {
        self.add_physical_with_creation_options(system, mappings, &Default::default())
    }

    pub fn add_physical_with_creation_options(
        &mut self, system: &dyn crate::dbms::DatabaseSystem,
        mappings: &crate::physical_generation::TypeMappings,
        options: &crate::dbms::DatabaseCreationOptions,
    ) -> Result<(), String> {
        self.add_physical_with_mapping_sizes(system, mappings, options, true)
    }

    pub fn add_physical_with_mapping_sizes(
        &mut self, system: &dyn crate::dbms::DatabaseSystem,
        mappings: &crate::physical_generation::TypeMappings,
        options: &crate::dbms::DatabaseCreationOptions,
        use_size: bool,
    ) -> Result<(), String> {
        let dbms = system.dbms();
        if self.physical_models.iter().any(|model| model.dbms == Some(dbms)) {
            return Err(format!("A {} physical model already exists.", dbms.label()));
        }
        let schema = crate::physical_generation::generate_with_mapping_sizes(&self.logical, system, mappings, use_size)?;
        schema.validate_native()?;
        system.validate_database_creation_options(options)?;
        self.physical_models.push(PhysicalModel {
            dbms: Some(dbms), schema, database_creation: Some(options.clone()), database_properties: None,
            presentation: Default::default(), actuals: Vec::new(),
        });
        Ok(())
    }
}
