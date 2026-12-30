use super::*;
use crate::dbms::Dialect;
use crate::physical_generation::{LogicalKind, MappingParts, TypeMappings};

pub(super) fn logical_table<'a>(
    table: &Table, logical_tables: &'a [Table], sources: &std::collections::BTreeMap<u64, u64>,
) -> Option<&'a Table> {
    let id = sources.get(&table.id).copied().unwrap_or(table.id);
    logical_tables.iter().find(|logical| logical.id == id && logical.identity() == table.identity())
}

pub(super) struct ColumnUpdate {
    pub(super) existing: Option<u64>,
    pub(super) column: crate::diagram::Column,
    pub(super) row_version: bool,
}

fn plan(
    physical: &Table,
    logical: &Table,
    dialect: &dyn Dialect,
    mappings: &TypeMappings,
) -> Result<Vec<ColumnUpdate>, String> {
    let schema = crate::diagram::models::Schema {
        tables: vec![logical.clone()], relationships: Vec::new(), island_names: Vec::new(),
        views: Vec::new(), sequences: Vec::new(), procedures: Vec::new(),
        functions: Vec::new(), synonyms: Vec::new(), catalog: Default::default(),
        refresh_baseline: None,
    };
    let generated = crate::physical_generation::generate_with_mapping_sizes(&schema, dialect, mappings, true)?;
    let generated = &generated.tables[0];
    let mut used = HashSet::new();
    let mut updates = Vec::new();
    for (logical_column, mapped) in logical.columns.iter().zip(&generated.columns) {
        // Independently edited models can allocate the same ID to different objects.
        let current = physical.columns.iter().find(|column|
            column.id == logical_column.id && column.name == logical_column.name)
            .or_else(|| physical.columns.iter().find(|column|
                column.name == logical_column.name && !used.contains(&column.id)));
        let mut column = mapped.clone();
        if let Some(current) = current {
            used.insert(current.id);
            column.id = current.id;
            let logical_name = logical_column.data_type.trim();
            let kind = if crate::physical_generation::parse_decimal(logical_name).is_some() {
                Some(LogicalKind::Decimal)
            } else {
                LogicalKind::ALL.into_iter().find(|kind| kind.name().eq_ignore_ascii_case(logical_name))
            };
            let parts = kind.map(|kind| MappingParts::from_declaration_for_dialect(kind, &current.data_type, dialect));
            let base = parts.as_ref().map_or(current.data_type.as_str(), |parts| parts.native.as_str());
            let compatible = dialect.native_type_choices().iter().any(|(name, categories)|
                name.eq_ignore_ascii_case(base.trim())
                    && super::table_details::native_types::compatible(Some(logical_name), categories));
            if compatible || current.data_type.eq_ignore_ascii_case(&mapped.data_type) {
                column.data_type.clone_from(&current.data_type);
                column.length = current.length;
                if let (Some(kind), Some(parts)) = (kind, parts)
                    && current.length.is_none() && parts.size.is_empty()
                    && parts.precision.is_empty() && parts.scale.is_empty()
                    && parts.native == current.data_type.trim()
                    && (!matches!(kind, LogicalKind::Text | LogicalKind::Binary) || logical_column.length.is_some())
                {
                    let defaults = MappingParts::from_declaration_for_dialect(kind, &mapped.data_type, dialect);
                    let upper = parts.native.to_ascii_uppercase();
                    let mut filled = parts;
                    if !defaults.size.is_empty() && dialect.mapped_length_limit(kind, &upper).is_some() {
                        filled.size = defaults.size;
                    } else if !defaults.precision.is_empty()
                        && (dialect.supports_mapped_decimal(&upper) || dialect.mapped_precision(&upper).is_some())
                    {
                        filled.precision = defaults.precision;
                        filled.scale = defaults.scale;
                    }
                    let declaration = filled.declaration_for_dialect(dialect)?;
                    if declaration != current.data_type.trim() {
                        let mut check = column.clone();
                        check.data_type = declaration.clone();
                        dialect.type_declaration(&check).map_err(|error|
                            format!("Could not fill parameters for '{}.{}': {error}", physical.name, current.name))?;
                        column.data_type = declaration;
                    }
                }
            }
        }
        updates.push(ColumnUpdate {
            existing: current.map(|column| column.id),
            column,
            row_version: generated.row_version_columns.contains(&mapped.id),
        });
    }
    Ok(updates)
}

