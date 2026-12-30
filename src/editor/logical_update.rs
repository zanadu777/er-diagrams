use super::physical_update::{ColumnUpdate, allocate_id, logical_table, merge_relationships};
use super::*;
use crate::dbms::Dialect;
use crate::physical_generation::{LogicalKind, MappingParts};

#[derive(Clone)]
pub(super) enum Scope {
    Model,
    Tables(HashSet<u64>),
    Columns(HashSet<(u64, u64)>),
}

fn native_parts<'a>(
    table: &'a Table,
    column: &'a crate::diagram::Column,
) -> (&'a str, Option<u32>) {
    let alias = crate::ddl::metadata::alias_column_metadata(table, column).and_then(|metadata| {
        metadata
            .alias_base_type
            .as_deref()
            .map(|base| (base, metadata.alias_length))
    });
    alias.unwrap_or((&column.data_type, column.length))
}

fn convert_column(
    table: &Table,
    physical: &crate::diagram::Column,
    current: Option<&crate::diagram::Column>,
    dialect: &dyn Dialect,
) -> Result<crate::diagram::Column, String> {
    let (native, separate_length) = native_parts(table, physical);
    let mut name = native.trim();
    while let Some(inner) = name
        .strip_prefix("Nullable(")
        .or_else(|| name.strip_prefix("LowCardinality("))
        .and_then(|inner| inner.strip_suffix(')'))
    {
        name = inner.trim();
    }
    let choice = dialect.native_type_choices().iter().find(|(choice, _)| {
        let base = choice.split('(').next().unwrap_or(choice).trim();
        name.eq_ignore_ascii_case(choice)
            || name
                .split('(')
                .next()
                .unwrap_or(name)
                .trim()
                .eq_ignore_ascii_case(base)
    });
    let categories = if table.row_version_columns.contains(&physical.id) {
        "ROWVERSION"
    } else {
        choice.map(|(_, categories)| *categories).unwrap_or("")
    };
    let imported = (!table.row_version_columns.contains(&physical.id))
        .then(|| dialect.imported_logical_type(native))
        .flatten()
        .filter(|name| crate::logical_types::validate_definition(name, None).is_ok());
    let compatible = current.is_some_and(|column| {
        super::table_details::native_types::compatible(Some(&column.data_type), categories)
            || imported.as_ref().is_some_and(|mapped| {
                super::table_details::native_types::compatible(
                    Some(&column.data_type),
                    if crate::physical_generation::parse_decimal(mapped).is_some() {
                        "DECIMAL"
                    } else {
                        mapped
                    },
                )
            })
    });
    let logical_type = if compatible {
        current.unwrap().data_type.clone()
    } else if table.row_version_columns.contains(&physical.id) {
        "ROWVERSION".into()
    } else if let Some(imported) = imported {
        imported
    } else if categories
        .split('|')
        .any(|kind| kind.eq_ignore_ascii_case(name))
    {
        name.to_ascii_uppercase()
    } else {
        categories.split('|').next().unwrap_or("").to_owned()
    };
    if logical_type.is_empty() {
        return Err(format!(
            "Native type '{}' has no supported logical mapping.",
            physical.data_type
        ));
    }
    let kind = if crate::physical_generation::parse_decimal(&logical_type).is_some() {
        Some(LogicalKind::Decimal)
    } else {
        LogicalKind::ALL
            .into_iter()
            .find(|kind| kind.name() == logical_type)
    };
    let mut column = physical.clone();
    if let Some(current) = current {
        column.id = current.id;
    }
    column.data_type = logical_type;
    column.length = if compatible {
        current.and_then(|column| column.length)
    } else {
        None
    };
    if let Some(kind) = kind {
        let mut parts = MappingParts::from_declaration_for_dialect(kind, name, dialect);
        if parts.native == name && name.contains('(')
            && let Some(end) = name.find(')')
            && !name[end + 1..].trim().is_empty()
        {
            parts = MappingParts::from_declaration_for_dialect(kind, &name[..=end], dialect);
        }
        if matches!(kind, LogicalKind::Text | LogicalKind::Binary) && column.length.is_none() {
            column.length =
                separate_length.or_else(|| parts.size.parse::<u32>().ok().filter(|size| *size > 0));
        }
        if kind == LogicalKind::Decimal
            && crate::physical_generation::parse_decimal(&column.data_type) == Some(None)
            && !parts.precision.is_empty()
        {
            let scale = if parts.scale.is_empty() {
                "0"
            } else {
                &parts.scale
            };
            let declaration = format!("DECIMAL({},{scale})", parts.precision);
            if crate::physical_generation::parse_decimal(&declaration).is_none() {
                return Err(format!(
                    "Native decimal '{}' cannot be represented as a logical decimal.",
                    physical.data_type
                ));
            }
            column.data_type = declaration;
        }
    }
    crate::logical_types::validate_definition(&column.data_type, column.length)?;
    Ok(column)
}

