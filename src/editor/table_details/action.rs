use crate::diagram::{Column, Diagram, Relationship, TableKind};

#[derive(Clone)]
pub enum TableEdit {
    Rename(String),
    RenameSchema(String),
    SetLookup(bool),
    SetKind(TableKind),
    SetSyncKey(bool),
    SetSpecifiedValues(bool),
    SetIdentity { column: u64, enabled: bool },
    AddLookupRow,
    AppendLookupValue { row: usize, column: u64, value: Option<String> },
    SetLookupValue { row: usize, column: u64, value: Option<String> },
    RemoveLookupRow(usize),
    UpdateColumn(Column),
    MoveColumn { column: u64, primary_key: bool, before: Option<u64> },
    MoveColumns { columns: std::collections::HashSet<u64>, primary_key: bool, before: Option<u64> },
    AddColumn,
    RemoveColumn(u64),
    AddRelationship {
        from_column: u64,
        to_table: u64,
        to_column: u64,
    },
    RemoveRelationship(u64),
    SetMultipleConnectors { relationship: u64, enabled: bool },
    DeleteTable,
}

fn empty_lookup_row(table: &crate::diagram::Table) -> Vec<Option<String>> {
    table.columns.iter().map(|column| {
        if table.column_is_identity(column) || table.column_is_row_version(column) { None } else { Some(String::new()) }
    }).collect()
}

impl TableEdit {
    pub fn apply_to_schema(
        self,
        schema: &mut crate::diagram::models::Schema,
        table_id: u64,
        default_type: &str,
    ) -> Result<(), String> {
        let next_id = schema.tables.iter()
            .flat_map(|table| std::iter::once(table.id).chain(table.columns.iter().map(|column| column.id)))
            .chain(schema.relationships.iter().map(|link| link.id))
            .max().unwrap_or(0).checked_add(1).filter(|id| *id < u64::MAX)
            .ok_or("Model ID space exhausted.")?;
        let mut diagram = Diagram {
            tables: std::mem::take(&mut schema.tables),
            relationships: std::mem::take(&mut schema.relationships),
            next_id,
            ..Diagram::new()
        };
        let result = self.apply(&mut diagram, table_id, default_type);
        schema.tables = diagram.tables;
        schema.relationships = diagram.relationships;
        result
    }