fn selected_column_plan(
    physical: &Table,
    logical: &Table,
    selected: &HashSet<u64>,
    dialect: &dyn Dialect,
    mappings: &TypeMappings,
) -> Result<Vec<ColumnUpdate>, String> {
    let mut physical = physical.clone();
    physical.columns.retain(|column| selected.contains(&column.id));
    let mut logical = logical.clone();
    logical.columns.retain(|logical_column| physical.columns.iter().any(|column|
        column.name == logical_column.name));
    if physical.columns.iter().any(|column| logical.columns.iter().filter(|item| item.name == column.name).count() > 1)
        || logical.columns.iter().any(|column| physical.columns.iter().filter(|item| item.name == column.name).count() > 1)
    {
        return Err("Selected columns have ambiguous logical names.".into());
    }
    plan(&physical, &logical, dialect, mappings)
}

fn corresponding_column_count(physical: &Table, logical: &Table, selected: &HashSet<u64>) -> usize {
    physical.columns.iter().filter(|column| selected.contains(&column.id)
        && logical.columns.iter().any(|item| item.name == column.name)).count()
}

pub(super) fn allocate_id(diagram: &mut Diagram, preferred: u64) -> Result<u64, String> {
    let occupied = |id| diagram.tables.iter().any(|table|
        table.id == id || table.columns.iter().any(|column| column.id == id))
        || diagram.relationships.iter().any(|link| link.id == id);
    let id = if !occupied(preferred) { preferred } else { diagram.next_id };
    if occupied(id) {
        return Err("Model ID allocation is inconsistent.".into());
    }
    let next = id.checked_add(1).filter(|id| *id < u64::MAX).ok_or("Model ID space exhausted.")?;
    diagram.next_id = diagram.next_id.max(next);
    Ok(id)
}

pub(super) fn relationship_endpoints(link: &crate::diagram::Relationship) -> (u64, u64, u64, u64) {
    (link.from_table, link.from_column, link.to_table, link.to_column)
}

pub(super) fn merge_relationships(
    diagram: &mut Diagram, tables: &[Table], relationships: &[crate::diagram::Relationship],
    table_ids: &HashMap<u64, u64>, column_ids: &HashMap<(u64, u64), u64>,
    source_label: &str, target_label: &str,
) -> Result<(), String> {
    let groups = crate::diagram::composite_relationship_groups(tables, relationships);
    for source in relationships {
        if let Some(part) = &source.foreign_key {
            let valid = if part.count > 1 {
                groups.iter().any(|group| group.iter().any(|link| link.id == source.id))
            } else {
                part.count == 1 && part.ordinal == 0
                    && (part.from_table, part.from_column, part.to_table, part.to_column) == relationship_endpoints(source)
            };
            if !valid {
                return Err(format!("{source_label} relationship {} has an invalid foreign key group.", source.id));
            }
        }
        let mut link = source.clone();
        link.from_table = *table_ids.get(&source.from_table)
            .ok_or_else(|| format!("{source_label} relationship has a missing source table."))?;
        link.to_table = *table_ids.get(&source.to_table)
            .ok_or_else(|| format!("{source_label} relationship has a missing target table."))?;
        link.from_column = *column_ids.get(&(source.from_table, source.from_column))
            .ok_or_else(|| format!("{source_label} relationship has a missing source column."))?;
        link.to_column = *column_ids.get(&(source.to_table, source.to_column))
            .ok_or_else(|| format!("{source_label} relationship has a missing target column."))?;
        let endpoints = relationship_endpoints(&link);
        if let Some(part) = &mut link.foreign_key {
            (part.from_table, part.from_column, part.to_table, part.to_column) = endpoints;
        }
        if diagram.relationships.iter().any(|existing| relationship_endpoints(existing) == endpoints
            && existing.foreign_key.as_ref().map(|part| (&part.group, part.ordinal, part.count))
                == link.foreign_key.as_ref().map(|part| (&part.group, part.ordinal, part.count)))
        {
            continue;
        }
        if let Some(part) = &link.foreign_key {
            if diagram.relationships.iter().any(|existing| existing.from_table == link.from_table
                && existing.foreign_key.as_ref().is_some_and(|other| other.group == part.group
                    && (other.count != part.count || other.ordinal >= other.count
                        || other.ordinal == part.ordinal || existing.to_table != link.to_table
                        || (other.from_table, other.from_column, other.to_table, other.to_column)
                            != relationship_endpoints(existing))))
            {
                return Err(format!("Foreign key group '{}' conflicts with an existing {target_label} relationship.", part.group));
            }
        }
        link.id = allocate_id(diagram, source.id)?;
        diagram.relationships.push(link);
    }
    Ok(())
}

