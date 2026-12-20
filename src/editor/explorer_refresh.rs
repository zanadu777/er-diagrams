use super::*;

impl Editor {
    pub fn request_model_refresh(
        &mut self,
        model: usize,
        source: DatabaseSource,
        ctx: &egui::Context,
    ) -> Result<(), String> {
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
            self.explorer.model_refresh_result = Some((key, logical, physical));
        } else {
            self.apply_model_refresh(key, logical, physical)?;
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
                ui.label("Other physical models and the independent logical design canvas are left unchanged.");
                ui.horizontal(|ui| {
                    confirm = ui.button("Replace model edits").clicked();
                    cancel = ui.button("Keep model edits").clicked();
                });
            });
        if confirm {
            let (key, logical, physical) = self
                .explorer
                .model_refresh_result
                .take()
                .expect("pending refresh");
            if let Err(error) = self.apply_model_refresh(key, logical, physical) {
                self.error = Some(format!("Could not refresh models: {error}"));
            }
        } else if cancel || !open {
            self.explorer.model_refresh_result = None;
        }
    }
}

pub fn retain_model_identity(mut incoming: Schema, existing: &Schema) -> Result<Schema, String> {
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
        if let Some(old) = old {
            table.x = old.x;
            table.y = old.y;
            table.header_color = old.header_color;
        }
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
    incoming.remember_database_state();
    Ok(incoming)
}
