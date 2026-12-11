use super::{csv::InferredTable, layout::Layout, plan::{ImportPlan, InferredLink}};
use std::collections::HashSet;

/// Tables, links and native metadata read from a source before the user confirms an import.
pub struct ImportPreview {
    pub views: Vec<crate::diagram::models::DatabaseView>,
    pub sequences: Vec<crate::ddl::metadata::SequenceDefinition>,
    pub synonyms: Vec<crate::ddl::metadata::SynonymDefinition>,
    pub catalog: crate::ddl::metadata::DatabaseCatalog,
    pub procedures: Vec<crate::ddl::metadata::ProcedureDefinition>,
    pub functions: Vec<crate::ddl::metadata::UserFunction>,
    pub table_definitions: Vec<crate::ddl::metadata::TableDefinition>,
    pub native_types: Vec<Vec<String>>,
    pub tables: Vec<InferredTable>,
    pub selected: Vec<bool>,
    pub links: Vec<InferredLink>,
    pub layout: Layout,
}

impl ImportPreview {
    pub fn plan(&self) -> Result<ImportPlan, String> {
        let mut tables = Vec::new();
        let mut indices = vec![None; self.tables.len()];
        let mut names = HashSet::new();
        for (index, table) in self.tables.iter().enumerate() {
            if !self.selected[index] {
                continue;
            }
            table
                .validate()
                .map_err(|error| format!("{}: {error}", table.name))?;
            if !names.insert(table.name.trim().to_lowercase()) {
                return Err(format!("Table name '{}' is duplicated.", table.name));
            }
            indices[index] = Some(tables.len());
            tables.push(table.clone());
        }
        if tables.is_empty() {
            return Err("Select at least one table to import.".into());
        }
        let links = self
            .links
            .iter()
            .filter_map(|link| {
                Some(InferredLink {
                    child: indices[link.child]?,
                    parent: indices[link.parent]?,
                    foreign_key: link.foreign_key,
                    primary_key: link.primary_key,
                    foreign_key_group: link.foreign_key_group.clone(),
                })
            })
            .collect();
        Ok(ImportPlan { tables, links })
    }
}

