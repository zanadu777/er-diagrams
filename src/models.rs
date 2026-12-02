use super::{Column, Diagram, Relationship, Table};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub(crate) fn strong_components(count: usize, edges: &[(usize, usize)]) -> (Vec<usize>, usize) {
    let mut children = vec![Vec::new(); count];
    let mut parents = vec![Vec::new(); count];
    for &(parent, child) in edges {
        children[parent].push(child);
        parents[child].push(parent);
    }
    let mut visited = vec![false; count];
    let mut order = Vec::with_capacity(count);
    for root in 0..count {
        if visited[root] {
            continue;
        }
        visited[root] = true;
        let mut pending = vec![(root, 0)];
        while let Some((node, next)) = pending.last_mut() {
            if let Some(&child) = children[*node].get(*next) {
                *next += 1;
                if !visited[child] {
                    visited[child] = true;
                    pending.push((child, 0));
                }
            } else {
                order.push(*node);
                pending.pop();
            }
        }
    }
    let mut component = vec![usize::MAX; count];
    let mut components = 0;
    for root in order.into_iter().rev() {
        if component[root] != usize::MAX {
            continue;
        }
        component[root] = components;
        let mut pending = vec![root];
        while let Some(node) = pending.pop() {
            for &parent in &parents[node] {
                if component[parent] == usize::MAX {
                    component[parent] = components;
                    pending.push(parent);
                }
            }
        }
        components += 1;
    }
    (component, components)
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Schema {
    pub(crate) tables: Vec<Table>,
    pub(crate) relationships: Vec<Relationship>,
    #[serde(default)]
    pub(crate) island_names: Vec<IslandName>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct IslandName {
    pub(crate) tables: Vec<u64>,
    pub(crate) name: String,
}

impl Schema {
    pub(crate) fn cycle_groups(&self, members: &[u64]) -> (Vec<Vec<u64>>, Vec<u64>) {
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

    pub(crate) fn decomposition(&self) -> (Vec<Vec<u64>>, Vec<u64>) {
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

    pub(crate) fn island_name(&self, members: &[u64], index: usize) -> String {
        self.island_names
            .iter()
            .find(|entry| entry.tables == members)
            .map(|entry| entry.name.clone())
            .unwrap_or_else(|| format!("Island {}", index + 1))
    }

    pub(crate) fn from_plan(plan: &crate::import::plan::ImportPlan) -> Self {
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
                id,
                name: table.name.clone(),
                x: 0.0,
                y: 0.0,
                header_color: super::DEFAULT_HEADER_COLOR,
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
            });
        }
        Self {
            tables: diagram.tables,
            relationships: diagram.relationships,
            island_names: Vec::new(),
        }
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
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
        diagram.validate()
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct ImportedModels {
    pub(crate) name: String,
    pub(crate) logical: Schema,
    pub(crate) physical: Schema,
    #[serde(default)]
    pub(crate) physical_dbms: Option<Dbms>,
    pub(crate) source: Option<DatabaseSource>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Dbms {
    Sqlite,
    SqlServer,
}

impl Dbms {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Sqlite => "SQLite",
            Self::SqlServer => "SQL Server",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum DatabaseSource {
    Sqlite {
        path: PathBuf,
    },
    SqlServer {
        profile_name: String,
        host: String,
        port: String,
        database: String,
        windows_auth: bool,
        ca_file: String,
        trust_server_certificate: bool,
    },
}

impl DatabaseSource {
    pub(crate) fn dbms(&self) -> Dbms {
        match self {
            Self::Sqlite { .. } => Dbms::Sqlite,
            Self::SqlServer { .. } => Dbms::SqlServer,
        }
    }

    pub(crate) fn sql_server(profile: &crate::vault::Profile) -> Self {
        Self::SqlServer {
            profile_name: profile.name.trim().to_owned(),
            host: profile.host.clone(),
            port: profile.port.clone(),
            database: profile.database.clone(),
            windows_auth: profile.windows_auth,
            ca_file: profile.ca_file.clone(),
            trust_server_certificate: profile.trust_server_certificate,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycle_groups_separate_linked_cycles_and_exclude_their_dependents() {
        let mut diagram = Diagram::new();
        let ids: Vec<_> = (0..8).map(|_| diagram.add_table()).collect();
        for (index, table) in diagram.tables.iter_mut().enumerate() {
            table.name = format!("Table{index}");
        }
        for (child, parent) in [
            (0, 1),
            (1, 0),
            (2, 1),
            (3, 2),
            (3, 4),
            (4, 3),
            (5, 4),
            (6, 6),
            (6, 5),
        ] {
            diagram.link_tables(ids[child], ids[parent]).unwrap();
        }
        let mut schema = Schema {
            tables: diagram.tables,
            relationships: diagram.relationships,
            island_names: vec![],
        };
        let (islands, disconnected) = schema.decomposition();
        assert_eq!(islands.len(), 1);
        assert_eq!(disconnected, vec![ids[7]]);
        assert_eq!(
            schema.cycle_groups(&islands[0]),
            (
                vec![ids[0..2].to_vec(), ids[3..5].to_vec(), vec![ids[6]]],
                vec![ids[2], ids[5]],
            )
        );
        assert_eq!(
            schema.cycle_groups(&ids[..2]),
            (vec![ids[..2].to_vec()], vec![])
        );
        schema.relationships.clear();
        assert_eq!(schema.cycle_groups(&ids), (vec![], ids));
        assert_eq!(schema.cycle_groups(&[]), (vec![], vec![]));
    }

    #[test]
    fn decomposition_uses_whole_schema_and_keeps_model_names_independent() {
        let mut diagram = Diagram::new();
        let ids: Vec<_> = (0..6).map(|_| diagram.add_table()).collect();
        for (index, table) in diagram.tables.iter_mut().enumerate() {
            table.name = format!("Table{index}");
        }
        diagram.link_tables(ids[1], ids[0]).unwrap();
        diagram.link_tables(ids[2], ids[1]).unwrap();
        diagram.link_tables(ids[0], ids[2]).unwrap();
        diagram.link_tables(ids[4], ids[3]).unwrap();
        let mut logical = Schema {
            tables: diagram.tables,
            relationships: diagram.relationships,
            island_names: vec![],
        };
        let mut first = ids[..3].to_vec();
        first.sort_unstable();
        let (islands, disconnected) = logical.decomposition();
        assert_eq!(islands, vec![first.clone(), ids[3..5].to_vec()]);
        assert_eq!(disconnected, vec![ids[5]]);
        let mut physical = logical.clone();
        physical.relationships.clear();
        assert_eq!(physical.decomposition(), (vec![], ids.clone()));
        logical.island_names.push(IslandName {
            tables: first.clone(),
            name: "Sales".into(),
        });
        assert_eq!(physical.island_name(&first, 0), "Island 1");
        let restored: Schema =
            serde_json::from_str(&serde_json::to_string(&logical).unwrap()).unwrap();
        assert_eq!(restored.island_name(&first, 0), "Sales");
        let mut legacy = serde_json::to_value(logical).unwrap();
        legacy.as_object_mut().unwrap().remove("island_names");
        let restored: Schema = serde_json::from_value(legacy).unwrap();
        assert!(restored.island_names.is_empty());
    }

    #[test]
    fn physical_dbms_is_saved_independently_of_the_database_source() {
        let model = ImportedModels {
            name: "Example".into(),
            logical: Schema {
                island_names: vec![],
                tables: vec![],
                relationships: vec![],
            },
            physical: Schema {
                island_names: vec![],
                tables: vec![],
                relationships: vec![],
            },
            physical_dbms: Some(Dbms::SqlServer),
            source: Some(DatabaseSource::Sqlite {
                path: "example.db".into(),
            }),
        };
        let json = serde_json::to_string(&model).unwrap();
        let restored: ImportedModels = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.physical_dbms, Some(Dbms::SqlServer));
        assert_eq!(
            restored.source.as_ref().map(DatabaseSource::dbms),
            Some(Dbms::Sqlite)
        );

        let mut legacy = serde_json::to_value(&model).unwrap();
        legacy.as_object_mut().unwrap().remove("physical_dbms");
        let restored: ImportedModels = serde_json::from_value(legacy).unwrap();
        assert_eq!(restored.physical_dbms, None);
        assert_eq!(
            restored.source.as_ref().map(DatabaseSource::dbms),
            Some(Dbms::Sqlite)
        );
    }

    #[test]
    fn database_reference_does_not_serialize_credentials() {
        let mut profile = crate::vault::Profile::default();
        profile.name = "saved connection".into();
        profile.host = "db.example.test".into();
        profile.database = "example".into();
        profile.username = "private_username".into();
        profile.password = "private_password".into();
        profile.windows_auth = false;
        let source = DatabaseSource::sql_server(&profile);
        let json = serde_json::to_string(&source).unwrap();
        assert!(!json.contains("private_username"));
        assert!(!json.contains("private_password"));
        assert!(!json.contains("\"password\""));
        assert_eq!(
            serde_json::from_str::<DatabaseSource>(&json).unwrap(),
            source
        );
    }

    #[test]
    fn older_diagrams_open_without_model_snapshots() {
        let mut json = serde_json::to_value(Diagram::new()).unwrap();
        json.as_object_mut().unwrap().remove("models");
        let diagram: Diagram = serde_json::from_value(json).unwrap();
        assert!(diagram.models.is_empty());
        diagram.validate().unwrap();
    }
}
