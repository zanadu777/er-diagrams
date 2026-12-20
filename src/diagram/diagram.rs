use super::{Column, ConnectionStyle, DiagramView, Notation, Relationship, SavedRoutes, Table, DEFAULT_HEADER_COLOR, models};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Serialize, Deserialize)]
pub struct Diagram {
    #[serde(default)]
    pub connection_style: ConnectionStyle,
    #[serde(default)]
    pub columnar_positions: std::collections::BTreeMap<u64, [f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logical_routes: Option<SavedRoutes>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columnar_routes: Option<SavedRoutes>,
    #[serde(default)]
    pub models: Vec<models::ImportedModels>,
    #[serde(default)]
    pub notation: Notation,
    #[serde(default)]
    pub view: DiagramView,
    pub next_id: u64,
    pub tables: Vec<Table>,
    pub relationships: Vec<Relationship>,
}

impl Diagram {
    pub fn new() -> Self {
        Self {
            connection_style: ConnectionStyle::default(),
            columnar_positions: Default::default(),
            logical_routes: None,
            columnar_routes: None,
            models: Vec::new(),
            notation: Notation::default(),
            view: DiagramView::default(),
            next_id: 1,
            tables: Vec::new(),
            relationships: Vec::new(),
        }
    }

    pub fn id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn add_table(&mut self) -> u64 {
        let id = self.id();
        let column_id = self.id();
        let offset = self.tables.len() as f32 * 30.0;
        self.tables.push(Table {
            native: None,
            id,
            name: format!("table_{}", self.tables.len() + 1),
            schema_name: None,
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

    pub fn validate(&self) -> Result<(), String> {
        self.validate_with_types(false)
    }

    pub fn validate_with_types(&self, native_types: bool) -> Result<(), String> {
        if self.columnar_positions.values().flatten().any(|value| !value.is_finite() || *value < 0.0) {
            return Err("Invalid columnar table position.".into());
        }
        for model in &self.models {
            model.logical.validate()?;
            let mut dbms = HashSet::new();
            let mut sources = HashSet::new();
            for physical in &model.physical_models {
                physical.schema.validate_native()?;
                if let Some(next_id) = physical.presentation.next_id {
                    let max_id = physical.schema.tables.iter()
                        .flat_map(|table| std::iter::once(table.id).chain(table.columns.iter().map(|column| column.id)))
                        .chain(physical.schema.relationships.iter().map(|link| link.id))
                        .max().unwrap_or(0);
                    if next_id <= max_id || next_id == u64::MAX {
                        return Err("Invalid physical diagram next ID.".into());
                    }
                }
                let view = physical.presentation.view;
                if !view.scale.is_finite() || !(0.001..=8.0).contains(&view.scale)
                    || view.position.iter().any(|value| !value.is_finite() || *value < 0.0) {
                    return Err("Invalid physical diagram zoom or canvas position.".into());
                }
                if let Some(kind) = physical.dbms {
                    if !dbms.insert(kind) {
                        return Err("Duplicate physical model DBMS.".into());
                    }
                }
                for actual in &physical.actuals {
                    if !sources.insert(&actual.source) {
                        return Err("Duplicate actual database source.".into());
                    }
                }
            }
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
                if native_types {
                    if column.length == Some(0) {
                        return Err(format!("{}.{}: Length must be positive.", table.name, column.name));
                    }
                } else {
                    crate::logical_types::validate_length(&column.data_type, column.length)
                        .map_err(|error| format!("{}.{}: {error}", table.name, column.name))?;
                }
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

    pub fn has_column(&self, table_id: u64, column_id: u64) -> bool {
        self.tables.iter().any(|table| {
            table.id == table_id && table.columns.iter().any(|column| column.id == column_id)
        })
    }

    pub fn set_header_color(&mut self, selected: &HashSet<u64>, color: [u8; 3]) {
        for table in &mut self.tables {
            if selected.contains(&table.id) {
                table.header_color = color;
            }
        }
    }

    pub fn link_tables(&mut self, from_table: u64, to_table: u64) -> Result<(), String> {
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
            foreign_key: None,
        });
        Ok(())
    }
}