fn plan_columns(
    physical: &Table,
    logical: &Table,
    selected: Option<&HashSet<u64>>,
    dialect: &dyn Dialect,
) -> Result<Vec<ColumnUpdate>, String> {
    if physical
        .columns
        .iter()
        .filter(|column| selected.is_none_or(|ids| ids.contains(&column.id)))
        .any(|column| {
            logical
                .columns
                .iter()
                .filter(|item| item.name == column.name)
                .count()
                > 1
        })
        || logical.columns.iter().any(|column| {
            physical
                .columns
                .iter()
                .filter(|item| {
                    selected.is_none_or(|ids| ids.contains(&item.id)) && item.name == column.name
                })
                .count()
                > 1
        })
    {
        return Err("Columns have ambiguous names.".into());
    }
    let mut updates = Vec::new();
    let mut used = HashSet::new();
    for column in physical
        .columns
        .iter()
        .filter(|column| selected.is_none_or(|ids| ids.contains(&column.id)))
    {
        let current = logical
            .columns
            .iter()
            .find(|item| item.id == column.id && item.name == column.name)
            .or_else(|| {
                logical
                    .columns
                    .iter()
                    .find(|item| item.name == column.name && !used.contains(&item.id))
            });
        if selected.is_some() && current.is_none() {
            continue;
        }
        if let Some(current) = current {
            if !used.insert(current.id) {
                return Err(format!(
                    "Column '{}' has an ambiguous logical counterpart.",
                    column.name
                ));
            }
        }
        let column = convert_column(physical, column, current, dialect)?;
        updates.push(ColumnUpdate {
            existing: current.map(|item| item.id),
            column,
            row_version: false,
        });
    }
    Ok(updates)
}

struct Plan {
    logical: Diagram,
    sources: std::collections::BTreeMap<u64, u64>,
}

