use super::{DatabaseView, IslandName, strong_components};
use crate::diagram::{Column, Diagram, Relationship, Table, ForeignKeyPart, DEFAULT_HEADER_COLOR};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Schema {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_baseline: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<DatabaseView>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sequences: Vec<crate::ddl::metadata::SequenceDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub procedures: Vec<crate::ddl::metadata::ProcedureDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub functions: Vec<crate::ddl::metadata::UserFunction>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub synonyms: Vec<crate::ddl::metadata::SynonymDefinition>,
    #[serde(default, skip_serializing_if = "crate::ddl::metadata::DatabaseCatalog::is_empty")]
    pub catalog: crate::ddl::metadata::DatabaseCatalog,
    pub tables: Vec<Table>,
    pub relationships: Vec<Relationship>,
    #[serde(default)]
    pub island_names: Vec<IslandName>,
}

impl Schema {
    pub fn require_legacy_view_names(&self) -> Result<(), String> {
        if self.views.iter().any(|view| view.schema_name.is_some()) {
            return Err("Separate schema names for views are not yet supported by this operation.".into());
        }
        Ok(())
    }

    pub fn remember_database_state(&mut self) {
        self.refresh_baseline = Some(self.definition_key(true));
    }

    pub fn edited_since_database(&self, incoming: &Self) -> bool {
        match &self.refresh_baseline {
            Some(baseline) => *baseline != self.definition_key(true),
            None => self.definition_key(false) != incoming.definition_key(false),
        }
    }

    pub fn definition_key(&self, details: bool) -> String {
        let key = self.object_definition_key(details);
        if details && !self.catalog.is_empty() {
            return serde_json::json!([key, serde_json::to_value(&self.catalog).expect("serializable catalog metadata")]).to_string();
        }
        key
    }

    fn object_definition_key(&self, details: bool) -> String {
        let endpoint = |table_id, column_id| {
            self.tables.iter().find(|table| table.id == table_id).map(|table| {
                let column = table.columns.iter().find(|column| column.id == column_id).map(|column| column.name.clone());
                serde_json::json!([table.schema_name, table.name, column])
            })
        };
        let mut tables = self.tables.iter().map(|table| {
            let columns = table.columns.iter().map(|column| serde_json::json!([
                column.name, column.data_type, column.length, column.primary_key, column.nullable
            ])).collect::<Vec<_>>();
            let metadata = if details { table.native.as_ref().map(|metadata| {
                let mut metadata = metadata.clone();
                for column in &mut metadata.original_columns { column.id = 0; }
                serde_json::to_value(metadata).expect("serializable native table metadata")
            }) } else { None };
            let definition = serde_json::json!([table.schema_name, table.name, columns, metadata]);
            if table.identity_overrides.is_empty() && table.row_version_columns.is_empty() {
                definition.to_string()
            } else {
                let identity = table.columns.iter().filter_map(|column|
                    table.identity_overrides.get(&column.id).map(|value| (&column.name, value))
                ).collect::<Vec<_>>();
                if table.row_version_columns.is_empty() {
                    serde_json::json!([definition, identity]).to_string()
                } else {
                    let row_versions = table.columns.iter().filter(|column|
                        table.row_version_columns.contains(&column.id)).map(|column| &column.name).collect::<Vec<_>>();
                    serde_json::json!([definition, identity, row_versions]).to_string()
                }
            }
        }).collect::<Vec<_>>();
        tables.sort();
        let mut links = self.relationships.iter().map(|link| serde_json::json!([
            endpoint(link.from_table,link.from_column), endpoint(link.to_table,link.to_column),
        ]).to_string()).collect::<Vec<_>>();
        links.sort();
        let mut views = if details { self.views.iter().map(|view| {
            serde_json::json!([view.schema_name, view.name, view.definition, view.postgres_materialized, view.sql_server]).to_string()
        }).collect::<Vec<_>>() } else { Vec::new() };
        views.sort();
        if details && (!self.sequences.is_empty() || !self.procedures.is_empty() || !self.functions.is_empty() || !self.synonyms.is_empty()) {
            let mut sequences = self.sequences.iter().map(|sequence|
                serde_json::to_string(sequence).expect("serializable sequence metadata")).collect::<Vec<_>>();
            sequences.sort();
            let mut procedures = self.procedures.iter().map(|procedure|
                serde_json::to_string(procedure).expect("serializable procedure metadata")).collect::<Vec<_>>();
            procedures.sort();
            let mut functions = self.functions.iter().map(|function|
                serde_json::to_string(function).expect("serializable function metadata")).collect::<Vec<_>>();
            functions.sort();
            if !self.synonyms.is_empty() {
                let mut synonyms = self.synonyms.iter().map(|synonym|
                    serde_json::to_string(synonym).expect("serializable synonym metadata")).collect::<Vec<_>>();
                synonyms.sort();
                return serde_json::json!([tables,links,views,sequences,procedures,functions,synonyms]).to_string();
            }
            if !functions.is_empty() {
                return serde_json::json!([tables,links,views,sequences,procedures,functions]).to_string();
            }
            if !procedures.is_empty() {
                return serde_json::json!([tables,links,views,sequences,procedures]).to_string();
            }
            return serde_json::json!([tables,links,views,sequences]).to_string();
        }
        serde_json::json!([tables,links,views]).to_string()
    }

