use super::ForeignKeyPart;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Relationship {
    pub id: u64,
    pub from_table: u64,
    pub from_column: u64,
    pub to_table: u64,
    pub to_column: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreign_key: Option<ForeignKeyPart>,
}

pub fn composite_relationship_groups<'a>(
    tables: &[super::Table],
    relationships: &'a [Relationship],
) -> Vec<Vec<&'a Relationship>> {
    let mut groups: HashMap<(u64, &str), Vec<&Relationship>> = HashMap::new();
    for link in relationships {
        if let Some(part) = &link.foreign_key {
            groups.entry((link.from_table, &part.group)).or_default().push(link);
        }
    }
    groups.into_values().filter_map(|mut links| {
        let first = links[0].foreign_key.as_ref()?;
        let count = first.count;
        if count <= 1 || links.len() != count {
            return None;
        }
        let child = tables.iter().find(|table| table.id == links[0].from_table)?;
        let parent = tables.iter().find(|table| table.id == links[0].to_table)?;
        let mut ordinals = HashSet::new();
        let mut sources = HashSet::new();
        let mut targets = HashSet::new();
        if !links.iter().all(|link| {
            let Some(part) = &link.foreign_key else { return false };
            part.count == count && part.ordinal < count && ordinals.insert(part.ordinal)
                && link.to_table == parent.id
                && (part.from_table, part.from_column, part.to_table, part.to_column)
                    == (link.from_table, link.from_column, link.to_table, link.to_column)
                && sources.insert(link.from_column) && targets.insert(link.to_column)
                && child.columns.iter().any(|column| column.id == link.from_column)
                && parent.columns.iter().any(|column| column.id == link.to_column)
        }) {
            return None;
        }
        links.sort_by_key(|link| link.foreign_key.as_ref().unwrap().ordinal);
        Some(links)
    }).collect()
}