    pub fn apply(
        self,
        diagram: &mut Diagram,
        table_id: u64,
        default_type: &str,
    ) -> Result<(), String> {
        let index = diagram
            .tables
            .iter()
            .position(|table| table.id == table_id)
            .ok_or("The table no longer exists.")?;
        match self {
            Self::Rename(name) => {
                if diagram.tables[index].sync_key {
                    diagram.sync_lookup_key(table_id, &name)?;
                }
                diagram.tables[index].name = name;
            }
            Self::SetLookup(is_lookup) => {
                diagram.tables[index].set_kind(if is_lookup {
                    TableKind::Lookup
                } else {
                    TableKind::Standard
                });
            }
            Self::SetKind(kind) => {
                diagram.tables[index].set_kind(kind);
            }
            Self::SetSyncKey(sync) => {
                if sync {
                    let name = diagram.tables[index].name.clone();
                    diagram.sync_lookup_key(table_id, &name)?;
                }
                diagram.tables[index].sync_key = sync;
            }
            Self::SetSpecifiedValues(enabled) => {
                if enabled && !diagram.tables[index].is_lookup {
                    return Err("Specified values are only available for lookup tables.".into());
                }
                diagram.tables[index].specified_values = enabled;
            }
            Self::SetIdentity { column, enabled } => {
                let table = &mut diagram.tables[index];
                if enabled && table.row_version_columns.contains(&column) {
                    return Err("A row version column cannot also be an identity.".into());
                }
                let position = table.columns.iter().position(|item| item.id == column)
                    .ok_or("The column no longer exists.")?;
                let target = &table.columns[position];
                let metadata = table.imported_column_metadata(target);
                let imported_identity = metadata.is_some_and(|item| item.identity.is_some());
                if enabled && !crate::diagram::Table::identity_type_supported(&target.data_type) {
                    return Err("Identity requires an integer column.".into());
                }
                if enabled && metadata.is_some_and(|item| item.computed.is_some() || item.default.is_some()) {
                    return Err("Remove the imported generated expression or default before enabling identity.".into());
                }
                if enabled == imported_identity {
                    table.identity_overrides.remove(&column);
                } else {
                    table.identity_overrides.insert(column, enabled);
                }
                if enabled {
                    table.columns[position].nullable = false;
                }
            }
            Self::AddLookupRow => {
                let table = &mut diagram.tables[index];
                if !table.is_lookup || !table.specified_values {
                    return Err("Enable specified values before adding rows.".into());
                }
                let row = empty_lookup_row(table);
                table.lookup_rows.push(row);
            }
            Self::AppendLookupValue { row, column, value } => {
                let table = &mut diagram.tables[index];
                if !table.is_lookup || !table.specified_values {
                    return Err("Enable specified values before adding rows.".into());
                }
                if row != table.lookup_rows.len() {
                    return Err("The empty lookup row has changed.".into());
                }
                let column = table.columns.iter().position(|item| item.id == column)
                    .ok_or("The column no longer exists.")?;
                if table.column_is_identity(&table.columns[column]) || table.column_is_row_version(&table.columns[column]) {
                    return Err("Identity and row version values are generated automatically.".into());
                }
                let mut new_row = empty_lookup_row(table);
                new_row[column] = value;
                table.lookup_rows.push(new_row);
            }

            Self::SetLookupValue { row, column, value } => {
                let table = &mut diagram.tables[index];
                if !table.is_lookup || !table.specified_values {
                    return Err("Enable specified values before editing rows.".into());
                }
                let column = table.columns.iter().position(|item| item.id == column)
                    .ok_or("The column no longer exists.")?;
                if table.column_is_identity(&table.columns[column]) || table.column_is_row_version(&table.columns[column]) {
                    return Err("Identity and row version values are generated automatically.".into());
                }
                let cell = table.lookup_rows.get_mut(row).and_then(|row| row.get_mut(column))
                    .ok_or("The lookup value no longer exists.")?;
                *cell = value;
            }
            Self::RemoveLookupRow(row) => {
                let table = &mut diagram.tables[index];
                if !table.is_lookup || !table.specified_values || row >= table.lookup_rows.len() {
                    return Err("The lookup row no longer exists or cannot be edited.".into());
                }
                table.lookup_rows.remove(row);
            }
            Self::RenameSchema(name) => {
                if diagram.tables[index].schema_name.is_none() {
                    return Err("The table does not have a separate schema name.".into());
                }
                diagram.tables[index].schema_name = Some(name);
            }
            Self::UpdateColumn(column) => {
                let sync_key = diagram.tables[index].sync_key;
                let current = diagram.tables[index].columns.iter()
                    .find(|target| target.id == column.id).ok_or("The column no longer exists.")?;
                if diagram.tables[index].row_version_columns.contains(&column.id)
                    && (current.data_type != column.data_type || column.nullable || column.primary_key || column.length.is_some())
                {
                    return Err("A generated row version must remain a non-nullable BIGINT and cannot be a primary key.".into());
                }
                if diagram.tables[index].column_is_identity(current)
                    && crate::diagram::Table::identity_type_supported(&current.data_type)
                    && (!crate::diagram::Table::identity_type_supported(&column.data_type) || column.nullable)
                {
                    return Err("Turn off identity before changing its type or allowing NULL.".into());
                }
                let target = diagram.tables[index]
                    .columns
                    .iter_mut()
                    .find(|target| target.id == column.id)
                    .ok_or("The column no longer exists.")?;
                if sync_key && (target.primary_key != column.primary_key
                    || (target.primary_key && target.name != column.name))
                {
                    return Err("Turn off Sync key before changing the primary-key name or membership.".into());
                }
                *target = column;
            }
            Self::MoveColumn { column, primary_key, before } => {
                let table = &mut diagram.tables[index];
                let source = table.columns.iter().position(|item| item.id == column)
                    .ok_or("The column no longer exists.")?;
                if primary_key && table.row_version_columns.contains(&column) {
                    return Err("A row version column cannot be a primary key.".into());
                }
                let current_key = table.columns[source].primary_key;
                if current_key != primary_key && table.sync_key {
                    return Err("Turn off Sync key before changing primary-key membership.".into());
                }
                if table.lookup_rows.iter().any(|row| row.len() != table.columns.len()) {
                    return Err("Lookup rows do not match the table's columns.".into());
                }
                if before.is_some_and(|id| id == column || !table.columns.iter()
                    .any(|item| item.id == id && item.primary_key == primary_key))
                {
                    return Err("The destination column no longer exists.".into());
                }
                let mut group: Vec<_> = table.columns.iter()
                    .filter(|item| item.primary_key == primary_key && item.id != column)
                    .map(|item| item.id).collect();
                let destination = before.and_then(|id| group.iter().position(|item| *item == id))
                    .unwrap_or(group.len());
                group.insert(destination, column);
                if current_key == primary_key && table.columns.iter()
                    .filter(|item| item.primary_key == primary_key).map(|item| item.id).eq(group.iter().copied())
                {
                    return Ok(());
                }
                let mut moved = table.columns.remove(source);
                moved.primary_key = primary_key;
                let destination = if let Some(id) = before {
                    table.columns.iter().position(|item| item.id == id).unwrap()
                } else if let Some(last) = table.columns.iter().rposition(|item| item.primary_key == primary_key) {
                    last + 1
                } else if primary_key {
                    0
                } else {
                    table.columns.len()
                };
                table.columns.insert(destination, moved);
                for row in &mut table.lookup_rows {
                    let value = row.remove(source);
                    row.insert(destination, value);
                }
            }
            Self::MoveColumns { columns, primary_key, before } => {
                if columns.len() == 1 {
                    return Self::MoveColumn {
                        column: *columns.iter().next().unwrap(), primary_key, before,
                    }.apply(diagram, table_id, default_type);
                }
                let table = &mut diagram.tables[index];
                if primary_key && columns.iter().any(|id| table.row_version_columns.contains(id)) {
                    return Err("A row version column cannot be a primary key.".into());
                }
                if columns.is_empty() || columns.iter().any(|id| !table.columns.iter().any(|item| item.id == *id)) {
                    return Err("The selected columns no longer exist.".into());
                }
                if table.sync_key && table.columns.iter()
                    .any(|item| columns.contains(&item.id) && item.primary_key != primary_key)
                {
                    return Err("Turn off Sync key before changing primary-key membership.".into());
                }
                if table.lookup_rows.iter().any(|row| row.len() != table.columns.len()) {
                    return Err("Lookup rows do not match the table's columns.".into());
                }
                if before.is_some_and(|id| columns.contains(&id) || !table.columns.iter()
                    .any(|item| item.id == id && item.primary_key == primary_key))
                {
                    return Err("The destination column no longer exists.".into());
                }
                let moved: Vec<_> = super::super::canvas::ordered_columns(table)
                    .filter(|item| columns.contains(&item.id)).map(|item| item.id).collect();
                let mut desired: Vec<_> = super::super::canvas::ordered_columns(table)
                    .filter(|item| item.primary_key == primary_key && !columns.contains(&item.id))
                    .map(|item| item.id).collect();
                let position = before.and_then(|id| desired.iter().position(|item| *item == id))
                    .unwrap_or(desired.len());
                desired.splice(position..position, moved.iter().copied());
                if table.columns.iter().filter(|item| columns.contains(&item.id))
                    .all(|item| item.primary_key == primary_key)
                    && super::super::canvas::ordered_columns(table).filter(|item| item.primary_key == primary_key)
                        .map(|item| item.id).eq(desired.iter().copied())
                {
                    return Ok(());
                }
                let mut indices: Vec<_> = (0..table.columns.len())
                    .filter(|index| !columns.contains(&table.columns[*index].id)).collect();
                let destination = if let Some(id) = before {
                    indices.iter().position(|index| table.columns[*index].id == id).unwrap()
                } else if let Some(last) = indices.iter().rposition(|index| table.columns[*index].primary_key == primary_key) {
                    last + 1
                } else if primary_key { 0 } else { indices.len() };
                indices.splice(destination..destination, moved.iter().map(|id|
                    table.columns.iter().position(|item| item.id == *id).unwrap()));
                let mut reordered: Vec<_> = indices.iter().map(|index| table.columns[*index].clone()).collect();
                for item in &mut reordered {
                    if columns.contains(&item.id) {
                        item.primary_key = primary_key;
                    }
                }
                for row in &mut table.lookup_rows {
                    *row = indices.iter().map(|index| row[*index].clone()).collect();
                }
                table.columns = reordered;
            }
            Self::AddColumn => {
                let id = diagram.id();
                diagram.tables[index].columns.push(Column {
                    id,
                    name: "column".into(),
                    data_type: default_type.into(),
                    length: None,
                    primary_key: false,
                    nullable: false,
                });
                for row in &mut diagram.tables[index].lookup_rows {
                    row.push(None);
                }
            }
            Self::RemoveColumn(id) => {
                if !diagram.has_column(table_id, id) {
                    return Err("The column no longer exists.".into());
                }
                if diagram.tables[index].sync_key && diagram.tables[index].columns.iter()
                    .any(|column| column.id == id && column.primary_key)
                {
                    return Err("Turn off Sync key before removing the primary-key column.".into());
                }
                let groups: std::collections::HashSet<_> = diagram.relationships.iter()
                    .filter(|link| link.from_table == table_id && link.from_column == id
                        || link.to_table == table_id && link.to_column == id)
                    .filter_map(|link| link.foreign_key.as_ref().map(|part| (link.from_table, part.group.clone())))
                    .collect();
                let column_index = diagram.tables[index].columns.iter()
                    .position(|column| column.id == id).ok_or("The column no longer exists.")?;
                if diagram.tables[index].lookup_rows.iter().any(|row| row.len() != diagram.tables[index].columns.len()) {
                    return Err("Lookup rows do not match the table's columns.".into());
                }
                diagram.tables[index].columns.remove(column_index);
                diagram.tables[index].identity_overrides.remove(&id);
                diagram.tables[index].row_version_columns.remove(&id);
                for row in &mut diagram.tables[index].lookup_rows {
                    row.remove(column_index);
                }
                diagram.relationships.retain(|link| {
                    !(link.from_table == table_id && link.from_column == id
                        || link.to_table == table_id && link.to_column == id
                        || link.foreign_key.as_ref().is_some_and(|part|
                            groups.contains(&(link.from_table, part.group.clone()))))
                });
            }
            Self::AddRelationship {
                from_column,
                to_table,
                to_column,
            } => {
                if !diagram.has_column(table_id, from_column)
                    || !diagram.has_column(to_table, to_column)
                {
                    return Err("A relationship endpoint no longer exists.".into());
                }
                if table_id == to_table && from_column == to_column {
                    return Err("A column cannot reference itself.".into());
                }
                if diagram.relationships.iter().any(|link| {
                    link.from_table == table_id
                        && link.from_column == from_column
                        && link.to_table == to_table
                        && link.to_column == to_column
                }) {
                    return Err("This relationship already exists.".into());
                }
                let id = diagram.id();
                diagram.relationships.push(Relationship {
                    id,
                    from_table: table_id,
                    from_column,
                    to_table,
                    to_column,
                    foreign_key: None,
                });
            }
            Self::RemoveRelationship(id) => {
                let link = diagram.relationships.iter().find(|link| {
                    link.id == id && (link.from_table == table_id || link.to_table == table_id)
                }).ok_or("The relationship no longer belongs to this table.")?;
                let group = link.foreign_key.as_ref().map(|part| (link.from_table, part.group.clone()));
                diagram.relationships.retain(|link| link.id != id && !group.as_ref().is_some_and(|(source, group)|
                    link.from_table == *source && link.foreign_key.as_ref().is_some_and(|part| part.group == *group)));
            }
            Self::SetMultipleConnectors { relationship, enabled } => {
                let ids: std::collections::HashSet<_> = crate::diagram::composite_relationship_groups(&diagram.tables, &diagram.relationships)
                    .into_iter()
                    .find(|links| links.iter().any(|link| link.id == relationship
                        && (link.from_table == table_id || link.to_table == table_id)))
                    .ok_or("The composite relationship no longer exists or is incomplete.")?
                    .into_iter().map(|link| link.id).collect();
                for link in &mut diagram.relationships {
                    if ids.contains(&link.id) {
                        link.foreign_key.as_mut().expect("composite relationship").show_multiple_connectors = enabled;
                    }
                }
            }
            Self::DeleteTable => return Err("Table deletion requires confirmation.".into()),
        }
        Ok(())
    }
}