    pub fn cycle_groups(&self, members: &[u64]) -> (Vec<Vec<u64>>, Vec<u64>) {
        let mut tables: Vec<_> = self
            .tables
            .iter()
            .filter(|table| members.contains(&table.id))
            .collect();
        tables.sort_by_key(|table| (table.name.to_lowercase(), table.id));
        let indices: std::collections::HashMap<_, _> = tables
            .iter()
            .enumerate()
            .map(|(index, table)| (table.id, index))
            .collect();
        let edges: Vec<_> = self
            .relationships
            .iter()
            .filter_map(|link| {
                Some((
                    *indices.get(&link.from_table)?,
                    *indices.get(&link.to_table)?,
                ))
            })
            .collect();
        let (components, count) = strong_components(tables.len(), &edges);
        let mut groups = vec![Vec::new(); count];
        for (index, table) in tables.iter().enumerate() {
            groups[components[index]].push(table.id);
        }
        let mut cycles = Vec::new();
        let mut non_cyclic = Vec::new();
        for group in groups {
            let self_link = group.len() == 1
                && self
                    .relationships
                    .iter()
                    .any(|link| link.from_table == group[0] && link.to_table == group[0]);
            if group.len() > 1 || self_link {
                cycles.push(group);
            } else {
                non_cyclic.extend(group);
            }
        }
        cycles.sort_by_key(|group| indices[&group[0]]);
        non_cyclic.sort_by_key(|id| indices[id]);
        (cycles, non_cyclic)
    }

    pub fn decomposition(&self) -> (Vec<Vec<u64>>, Vec<u64>) {
        let mut neighbors = std::collections::HashMap::<u64, Vec<u64>>::new();
        for table in &self.tables {
            neighbors.insert(table.id, Vec::new());
        }
        for link in &self.relationships {
            if neighbors.contains_key(&link.from_table) && neighbors.contains_key(&link.to_table) {
                neighbors
                    .get_mut(&link.from_table)
                    .unwrap()
                    .push(link.to_table);
                neighbors
                    .get_mut(&link.to_table)
                    .unwrap()
                    .push(link.from_table);
            }
        }
        let mut tables: Vec<_> = self.tables.iter().collect();
        tables.sort_by_key(|table| (table.name.to_lowercase(), table.id));
        let mut seen = std::collections::HashSet::new();
        let mut islands = Vec::new();
        let mut disconnected = Vec::new();
        for table in tables {
            if !seen.insert(table.id) {
                continue;
            }
            if neighbors[&table.id].is_empty() {
                disconnected.push(table.id);
                continue;
            }
            let mut members = vec![table.id];
            let mut cursor = 0;
            while cursor < members.len() {
                for id in &neighbors[&members[cursor]] {
                    if seen.insert(*id) {
                        members.push(*id);
                    }
                }
                cursor += 1;
            }
            members.sort_unstable();
            islands.push(members);
        }
        (islands, disconnected)
    }

    pub fn island_name(&self, members: &[u64], index: usize) -> String {
        self.island_names
            .iter()
            .find(|entry| entry.tables == members)
            .map(|entry| entry.name.clone())
            .unwrap_or_else(|| format!("Island {}", index + 1))
    }

    pub fn from_plan(plan: &crate::import::plan::ImportPlan) -> Self {
        let mut diagram = Diagram::new();
        let mut columns = Vec::new();
        let mut tables = Vec::new();
        for table in &plan.tables {
            let id = diagram.id();
            let fields: Vec<_> = table
                .columns
                .iter()
                .map(|column| Column {
                    id: diagram.id(),
                    name: column.name.clone(),
                    data_type: column.data_type.clone(),
                    length: column.length,
                    primary_key: column.primary_key,
                    nullable: column.nullable,
                })
                .collect();
            columns.push(fields.iter().map(|column| column.id).collect::<Vec<_>>());
            tables.push(id);
            diagram.tables.push(Table {
                native: None,
                id,
                name: table.name.clone(),
                schema_name: table.schema_name.clone(),
                x: 0.0,
                y: 0.0,
                header_color: DEFAULT_HEADER_COLOR,
                is_lookup: false,
                is_subtype: false,
                is_join: false,
                sync_key: false,
                specified_values: false,
                lookup_rows: Vec::new(),
                identity_overrides: Default::default(),
                row_version_columns: Default::default(),
                columns: fields,
            });
        }
        for link in &plan.links {
            let id = diagram.id();
            diagram.relationships.push(Relationship {
                id,
                from_table: tables[link.child],
                from_column: columns[link.child][link.foreign_key],
                to_table: tables[link.parent],
                to_column: columns[link.parent][link.primary_key],
                foreign_key: link.foreign_key_group.as_ref().map(|group| ForeignKeyPart {
                    group: group.group.clone(),
                    ordinal: group.ordinal,
                    count: group.count,
                    from_table: tables[link.child],
                    from_column: columns[link.child][link.foreign_key],
                    to_table: tables[link.parent],
                    to_column: columns[link.parent][link.primary_key],
                    show_multiple_connectors: false,
                }),
            });
        }
        Self {
            tables: diagram.tables,
            relationships: diagram.relationships,
            procedures: Vec::new(), functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), views: Vec::new(), refresh_baseline: None, island_names: Vec::new(),
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        self.validate_types(false)
    }

    pub fn validate_native(&self) -> Result<(), String> {
        self.validate_types(true)
    }

    pub fn validate_types(&self, native: bool) -> Result<(), String> {
        let mut diagram = Diagram::new();
        diagram.tables = self.tables.clone();
        diagram.relationships = self.relationships.clone();
        diagram.next_id = self
            .tables
            .iter()
            .flat_map(|table| {
                std::iter::once(table.id).chain(table.columns.iter().map(|column| column.id))
            })
            .chain(self.relationships.iter().map(|link| link.id))
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or("Invalid model ID.")?;
        diagram.validate_with_types(native)
    }
}