impl Editor {
    fn model_update_plan(
        root: &Diagram, registry: &crate::dbms::Registry,
        preset: &crate::storage::TypeMappingPreset, profiles: &crate::storage::TypeMappingProfiles,
        model_index: usize, physical_index: usize,
    ) -> Result<crate::diagram::models::PhysicalModel, String> {
        let model = root.models.get(model_index).ok_or("The model no longer exists.")?;
        let mut physical = model.physical_models.get(physical_index)
            .ok_or("The physical model no longer exists.")?.clone();
        let dbms = physical.dbms.ok_or("Choose a DBMS before updating this physical model.")?;
        let dialect = registry.get(dbms);
        let mappings = preset.mappings(profiles)?;
        let (logical_tables, logical_relationships) = if root.design_model == Some(model_index) {
            (&root.tables, &root.relationships)
        } else {
            (&model.logical.tables, &model.logical.relationships)
        };
        let mut diagram = Diagram::new();
        diagram.tables = physical.schema.tables.clone();
        diagram.relationships = physical.schema.relationships.clone();
        let max_id = diagram.tables.iter().flat_map(|table|
            std::iter::once(table.id).chain(table.columns.iter().map(|column| column.id)))
            .chain(diagram.relationships.iter().map(|link| link.id)).max().unwrap_or(0);
        diagram.next_id = max_id.checked_add(1).ok_or("Model ID space exhausted.")?
            .max(physical.presentation.next_id.unwrap_or(1));
        let mut table_ids = HashMap::new();
        let mut column_ids = HashMap::new();
        for source in logical_tables {
            let existing = diagram.tables.iter().find(|table|
                logical_table(table, logical_tables, &physical.presentation.logical_table_sources)
                    .is_some_and(|item| item.id == source.id)).map(|table| table.id);
            let physical_id = if let Some(id) = existing {
                let table = diagram.tables.iter().find(|table| table.id == id).unwrap();
                let updates = plan(table, source, dialect, &mappings)
                    .map_err(|error| format!("Table '{}': {error}", source.name))?;
                if !Self::updates_match(table, &updates) {
                    Self::apply_logical_table_updates(&mut diagram, id, updates)
                        .map_err(|error| format!("Table '{}': {error}", source.name))?;
                }
                id
            } else {
                if diagram.tables.iter().any(|table| table.identity() == source.identity()) {
                    return Err(format!("Table '{}': an unrelated physical table has the same name.", source.name));
                }
                let schema = crate::diagram::models::Schema {
                    tables: vec![source.clone()], relationships: Vec::new(), island_names: Vec::new(),
                    views: Vec::new(), sequences: Vec::new(), procedures: Vec::new(), functions: Vec::new(),
                    synonyms: Vec::new(), catalog: Default::default(), refresh_baseline: None,
                };
                let mut generated = crate::physical_generation::generate_with_mapping_sizes(
                    &schema, dialect, &mappings, true)?.tables.remove(0);
                let id = allocate_id(&mut diagram, source.id)?;
                generated.id = id;
                let columns = std::mem::take(&mut generated.columns);
                let row_versions = std::mem::take(&mut generated.row_version_columns);
                let identity_overrides = std::mem::take(&mut generated.identity_overrides);
                diagram.tables.push(generated);
                let mut remapped = HashMap::new();
                for mut column in columns {
                    let old_id = column.id;
                    column.id = allocate_id(&mut diagram, old_id)?;
                    remapped.insert(old_id, column.id);
                    let table = diagram.tables.last_mut().unwrap();
                    if row_versions.contains(&old_id) {
                        table.row_version_columns.insert(column.id);
                    }
                    if let Some(value) = identity_overrides.get(&old_id) {
                        table.identity_overrides.insert(column.id, *value);
                    }
                    table.columns.push(column);
                }
                if let Some(native) = &mut diagram.tables.last_mut().unwrap().native {
                    for column in &mut native.original_columns {
                        column.id = *remapped.get(&column.id).ok_or("Logical native column metadata is incomplete.")?;
                    }
                }
                if id != source.id {
                    physical.presentation.logical_table_sources.insert(id, source.id);
                }
                id
            };
            table_ids.insert(source.id, physical_id);
            let table = diagram.tables.iter().find(|table| table.id == physical_id).unwrap();
            for column in &source.columns {
                let target = table.columns.iter().find(|item| item.name == column.name)
                    .ok_or_else(|| format!("Table '{}': logical column '{}' is missing after update.", source.name, column.name))?;
                column_ids.insert((source.id, column.id), target.id);
            }
        }
        merge_relationships(&mut diagram, logical_tables, logical_relationships,
            &table_ids, &column_ids, "Logical", "physical")?;
        if physical.schema.tables != diagram.tables || physical.schema.relationships != diagram.relationships {
            physical.schema.tables = diagram.tables;
            physical.schema.relationships = diagram.relationships;
            physical.presentation.next_id = Some(diagram.next_id);
        }
        Ok(physical)
    }

