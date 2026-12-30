use crate::diagram::{Column, models::Dbms};
use eframe::egui;
use std::sync::Arc;

pub struct TableTypeCache {
    columns: Vec<Column>,
    dbms: Dbms,
    pub errors: Vec<Option<String>>,
}

impl TableTypeCache {
    pub fn get(ctx: &egui::Context, id: egui::Id, columns: &[Column], dialect: &dyn crate::dbms::Dialect) -> Arc<Self> {
        let dbms = dialect.dbms();
        let cached = ctx.data_mut(|data| data.get_temp::<Arc<Self>>(id));
        if let Some(cached) = cached.filter(|cache| cache.dbms == dbms && cache.columns == columns)
        {
            return cached;
        }
        let cache = Arc::new(Self {
            columns: columns.to_vec(),
            dbms,
            errors: columns
                .iter()
                .map(|column| crate::ddl::column_type_error(column, dialect))
                .collect(),
        });
        ctx.data_mut(|data| data.insert_temp(id, cache.clone()));
        cache
    }
}

pub fn schema_errors(
    schema: &crate::diagram::models::Schema,
    dialect: &dyn crate::dbms::Dialect,
) -> Vec<String> {
    schema
        .tables
        .iter()
        .flat_map(|table| {
            table.columns.iter().filter_map(move |column| {
                crate::ddl::column_type_error(column, dialect).map(|error| {
                    format!("{}.{}: {error}", table.qualified_name(), column.name)
                })
            })
        })
        .collect()
}

pub fn invalid_table_count(
    schema: &crate::diagram::models::Schema,
    dialect: &dyn crate::dbms::Dialect,
) -> usize {
    schema
        .tables
        .iter()
        .filter(|table| {
            table
                .columns
                .iter()
                .any(|column| crate::ddl::column_type_error(column, dialect).is_some())
        })
        .count()
}
