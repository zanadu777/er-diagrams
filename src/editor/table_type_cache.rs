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
