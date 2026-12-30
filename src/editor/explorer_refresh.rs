use super::*;

impl Editor {
    pub fn request_model_refresh(
        &mut self,
        model: usize,
        source: DatabaseSource,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        if self.diagram.design_model == Some(model) {
            return Err("Refreshing the logical model from an actual database is not supported. Refresh the actual database instead.".into());
        }
        if self.explorer.worker.is_some() || self.explorer.model_refresh_result.is_some() {
            return Err("A database refresh is already pending.".into());
        }
        self.refresh_explorer(model, source.clone(), ctx)?;
        self.explorer.model_refresh_requested = Some((model, source));
        Ok(())
    }

    pub fn receive_model_refresh(
        &mut self,
        key: RefreshKey,
        logical: Schema,
        physical: Schema,
    ) -> Result<(), String> {
        self.receive_model_refresh_with_properties(key, logical, physical, None)
    }

    pub fn receive_model_refresh_with_properties(
        &mut self,
        key: RefreshKey,
        logical: Schema,
        physical: Schema,
        properties: Option<crate::dbms::DatabaseCreationOptions>,
    ) -> Result<(), String> {
        if self.diagram.design_model == Some(key.0) {
            return Err("Refreshing the logical model from an actual database is not supported. Refresh the actual database instead.".into());
        }
        let indices = self.refresh_physical_indices(&key)?;
        for &index in &indices {
            self.sync_physical(key.0, index, false);
        }
        let model = &self.diagram.models[key.0];
        let edited = model.logical.edited_since_database(&logical)
            || indices.iter().any(|index| {
                model.physical_models[*index]
                    .schema
                    .edited_since_database(&physical)
            });
        if edited {
            self.explorer.model_refresh_result = Some((key, logical, physical, properties));
        } else {
            self.apply_model_refresh_with_properties(key, logical, physical, properties)?;
        }
        Ok(())
    }

    pub fn refresh_physical_indices(&self, key: &RefreshKey) -> Result<Vec<usize>, String> {
        let model = self
            .diagram
            .models
            .get(key.0)
            .ok_or("The model no longer exists.")?;
        let indices = model
            .physical_models
            .iter()
            .enumerate()
            .filter(|(_, physical)| physical.actuals.iter().any(|actual| actual.source == key.1))
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        if indices.is_empty() {
            return Err("The database is no longer attached.".into());
        }
        if indices
            .iter()
            .any(|index| model.physical_models[*index].dbms != Some(key.1.dbms()))
        {
            return Err("The database DBMS does not match the attached physical model.".into());
        }
        Ok(indices)
    }

    pub fn apply_model_refresh(
        &mut self,
        key: RefreshKey,
        logical: Schema,
        physical: Schema,
    ) -> Result<(), String> {
        self.apply_model_refresh_with_properties(key, logical, physical, None)
    }

    pub fn apply_model_refresh_with_properties(
        &mut self,
        key: RefreshKey,
        logical: Schema,
        physical: Schema,
        properties: Option<crate::dbms::DatabaseCreationOptions>,
    ) -> Result<(), String> {
        if self.diagram.design_model == Some(key.0) {
            return Err("Refreshing the logical model from an actual database is not supported. Refresh the actual database instead.".into());
        }
        let indices = self.refresh_physical_indices(&key)?;
        let model = &self.diagram.models[key.0];
        let logical = retain_model_identity(logical, &model.logical)?;
        let physicals = indices
            .iter()
            .map(|index| {
                retain_model_identity(physical.clone(), &model.physical_models[*index].schema)
                    .map(|schema| (*index, schema))
            })
            .collect::<Result<Vec<_>, String>>()?;
        self.diagram.models[key.0].logical = logical;
        for (index, schema) in physicals {
            let physical = &mut self.diagram.models[key.0].physical_models[index];
            physical.schema = schema;
            physical.presentation.logical_table_sources.retain(|id, _|
                physical.schema.tables.iter().any(|table| table.id == *id));
            if let Some(properties) = &properties {
                physical.database_properties = Some(properties.clone());
            }
            physical.presentation.routes = None;
            physical.presentation.next_id = None;
            if self.physical_editors.remove(&(key.0, index)).is_some() {
                self.ensure_physical(key.0, index);
            }
            if self
                .physical_columnar_editors
                .remove(&(key.0, index))
                .is_some()
            {
                self.ensure_physical_columnar(key.0, index);
            }
        }
        self.clear_explorer_selection();
        self.capture_toolbar_edit();
        Ok(())
    }

    pub fn show_model_refresh_confirmation(&mut self, ctx: &egui::Context) {
        if self.explorer.model_refresh_result.is_none() {
            return;
        }
        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new("Refresh edited models?")
            .id(egui::Id::unique("refresh_edited_models"))
            .open(&mut open).collapsible(false).resizable(false)
            .show(ctx, |ui| {
                ui.label("The logical or physical model has edits that differ from its last database refresh.");
                ui.label("Replace both model snapshots with the refreshed database definitions, including views?");
                ui.label("Other physical models and the independent logical model canvas are left unchanged.");
                ui.horizontal(|ui| {
                    confirm = ui.button("Replace model edits").clicked();
                    cancel = ui.button("Keep model edits").clicked();
                });
            });
        if confirm {
            let (key, logical, physical, properties) = self
                .explorer
                .model_refresh_result
                .take()
                .expect("pending refresh");
            if let Err(error) = self.apply_model_refresh_with_properties(key, logical, physical, properties) {
                self.error = Some(format!("Could not refresh models: {error}"));
            }
        } else if cancel || !open {
            self.explorer.model_refresh_result = None;
        }
    }
}

