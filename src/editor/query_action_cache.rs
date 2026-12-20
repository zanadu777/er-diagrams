use super::query_syntax::QuickAction;
use crate::diagram::models::Schema;

type TableNames = (Option<String>, String, Vec<String>);
type SchemaNames = (String, String, Vec<TableNames>);

pub struct QueryActionCache {
    sql: String,
    database: String,
    schemas: Vec<SchemaNames>,
    pub actions: Vec<QuickAction>,
}

impl QueryActionCache {
    pub fn matches(&self, sql: &str, schemas: &[(&str, &str, &Schema)], database: &str) -> bool {
        self.sql == sql
            && self.database == database
            && self.schemas.len() == schemas.len()
            && self.schemas.iter().zip(schemas).all(
                |((lookup, name, tables), (new_lookup, new_name, schema))| {
                    lookup == new_lookup
                        && name == new_name
                        && tables.len() == schema.tables.len()
                        && tables
                            .iter()
                            .zip(&schema.tables)
                            .all(|((schema_name, name, columns), table)| {
                                schema_name == &table.schema_name
                                    && name == &table.name
                                    && columns
                                        .iter()
                                        .map(String::as_str)
                                        .eq(table.columns.iter().map(|column| column.name.as_str()))
                            })
                },
            )
    }

    pub fn new(
        sql: &str,
        schemas: &[(&str, &str, &Schema)],
        database: &str,
        actions: Vec<QuickAction>,
    ) -> Self {
        Self {
            sql: sql.to_owned(),
            database: database.to_owned(),
            schemas: schemas
                .iter()
                .map(|(lookup, name, schema)| {
                    (
                        (*lookup).to_owned(),
                        (*name).to_owned(),
                        schema
                            .tables
                            .iter()
                            .map(|table| {
                                (
                                    table.schema_name.clone(),
                                    table.name.clone(),
                                    table
                                        .columns
                                        .iter()
                                        .map(|column| column.name.clone())
                                        .collect(),
                                )
                            })
                            .collect(),
                    )
                })
                .collect(),
            actions,
        }
    }
}