    pub(super) fn model_update_label(
        root: &Diagram, registry: &crate::dbms::Registry,
        preset: &crate::storage::TypeMappingPreset, profiles: &crate::storage::TypeMappingProfiles,
        model: usize, physical: usize,
    ) -> (&'static str, bool) {
        match Self::model_update_plan(root, registry, preset, profiles, model, physical) {
            Ok(updated) if root.models[model].physical_models[physical] == updated =>
                ("Update from logical model (match)", false),
            _ => ("Update from logical model", true),
        }
    }

    #[cfg(feature = "test-support")]
    pub fn physical_model_update_label(&self, model: usize, physical: usize) -> (&'static str, bool) {
        Self::model_update_label(&self.diagram, &self.registry, &self.physical_model_mapping_preset,
            &self.type_mapping_profiles, model, physical)
    }

    pub fn update_physical_model_from_logical(&mut self, model: usize, physical: usize) -> Result<(), String> {
        let updated = Self::model_update_plan(&self.diagram, &self.registry, &self.physical_model_mapping_preset,
            &self.type_mapping_profiles, model, physical)?;
        if self.diagram.models[model].physical_models[physical] == updated {
            return Ok(());
        }
        self.diagram.models[model].physical_models[physical] = updated;
        if self.physical_editors.contains_key(&(model, physical)) {
            self.ensure_physical(model, physical);
        }
        if self.physical_columnar_editors.contains_key(&(model, physical)) {
            self.ensure_physical_columnar(model, physical);
        }
        self.capture_toolbar_edit();
        Ok(())
    }

    fn logical_update_plan(&self, table: &Table) -> Option<Result<Vec<ColumnUpdate>, String>> {
        let logical = logical_table(table, &self.physical_logical_tables, &self.physical_logical_table_sources)?;
        Some((|| {
            let dbms = self.physical_dbms.ok_or("The physical model has no database system.")?;
            let mappings = self.physical_model_mapping_preset.mappings(&self.type_mapping_profiles)?;
            plan(table, logical, self.registry.get(dbms), &mappings)
        })())
    }

    #[cfg(feature = "test-support")]
    pub fn logical_table_update_label(&self, table: &Table) -> (&'static str, bool) {
        Self::label(table, self.logical_update_plan(table))
    }

    fn label(table: &Table, plan: Option<Result<Vec<ColumnUpdate>, String>>) -> (&'static str, bool) {
        match plan {
            None => ("Update from logical (non)", false),
            Some(Ok(updates)) if Self::updates_match(table, &updates) =>
                ("Update from logical (match)", false),
            _ => ("Update from logical", true),
        }
    }

    pub(super) fn updates_match(table: &Table, updates: &[ColumnUpdate]) -> bool {
        updates.len() == table.columns.len()
            && Self::selected_updates_match(table, updates)
    }

    pub(super) fn selected_updates_match(table: &Table, updates: &[ColumnUpdate]) -> bool {
        updates.iter().all(|update| update.existing.is_some_and(|id|
                table.columns.iter().any(|column| column.id == id && *column == update.column)
                    && table.row_version_columns.contains(&id) == update.row_version))
    }

    pub(super) fn menu_label(
        table: &Table, logical_tables: &[Table], dbms: Option<crate::diagram::models::Dbms>,
        registry: &crate::dbms::Registry, preset: &crate::storage::TypeMappingPreset,
        profiles: &crate::storage::TypeMappingProfiles, sources: &std::collections::BTreeMap<u64, u64>,
    ) -> (&'static str, bool) {
        let logical = logical_table(table, logical_tables, sources);
        Self::label(table, logical.map(|logical| {
            let dbms = dbms.ok_or("The physical model has no database system.")?;
            let mappings = preset.mappings(profiles)?;
            plan(table, logical, registry.get(dbms), &mappings)
        }))
    }