fn make_plan(
    root: &Diagram,
    registry: &crate::dbms::Registry,
    model_index: usize,
    physical_index: usize,
    scope: &Scope,
) -> Result<Plan, String> {
    let model = root
        .models
        .get(model_index)
        .ok_or("The model no longer exists.")?;
    let physical = model
        .physical_models
        .get(physical_index)
        .ok_or("The physical model no longer exists.")?;
    let dbms = physical
        .dbms
        .ok_or("The physical model has no database system.")?;
    let dialect = registry.get(dbms);
    let mut logical = if root.design_model == Some(model_index) {
        root.clone()
    } else {
        let mut diagram = Diagram::new();
        diagram.tables = model.logical.tables.clone();
        diagram.relationships = model.logical.relationships.clone();
        diagram.next_id = diagram
            .tables
            .iter()
            .flat_map(|table| {
                std::iter::once(table.id).chain(table.columns.iter().map(|column| column.id))
            })
            .chain(diagram.relationships.iter().map(|link| link.id))
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or("Model ID space exhausted.")?;
        diagram
    };
    let mut sources = physical.presentation.logical_table_sources.clone();
    let mut table_ids = HashMap::new();
    let mut column_ids = HashMap::new();
    let mut found = 0;
    let mut corresponding = 0;
    for source in &physical.schema.tables {
        let selected = match scope {
            Scope::Model => None,
            Scope::Tables(ids) if ids.contains(&source.id) => {
                found += 1;
                None
            }
            Scope::Tables(_) => continue,
            Scope::Columns(ids) => {
                let columns: HashSet<_> = ids
                    .iter()
                    .filter_map(|(table, column)| {
                        (*table == source.id
                            && source.columns.iter().any(|item| item.id == *column))
                        .then_some(*column)
                    })
                    .collect();
                if columns.is_empty() {
                    continue;
                }
                found += columns.len();
                Some(columns)
            }
        };
        let existing = logical_table(source, &logical.tables, &sources).map(|table| table.id);
        let id = if let Some(id) = existing {
            let target = logical.tables.iter().find(|table| table.id == id).unwrap();
            let count = selected.as_ref().map_or(1, |ids| {
                source
                    .columns
                    .iter()
                    .filter(|column| {
                        ids.contains(&column.id)
                            && target.columns.iter().any(|item| item.name == column.name)
                    })
                    .count()
            });
            corresponding += count;
            if count == 0 {
                continue;
            }
            let updates = plan_columns(source, target, selected.as_ref(), dialect)
                .map_err(|error| format!("Table '{}': {error}", source.name))?;
            if selected.is_some() {
                if !Editor::selected_updates_match(target, &updates) {
                    Editor::apply_column_updates(&mut logical, id, updates)?;
                }
            } else if !Editor::updates_match(target, &updates) {
                Editor::apply_logical_table_updates(&mut logical, id, updates)?;
            }

            id
        } else if matches!(scope, Scope::Model) {
            if logical
                .tables
                .iter()
                .any(|table| table.identity() == source.identity())
            {
                return Err(format!(
                    "Table '{}': an unrelated logical table has the same name.",
                    source.name
                ));
            }
            let mut table = source.clone();
            table.native = None;
            table.identity_overrides.clear();
            table.row_version_columns.clear();
            table.id = allocate_id(&mut logical, source.id)?;
            table.columns.clear();
            let id = table.id;
            logical.tables.push(table);
            for column in &source.columns {
                let mut mapped =
                    convert_column(source, column, None, dialect).map_err(|error| {
                        format!("Table '{}', column '{}': {error}", source.name, column.name)
                    })?;
                mapped.id = allocate_id(&mut logical, column.id)?;
                logical.tables.last_mut().unwrap().columns.push(mapped);
            }
            if id != source.id {
                sources.insert(source.id, id);
            } else {
                sources.remove(&source.id);
            }
            id
        } else {
            continue;
        };
        table_ids.insert(source.id, id);
        let target = logical.tables.iter().find(|table| table.id == id).unwrap();
        for column in &source.columns {
            if let Some(mapped) = target.columns.iter().find(|item| item.name == column.name) {
                column_ids.insert((source.id, column.id), mapped.id);
            }
        }
    }
    match scope {
        Scope::Tables(ids) if ids.is_empty() || found != ids.len() => {
            return Err("A physical table no longer exists.".into());
        }
        Scope::Columns(ids) if ids.is_empty() || found != ids.len() => {
            return Err("A physical column no longer exists.".into());
        }
        Scope::Tables(_) | Scope::Columns(_) if corresponding == 0 => {
            return Err("There is no corresponding logical object.".into());
        }
        _ => {}
    }
    if matches!(scope, Scope::Model) {
        merge_relationships(&mut logical, &physical.schema.tables, &physical.schema.relationships,
            &table_ids, &column_ids, "Physical", "logical")?;
    }
    Ok(Plan { logical, sources })
}

impl Editor {
    pub(super) fn reverse_model_label(
        root: &Diagram,
        registry: &crate::dbms::Registry,
        model: usize,
        physical: usize,
    ) -> (&'static str, bool) {
        let matches = make_plan(root, registry, model, physical, &Scope::Model).is_ok_and(|plan| {
            let source = &root.models[model].physical_models[physical];
            let (tables, relationships) = if root.design_model == Some(model) {
                (&root.tables, &root.relationships)
            } else {
                (
                    &root.models[model].logical.tables,
                    &root.models[model].logical.relationships,
                )
            };
            plan.logical.tables == *tables
                && plan.logical.relationships == *relationships
                && plan.sources == source.presentation.logical_table_sources
        });
        if matches {
            ("Update logical from physical model (match)", false)
        } else {
            ("Update logical from physical model", true)
        }
    }

