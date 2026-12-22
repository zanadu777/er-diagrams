use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct DatabaseView {
    pub name: String,
    /// Schema as a separate identifier when provided by the importer or model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_name: Option<String>,
    pub definition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub postgres_materialized: Option<super::PostgresMaterializedView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sql_server: Option<super::SqlServerView>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub triggers: Vec<crate::ddl::metadata::TriggerDefinition>,
}

impl DatabaseView {
    pub fn identity(&self) -> super::ViewIdentity {
        super::ViewIdentity { schema_name: self.schema_name.clone(), name: self.name.clone() }
    }

    pub fn qualified_name(&self) -> String {
        crate::diagram::qualified_display_name(self.schema_name.as_deref(), &self.name)
    }
}