    pub(super) fn column_menu_label(
        table: &Table, selected: &HashSet<u64>, logical_tables: &[Table],
        dbms: Option<crate::diagram::models::Dbms>, registry: &crate::dbms::Registry,
        preset: &crate::storage::TypeMappingPreset, profiles: &crate::storage::TypeMappingProfiles,
        sources: &std::collections::BTreeMap<u64, u64>,
    ) -> (String, bool) {
        let Some(logical) = logical_table(table, logical_tables, sources) else {
            return ("Update from logical (non)".into(), false);
        };
        let corresponding = corresponding_column_count(table, logical, selected);
        if corresponding == 0 {
            return ("Update from logical (non)".into(), false);
        }
        let skipped = selected.len() - corresponding;
        let updates = (|| {
            let dbms = dbms.ok_or("The physical model has no database system.")?;
            let mappings = preset.mappings(profiles)?;
            selected_column_plan(table, logical, selected, registry.get(dbms), &mappings)
        })();
        let matches = updates.as_ref().is_ok_and(|updates| Self::selected_updates_match(table, updates));
        let label = match (matches, skipped) {
            (true, 0) => "Update from logical (match)".into(),
            (true, count) => format!("Update from logical (match; {count} skipped)"),
            (false, 0) => "Update from logical".into(),
            (false, count) => format!("Update from logical ({count} skipped)"),
        };
        (label, !matches)
    }

    #[cfg(feature = "test-support")]
    pub fn update_table_from_logical(&mut self, table_id: u64) -> Result<(), String> {
        self.update_tables_from_logical(&HashSet::from([table_id]))
    }

    pub fn update_tables_from_logical(&mut self, table_ids: &HashSet<u64>) -> Result<(), String> {
        let mut diagram = self.diagram.clone();
        let mut found = 0;
        let mut corresponding = 0;
        for table in self.diagram.tables.iter().filter(|table| table_ids.contains(&table.id)) {
            found += 1;
            let Some(plan) = self.logical_update_plan(table) else { continue };
            corresponding += 1;
            let updates = plan.map_err(|error| format!("Table '{}': {error}", table.name))?;
            if !Self::updates_match(table, &updates) {
                Self::apply_logical_table_updates(&mut diagram, table.id, updates)
                    .map_err(|error| format!("Table '{}': {error}", table.name))?;
            }
        }
        if found != table_ids.len() || found == 0 {
            return Err("A physical table no longer exists.".into());
        }
        if corresponding == 0 {
            return Err("There is no corresponding logical table.".into());
        }
        self.diagram = diagram;
        self.selected_columns.retain(|(table, column)| self.diagram.has_column(*table, *column));
        if self.selected_column.is_some_and(|(table, column)| !self.diagram.has_column(table, column)) {
            self.selected_column = self.selected_columns.iter().next().copied();
        }
        if self.column_selection_anchor.is_some_and(|(table, column)| !self.diagram.has_column(table, column)) {
            self.column_selection_anchor = self.selected_column;
        }
        if self.selected_relationship.is_some_and(|id| !self.diagram.relationships.iter().any(|link| link.id == id)) {
            self.selected_relationship = None;
        }
        self.capture_toolbar_edit();
        Ok(())
    }

