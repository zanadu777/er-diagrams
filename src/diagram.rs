use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[cfg(test)]
#[path = "diagram_tests.rs"]
mod tests;

#[path = "diagram_depth.rs"]
mod depth;
pub(crate) use depth::DependencyDepth;
#[path = "models.rs"]
pub(crate) mod models;

pub(crate) const DEFAULT_HEADER_COLOR: [u8; 3] = [220, 235, 246];

fn default_header_color() -> [u8; 3] {
    DEFAULT_HEADER_COLOR
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Column {
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) data_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) length: Option<u32>,
    pub(crate) primary_key: bool,
    pub(crate) nullable: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Table {
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) x: f32,
    pub(crate) y: f32,
    #[serde(default = "default_header_color")]
    pub(crate) header_color: [u8; 3],
    pub(crate) columns: Vec<Column>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Relationship {
    pub(crate) id: u64,
    pub(crate) from_table: u64,
    pub(crate) from_column: u64,
    pub(crate) to_table: u64,
    pub(crate) to_column: u64,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Diagram {
    #[serde(default)]
    pub(crate) connection_style: ConnectionStyle,
    #[serde(default)]
    pub(crate) columnar_positions: std::collections::BTreeMap<u64, [f32; 2]>,
    #[serde(default)]
    pub(crate) models: Vec<models::ImportedModels>,
    #[serde(default)]
    pub(crate) notation: Notation,
    #[serde(default)]
    pub(crate) view: DiagramView,
    pub(crate) next_id: u64,
    pub(crate) tables: Vec<Table>,
    pub(crate) relationships: Vec<Relationship>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum ConnectionStyle {
    #[default]
    Orthogonal,
    Straight,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Notation {
    Idef1x,
    #[default]
    CrowsFoot,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(crate) struct DiagramView {
    pub(crate) scale: f32,
    pub(crate) position: [f32; 2],
}

impl Default for DiagramView {
    fn default() -> Self {
        Self {
            scale: 1.0,
            position: [0.0, 0.0],
        }
    }
}

impl Diagram {
    pub(crate) fn new() -> Self {
        Self {
            connection_style: ConnectionStyle::default(),
            columnar_positions: Default::default(),
            models: Vec::new(),
            notation: Notation::default(),
            view: DiagramView::default(),
            next_id: 1,
            tables: Vec::new(),
            relationships: Vec::new(),
        }
    }

    pub(crate) fn id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub(crate) fn add_table(&mut self) -> u64 {
        let id = self.id();
        let column_id = self.id();
        let offset = self.tables.len() as f32 * 30.0;
        self.tables.push(Table {
            id,
            name: format!("table_{}", self.tables.len() + 1),
            x: (80.0 + offset) % 700.0,
            y: (80.0 + offset) % 500.0,
            header_color: DEFAULT_HEADER_COLOR,
            columns: vec![Column {
                id: column_id,
                name: "id".into(),
                data_type: "INTEGER".into(),
                length: None,
                primary_key: true,
                nullable: false,
            }],
        });
        id
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.columnar_positions.values().flatten().any(|value| !value.is_finite() || *value < 0.0) {
            return Err("Invalid columnar table position.".into());
        }
        for model in &self.models {
            model.logical.validate()?;
            model.physical.validate()?;
        }
        if !self.view.scale.is_finite()
            || !(0.001..=8.0).contains(&self.view.scale)
            || self
                .view
                .position
                .iter()
                .any(|value| !value.is_finite() || *value < 0.0)
        {
            return Err("Invalid diagram zoom or canvas position.".into());
        }
        let mut ids = HashSet::new();
        for table in &self.tables {
            if !ids.insert(table.id) || !table.x.is_finite() || !table.y.is_finite() {
                return Err("Invalid table ID or position.".into());
            }
            for column in &table.columns {
                crate::logical_types::validate_length(&column.data_type, column.length)
                    .map_err(|error| format!("{}.{}: {error}", table.name, column.name))?;
                if !ids.insert(column.id) {
                    return Err("Duplicate ID in diagram.".into());
                }
            }
        }
        for relationship in &self.relationships {
            if !ids.insert(relationship.id)
                || !self.has_column(relationship.from_table, relationship.from_column)
                || !self.has_column(relationship.to_table, relationship.to_column)
            {
                return Err("Invalid relationship or duplicate ID in diagram.".into());
            }
        }
        if ids.iter().any(|&id| id >= self.next_id) || self.next_id == u64::MAX {
            return Err("Invalid next ID in diagram.".into());
        }
        Ok(())
    }

    pub(crate) fn has_column(&self, table_id: u64, column_id: u64) -> bool {
        self.tables.iter().any(|table| {
            table.id == table_id && table.columns.iter().any(|column| column.id == column_id)
        })
    }

    pub(crate) fn set_header_color(&mut self, selected: &HashSet<u64>, color: [u8; 3]) {
        for table in &mut self.tables {
            if selected.contains(&table.id) {
                table.header_color = color;
            }
        }
    }

    pub(crate) fn link_tables(&mut self, from_table: u64, to_table: u64) -> Result<(), String> {
        let source_index = self
            .tables
            .iter()
            .position(|table| table.id == from_table)
            .ok_or("The referencing table no longer exists.")?;
        let target = self
            .tables
            .iter()
            .find(|table| table.id == to_table)
            .ok_or("The referenced table no longer exists.")?;
        let mut keys = target.columns.iter().filter(|column| column.primary_key);
        let key = keys.next().ok_or_else(|| {
            format!(
                "Table '{}' has no primary key. Add one before linking.",
                target.name
            )
        })?;
        if keys.next().is_some() {
            return Err(format!(
                "Table '{}' has multiple primary-key columns. The link tool requires a single-column primary key.",
                target.name
            ));
        }
        let target_column = key.id;
        let data_type = key.data_type.clone();
        let length = key.length;
        let key_name = key.name.clone();
        let qualified_name = format!("{}_{}", target.name, key.name);
        let matching_column = self.tables[source_index]
            .columns
            .iter()
            .find(|column| column.name.eq_ignore_ascii_case(&key_name));
        let existing_id = match matching_column {
            Some(column) if !column.primary_key => {
                if !column
                    .data_type
                    .trim()
                    .eq_ignore_ascii_case(data_type.trim())
                {
                    return Err(format!(
                        "Column '{}' has type '{}', but the referenced key has type '{}'.",
                        column.name, column.data_type, data_type
                    ));
                }
                if column.length != length {
                    return Err(format!(
                        "Column '{}' has a different length from the referenced key.",
                        column.name
                    ));
                }
                if self.relationships.iter().any(|relationship| {
                    relationship.from_table == from_table
                        && relationship.from_column == column.id
                        && relationship.to_table == to_table
                        && relationship.to_column == target_column
                }) {
                    return Err(format!(
                        "Column '{}' is already linked to this key.",
                        column.name
                    ));
                }
                Some(column.id)
            }
            _ => None,
        };
        let column_id = if let Some(id) = existing_id {
            id
        } else {
            let mut name = if matching_column.is_some() {
                qualified_name.clone()
            } else {
                key_name
            };
            let mut suffix = 2;
            while self.tables[source_index]
                .columns
                .iter()
                .any(|column| column.name.eq_ignore_ascii_case(&name))
            {
                name = format!("{qualified_name}_{suffix}");
                suffix += 1;
            }
            let id = self.id();
            self.tables[source_index].columns.push(Column {
                id,
                name,
                data_type,
                length,
                primary_key: false,
                nullable: false,
            });
            id
        };
        let relationship_id = self.id();
        self.relationships.push(Relationship {
            id: relationship_id,
            from_table,
            from_column: column_id,
            to_table,
            to_column: target_column,
        });
        Ok(())
    }
}
