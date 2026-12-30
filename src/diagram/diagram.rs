use super::{Column, ConnectionStyle, DiagramView, ForeignKeyPart, Notation, Relationship, SavedRoutes, Table, DEFAULT_HEADER_COLOR, models};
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design_model: Option<usize>,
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
            design_model: None,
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
            is_lookup: false,
            is_subtype: false,
            is_join: false,
            sync_key: false,
            specified_values: false,
            lookup_rows: Vec::new(),
            identity_overrides: Default::default(),
            row_version_columns: Default::default(),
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
        if let Some(index) = self.design_model {
            let model = self.models.get(index)
                .ok_or("The logical model's physical model collection is missing.")?;
            let logical = &model.logical;
            if !logical.tables.is_empty() || !logical.relationships.is_empty()
                || !logical.views.is_empty() || !logical.procedures.is_empty()
                || !logical.functions.is_empty() || !logical.sequences.is_empty()
                || !logical.synonyms.is_empty() || !logical.catalog.is_empty()
                || !logical.island_names.is_empty() || logical.refresh_baseline.is_some()
            {
                return Err("The logical model's physical model collection cannot contain a separate logical model.".into());
            }
        }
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
            if table.sync_key {
                let keys: Vec<_> = table.columns.iter().filter(|column| column.primary_key).collect();
                if !table.is_lookup || keys.len() != 1 || keys[0].name != format!("{}_Id", table.name) {
                    return Err(format!("Lookup table '{}' has an invalid synchronized key.", table.name));
                }
            }
            if table.specified_values && !table.is_lookup {
                return Err(format!("Only lookup tables can have enabled specified values: '{}'.", table.name));
            }
            if table.lookup_rows.iter().any(|row| row.len() != table.columns.len()) {
                return Err(format!("Lookup rows in '{}' do not match its columns.", table.name));
            }
            for (&id, &identity) in &table.identity_overrides {
                let column = table.columns.iter().find(|column| column.id == id)
                    .ok_or_else(|| format!("Table '{}' has an identity setting for a missing column.", table.name))?;
                if identity && (!super::Table::identity_type_supported(&column.data_type) || column.nullable) {
                    return Err(format!("Identity column '{}.{}' must have an integer type and cannot allow NULL.", table.name, column.name));
                }
            }
            for id in &table.row_version_columns {
                let column = table.columns.iter().find(|column| column.id == *id)
                    .ok_or_else(|| format!("Table '{}' has a row version setting for a missing column.", table.name))?;
                if !native_types || !column.data_type.trim().eq_ignore_ascii_case("bigint")
                    || column.nullable || column.primary_key || column.length.is_some()
                    || table.column_is_identity(column)
                {
                    return Err(format!("Row version column '{}.{}' must be a non-nullable physical BIGINT and cannot be a primary key or identity.", table.name, column.name));
                }
            }
            if [table.is_lookup, table.is_subtype, table.is_join]
                .into_iter()
                .filter(|kind| *kind)
                .count()
                > 1
            {
                return Err(format!("Table '{}' has more than one table kind.", table.name));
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

    pub fn sync_lookup_key(&mut self, table_id: u64, table_name: &str) -> Result<(), String> {
        let table = self.tables.iter().find(|table| table.id == table_id)
            .ok_or("The table no longer exists.")?;
        if !table.is_lookup {
            return Err("Only lookup tables can synchronize their key.".into());
        }
        let mut keys = table.columns.iter().filter(|column| column.primary_key);
        let key = keys.next().ok_or("Sync key requires exactly one primary-key column.")?;
        if keys.next().is_some() {
            return Err("Sync key requires exactly one primary-key column.".into());
        }
        let key_id = key.id;
        let old_name = key.name.clone();
        let new_name = format!("{table_name}_Id");
        if old_name == new_name {
            return Ok(());
        }
        let mut renamed = HashSet::from([(table_id, key_id)]);
        for link in self.relationships.iter().filter(|link| {
            link.to_table == table_id && link.to_column == key_id
        }) {
            let source = self.tables.iter().find(|table| table.id == link.from_table)
                .and_then(|table| table.columns.iter().find(|column| column.id == link.from_column))
                .ok_or("A relationship to the synchronized key has an invalid source column.")?;
            if source.name == old_name {
                renamed.insert((link.from_table, link.from_column));
            }
        }
        for table in &self.tables {
            let affected: Vec<_> = table.columns.iter()
                .filter(|column| renamed.contains(&(table.id, column.id))).collect();
            if affected.len() > 1 || (!affected.is_empty() && table.columns.iter().any(|column| {
                !renamed.contains(&(table.id, column.id)) && column.name.to_lowercase() == new_name.to_lowercase()
            })) {
                return Err(format!("Cannot synchronize key: table '{}' already has a column named '{new_name}'.", table.qualified_name()));
            }
            if table.id != table_id && table.sync_key
                && affected.iter().any(|column| column.primary_key)
                && new_name != format!("{}_Id", table.name)
            {
                return Err(format!("Cannot rename the synchronized key of lookup table '{}'.", table.qualified_name()));
            }
        }
        for table in &mut self.tables {
            for column in &mut table.columns {
                if renamed.contains(&(table.id, column.id)) {
                    column.name.clone_from(&new_name);
                }
            }
        }
        Ok(())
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
        let keys: Vec<_> = target.columns.iter().filter(|column| column.primary_key).cloned().collect();
        if keys.is_empty() {
            return Err(format!(
                "Cannot create a foreign key: referenced table '{}' has no primary key. Add a primary-key column or choose a different table.",
                target.name
            ));
        }
        let target_name = target.name.clone();
        let mut names: Vec<_> = self.tables[source_index].columns.iter().map(|column| column.name.clone()).collect();
        let mut planned = Vec::new();
        for key in &keys {
            if keys.iter().filter(|other| other.name.eq_ignore_ascii_case(&key.name)).count() != 1 {
                return Err(format!("Table '{target_name}' has duplicate primary-key column names."));
            }
            let matching = self.tables[source_index].columns.iter()
                .find(|column| column.name.eq_ignore_ascii_case(&key.name));
            let existing = match matching {
                Some(column) if !column.primary_key => {
                    if !column.data_type.trim().eq_ignore_ascii_case(key.data_type.trim()) {
                        return Err(format!("Column '{}' has type '{}', but the referenced key has type '{}'.", column.name, column.data_type, key.data_type));
                    }
                    if column.length != key.length {
                        return Err(format!("Column '{}' has a different length from the referenced key.", column.name));
                    }
                    if self.relationships.iter().any(|link| link.from_table == from_table
                        && link.from_column == column.id && link.to_table == to_table && link.to_column == key.id)
                    {
                        return Err(format!("Column '{}' is already linked to this key.", column.name));
                    }
                    Some(column.id)
                }
                _ => None,
            };
            let mut name = if matching.is_some() { format!("{target_name}_{}", key.name) } else { key.name.clone() };
            let qualified_name = format!("{target_name}_{}", key.name);
            let mut suffix = 2;
            if existing.is_none() {
                while names.iter().any(|used| used.eq_ignore_ascii_case(&name)) {
                    name = format!("{qualified_name}_{suffix}");
                    suffix += 1;
                }
                names.push(name.clone());
            }
            planned.push((key, existing, name));
        }
        let group = if keys.len() > 1 {
            let mut suffix = self.next_id;
            loop {
                let candidate = format!("__diagram_fk_{suffix}");
                let used = self.relationships.iter().any(|link| link.from_table == from_table
                    && link.foreign_key.as_ref().is_some_and(|part| part.group == candidate))
                    || self.tables[source_index].native.as_ref()
                        .is_some_and(|metadata| metadata.foreign_keys.contains_key(&candidate));
                if !used {
                    break Some(candidate);
                }
                suffix = suffix.checked_add(1).ok_or("Foreign key group space exhausted.")?;
            }
        } else {
            None
        };
        for (ordinal, (key, existing, name)) in planned.into_iter().enumerate() {
            let from_column = if let Some(id) = existing {
                id
            } else {
                let id = self.id();
                self.tables[source_index].columns.push(Column {
                    id, name, data_type: key.data_type.clone(), length: key.length,
                    primary_key: false, nullable: false,
                });
                for row in &mut self.tables[source_index].lookup_rows {
                    row.push(None);
                }
                id
            };
            let id = self.id();
            self.relationships.push(Relationship {
                id, from_table, from_column, to_table, to_column: key.id,
                foreign_key: group.as_ref().map(|group| ForeignKeyPart {
                    group: group.clone(), ordinal, count: keys.len(),
                    from_table, from_column, to_table, to_column: key.id,
                    show_multiple_connectors: false,
                }),
            });
        }
        Ok(())
    }
}