    pub fn update_columns_from_logical(&mut self, selected: &HashSet<(u64, u64)>) -> Result<(), String> {
        let dbms = self.physical_dbms.ok_or("The physical model has no database system.")?;
        let mappings = self.physical_model_mapping_preset.mappings(&self.type_mapping_profiles)?;
        let dialect = self.registry.get(dbms);
        let mut diagram = self.diagram.clone();
        let mut found = 0;
        let mut corresponding = 0;
        for table in &self.diagram.tables {
            let columns: HashSet<_> = selected.iter().filter_map(|(id, column)|
                (*id == table.id && table.columns.iter().any(|item| item.id == *column)).then_some(*column)).collect();
            if columns.is_empty() { continue; }
            found += columns.len();
            let Some(logical) = logical_table(table, &self.physical_logical_tables,
                &self.physical_logical_table_sources) else { continue };
            let count = corresponding_column_count(table, logical, &columns);
            corresponding += count;
            if count == 0 { continue; }
            let updates = selected_column_plan(table, logical, &columns, dialect, &mappings)
                .map_err(|error| format!("Table '{}': {error}", table.name))?;
            if updates.iter().any(|update| update.existing.is_none()) {
                return Err(format!("Table '{}': a selected column no longer corresponds to the logical model.", table.name));
            }
            if !Self::selected_updates_match(table, &updates) {
                Self::apply_column_updates(&mut diagram, table.id, updates)
                    .map_err(|error| format!("Table '{}': {error}", table.name))?;
                if let crate::dbms::RowVersion::Native { data_type, max_per_table: Some(limit) } = dialect.row_version() {
                    let count = |table: &Table| table.columns.iter()
                        .filter(|column| column.data_type.trim().eq_ignore_ascii_case(data_type)).count();
                    let updated = diagram.tables.iter().find(|item| item.id == table.id)
                        .ok_or("The physical table no longer exists.")?;
                    if count(updated) > limit && count(updated) > count(table) {
                        return Err(format!("Table '{}': {} permits at most {limit} ROWVERSION column(s).",
                            table.name, dialect.label()));
                    }
                }
            }
        }
        if found != selected.len() || found == 0 {
            return Err("A physical column no longer exists.".into());
        }
        if corresponding == 0 {
            return Err("There is no corresponding logical column.".into());
        }
        self.diagram = diagram;
        self.capture_toolbar_edit();
        Ok(())
    }

    pub(super) fn apply_logical_table_updates(
        diagram: &mut Diagram, table_id: u64, updates: Vec<ColumnUpdate>,
    ) -> Result<(), String> {
        let table = diagram.tables.iter().find(|table| table.id == table_id)
            .ok_or("The physical table no longer exists.")?;
        let retained: HashSet<_> = updates.iter().filter_map(|update| update.existing).collect();
        let removed: Vec<_> = table.columns.iter().filter(|column| !retained.contains(&column.id))
            .map(|column| column.id).collect();
        if updates.iter().any(|update| update.existing.is_none())
            && table.lookup_rows.iter().any(|row| row.len() != table.columns.len())
        {
            return Err("Lookup rows do not match the table's columns.".into());
        }
        if table.native.as_ref().is_some_and(|native|
            native.original_columns.iter().any(|column| removed.contains(&column.id)))
        {
            return Err("Cannot remove imported columns with native metadata automatically; remove them in the physical model first.".into());
        }
        for id in removed {
            table_details::TableEdit::RemoveColumn(id).apply(diagram, table_id, "TEXT")?;
        }
        Self::apply_column_updates(diagram, table_id, updates)
    }

    pub(super) fn apply_column_updates(
        diagram: &mut Diagram, table_id: u64, updates: Vec<ColumnUpdate>,
    ) -> Result<(), String> {
        for mut update in updates {
            if let Some(id) = update.existing {
                let table = diagram.tables.iter_mut().find(|table| table.id == table_id).unwrap();
                if !update.row_version {
                    table.row_version_columns.remove(&id);
                }
                table_details::TableEdit::UpdateColumn(update.column).apply(diagram, table_id, "TEXT")?;
                let table = diagram.tables.iter_mut().find(|table| table.id == table_id).unwrap();
                if update.row_version {
                    table.row_version_columns.insert(id);
                }
            } else {
                let id = update.column.id;
                let occupied = diagram.tables.iter().any(|table| table.id == id || table.columns.iter().any(|column| column.id == id))
                    || diagram.relationships.iter().any(|link| link.id == id);
                let id = if occupied {
                    if diagram.next_id >= u64::MAX - 1 {
                        return Err("Model ID space exhausted.".into());
                    }
                    diagram.id()
                } else {
                    let next_id = id.checked_add(1).filter(|id| *id < u64::MAX)
                        .ok_or("Model ID space exhausted.")?;
                    diagram.next_id = diagram.next_id.max(next_id);
                    id
                };
                update.column.id = id;
                let table = diagram.tables.iter_mut().find(|table| table.id == table_id).unwrap();
                table.columns.push(update.column);
                for row in &mut table.lookup_rows {
                    row.push(None);
                }
                if update.row_version {
                    table.row_version_columns.insert(id);
                }
            }
        }
        Ok(())
    }
}
