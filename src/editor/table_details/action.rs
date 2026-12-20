use crate::diagram::{Column, Diagram, Relationship};

#[derive(Clone)]
pub enum TableEdit {
    Rename(String),
    RenameSchema(String),
    UpdateColumn(Column),
    AddColumn,
    RemoveColumn(u64),
    AddRelationship {
        from_column: u64,
        to_table: u64,
        to_column: u64,
    },
    RemoveRelationship(u64),
    DeleteTable,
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
            Self::Rename(name) => diagram.tables[index].name = name,
            Self::RenameSchema(name) => {
                if diagram.tables[index].schema_name.is_none() {
                    return Err("The table does not have a separate schema name.".into());
                }
                diagram.tables[index].schema_name = Some(name);
            }
            Self::UpdateColumn(column) => {
                let target = diagram.tables[index]
                    .columns
                    .iter_mut()
                    .find(|target| target.id == column.id)
                    .ok_or("The column no longer exists.")?;
                *target = column;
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
            }
            Self::RemoveColumn(id) => {
                if !diagram.has_column(table_id, id) {
                    return Err("The column no longer exists.".into());
                }
                diagram.tables[index]
                    .columns
                    .retain(|column| column.id != id);
                diagram.relationships.retain(|link| {
                    !(link.from_table == table_id && link.from_column == id
                        || link.to_table == table_id && link.to_column == id)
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
                if !diagram.relationships.iter().any(|link| {
                    link.id == id && (link.from_table == table_id || link.to_table == table_id)
                }) {
                    return Err("The relationship no longer belongs to this table.".into());
                }
                diagram.relationships.retain(|link| link.id != id);
            }
            Self::DeleteTable => return Err("Table deletion requires confirmation.".into()),
        }
        Ok(())
    }
}