    pub(super) fn update_logical_from_physical(
        &mut self,
        model: usize,
        physical: usize,
        scope: Scope,
    ) -> Result<(), String> {
        let plan = make_plan(&self.diagram, &self.registry, model, physical, &scope)?;
        if self.diagram.design_model == Some(model) {
            self.diagram.tables = plan.logical.tables;
            self.diagram.relationships = plan.logical.relationships;
            self.diagram.next_id = plan.logical.next_id;
            self.selected_tables
                .retain(|id| self.diagram.tables.iter().any(|table| table.id == *id));
            self.selected_columns
                .retain(|(table, column)| self.diagram.has_column(*table, *column));
            if self
                .selected_column
                .is_some_and(|(table, column)| !self.diagram.has_column(table, column))
            {
                self.selected_column = None;
            }
            if self
                .selected_relationship
                .is_some_and(|id| !self.diagram.relationships.iter().any(|link| link.id == id))
            {
                self.selected_relationship = None;
            }
        } else {
            self.diagram.models[model].logical.tables = plan.logical.tables;
            self.diagram.models[model].logical.relationships = plan.logical.relationships;
        }
        self.diagram.models[model].physical_models[physical]
            .presentation
            .logical_table_sources = plan.sources;
        if self.physical_editors.contains_key(&(model, physical)) {
            self.ensure_physical(model, physical);
        }
        if self
            .physical_columnar_editors
            .contains_key(&(model, physical))
        {
            self.ensure_physical_columnar(model, physical);
        }
        self.capture_toolbar_edit();
        Ok(())
    }

    #[cfg(feature = "test-support")]
    pub fn reverse_update_model(&mut self, model: usize, physical: usize) -> Result<(), String> {
        self.update_logical_from_physical(model, physical, Scope::Model)
    }

    #[cfg(feature = "test-support")]
    pub fn reverse_update_tables(
        &mut self,
        model: usize,
        physical: usize,
        ids: HashSet<u64>,
    ) -> Result<(), String> {
        self.update_logical_from_physical(model, physical, Scope::Tables(ids))
    }

    #[cfg(feature = "test-support")]
    pub fn reverse_update_columns(
        &mut self,
        model: usize,
        physical: usize,
        ids: HashSet<(u64, u64)>,
    ) -> Result<(), String> {
        self.update_logical_from_physical(model, physical, Scope::Columns(ids))
    }

    #[cfg(feature = "test-support")]
    pub fn reverse_update_model_label(
        &self,
        model: usize,
        physical: usize,
    ) -> (&'static str, bool) {
        Self::reverse_model_label(&self.diagram, &self.registry, model, physical)
    }
}

pub(super) fn table_label(
    physical: &Table,
    logical_tables: &[Table],
    sources: &std::collections::BTreeMap<u64, u64>,
    dialect: Option<&dyn Dialect>,
) -> (&'static str, bool) {
    let Some(logical) = logical_table(physical, logical_tables, sources) else {
        return ("Update logical from physical (non)", false);
    };
    let plan = dialect
        .ok_or_else(|| "The physical model has no database system.".to_owned())
        .and_then(|dialect| plan_columns(physical, logical, None, dialect));
    if plan
        .as_ref()
        .is_ok_and(|updates| Editor::updates_match(logical, updates))
    {
        ("Update logical from physical (match)", false)
    } else {
        ("Update logical from physical", true)
    }
}

pub(super) fn column_label(
    physical: &Table,
    selected: &HashSet<u64>,
    logical_tables: &[Table],
    sources: &std::collections::BTreeMap<u64, u64>,
    dialect: Option<&dyn Dialect>,
) -> (String, bool) {
    let Some(logical) = logical_table(physical, logical_tables, sources) else {
        return ("Update logical from physical (non)".into(), false);
    };
    let corresponding = physical
        .columns
        .iter()
        .filter(|column| {
            selected.contains(&column.id)
                && logical.columns.iter().any(|item| item.name == column.name)
        })
        .count();
    if corresponding == 0 {
        return ("Update logical from physical (non)".into(), false);
    }
    let skipped = selected.len() - corresponding;
    let plan = dialect
        .ok_or_else(|| "The physical model has no database system.".to_owned())
        .and_then(|dialect| plan_columns(physical, logical, Some(selected), dialect));
    let matches = plan
        .as_ref()
        .is_ok_and(|updates| Editor::selected_updates_match(logical, updates));
    let label = match (matches, skipped) {
        (true, 0) => "Update logical from physical (match)".into(),
        (true, n) => format!("Update logical from physical (match; {n} skipped)"),
        (false, 0) => "Update logical from physical".into(),
        (false, n) => format!("Update logical from physical ({n} skipped)"),
    };
    (label, !matches)
}