pub fn retain_model_identity(mut incoming: Schema, existing: &Schema) -> Result<Schema, String> {
    if existing.tables.iter().any(|table| !table.row_version_columns.is_empty()) {
        return Err("Cannot refresh a model with generated row version columns: the database trigger cannot yet be verified safely.".into());
    }
    incoming.remember_database_state();
    for old in &existing.tables {
        if !old.lookup_rows.is_empty() && !incoming.tables.iter().any(|table|
            table.name == old.name && table.schema_name == old.schema_name)
        {
            return Err(format!("Cannot refresh: table '{}' contains specified values but is missing from the database.", old.qualified_name()));
        }
    }
    for table in &mut incoming.tables {
        if let Some(old) = existing.tables.iter().find(|old| {
            old.name == table.name && old.schema_name == table.schema_name
        }) {
            table.x = old.x;
            table.y = old.y;
            table.header_color = old.header_color;
            table.is_lookup = old.is_lookup;
            table.is_subtype = old.is_subtype;
            table.is_join = old.is_join;
            table.sync_key = old.sync_key;
            table.specified_values = old.specified_values;
        }
    }
    let synchronized: Vec<_> = incoming.tables.iter().filter(|table| table.sync_key)
        .map(|table| (table.id, table.name.clone())).collect();
    if !synchronized.is_empty() {
        let mut diagram = Diagram::new();
        diagram.tables = std::mem::take(&mut incoming.tables);
        diagram.relationships = std::mem::take(&mut incoming.relationships);
        for (id, name) in synchronized {
            diagram.sync_lookup_key(id, &name)?;
        }
        incoming.tables = diagram.tables;
        incoming.relationships = diagram.relationships;
    }
    let mut next = existing
        .tables
        .iter()
        .flat_map(|table| {
            std::iter::once(table.id).chain(table.columns.iter().map(|column| column.id))
        })
        .chain(existing.relationships.iter().map(|link| link.id))
        .max()
        .unwrap_or(0);
    let mut allocate = || -> Result<u64, String> {
        next = next.checked_add(1).ok_or("Model ID space exhausted.")?;
        Ok(next)
    };
    let mut ids = HashMap::new();
    for table in &mut incoming.tables {
        let old = existing.tables.iter().find(|old| {
            old.name == table.name && old.schema_name == table.schema_name
        });
        let id = match old {
            Some(old) => old.id,
            None => allocate()?,
        };
        ids.insert(table.id, id);
        table.id = id;
        for column in &mut table.columns {
            let id = match old
                .and_then(|table| table.columns.iter().find(|old| old.name == column.name))
            {
                Some(old) => old.id,
                None => allocate()?,
            };
            ids.insert(column.id, id);
            column.id = id;
        }
        if let Some(old) = old {
            for (&column_id, &identity) in &old.identity_overrides {
                let column = table.columns.iter_mut().find(|column| column.id == column_id)
                    .ok_or_else(|| format!("Cannot refresh '{}': a column with an identity setting is missing from the database.", old.qualified_name()))?;
                if identity && !Table::identity_type_supported(&column.data_type) {
                    return Err(format!("Cannot refresh '{}': identity column '{}' no longer has a supported integer type.", old.qualified_name(), column.name));
                }
                if identity {
                    column.nullable = false;
                }
                table.identity_overrides.insert(column_id, identity);
            }
            if old.lookup_rows.iter().any(|row| row.len() != old.columns.len()) {
                return Err(format!("Cannot refresh '{}': its specified rows do not match its columns.", old.qualified_name()));
            }
            if !old.lookup_rows.is_empty() {
                for column in &old.columns {
                    let refreshed = table.columns.iter().find(|item| item.id == column.id)
                        .ok_or_else(|| format!("Cannot refresh '{}': column '{}' has specified values but is missing from the database.", old.qualified_name(), column.name))?;
                    if refreshed.data_type != column.data_type || refreshed.length != column.length {
                        return Err(format!("Cannot refresh '{}': column '{}' has specified values and its type has changed.", old.qualified_name(), column.name));
                    }
                }
                table.lookup_rows = old.lookup_rows.iter().map(|row| {
                    table.columns.iter().map(|column| {
                        old.columns.iter().position(|old_column| old_column.id == column.id)
                            .and_then(|index| row[index].clone())
                    }).collect()
                }).collect();
            }
        }
        if let Some(metadata) = &mut table.native {
            for column in &mut metadata.original_columns {
                column.id = *ids
                    .get(&column.id)
                    .ok_or("Imported column identity is incomplete.")?;
            }
        }
    }
    for link in &mut incoming.relationships {
        link.from_table = ids[&link.from_table];
        link.to_table = ids[&link.to_table];
        link.from_column = ids[&link.from_column];
        link.to_column = ids[&link.to_column];
        link.id = match existing.relationships.iter().find(|old| {
            (
                old.from_table,
                old.from_column,
                old.to_table,
                old.to_column,
                old.foreign_key
                    .as_ref()
                    .map(|part| (&part.group, part.ordinal)),
            ) == (
                link.from_table,
                link.from_column,
                link.to_table,
                link.to_column,
                link.foreign_key
                    .as_ref()
                    .map(|part| (&part.group, part.ordinal)),
            )
        }) {
            Some(old) => old.id,
            None => allocate()?,
        };
        if let Some(part) = &mut link.foreign_key {
            part.from_table = link.from_table;
            part.to_table = link.to_table;
            part.from_column = link.from_column;
            part.to_column = link.to_column;
        }
    }
    incoming.island_names = existing
        .island_names
        .iter()
        .filter(|name| {
            name.tables
                .iter()
                .all(|id| incoming.tables.iter().any(|table| table.id == *id))
        })
        .cloned()
        .collect();
    Ok(incoming)
}
