//! Discovery and metadata import for ClickHouse.
pub mod metadata;

use crate::ddl::metadata::TableDefinition;
use crate::diagram::models::DatabaseView;
use crate::import::{
    ImportPreview,
    csv::{InferredColumn, InferredTable},
    json::JsonColumn,
    layout::Layout,
};
use crate::vault::Profile;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize)]
struct JsonRows<T> {
    data: Vec<T>,
}
#[derive(Deserialize)]
struct DatabaseRow {
    name: String,
}
#[derive(Deserialize)]
struct TableRow {
    name: String,
    engine: String,
    create_table_query: String,
}
#[derive(Deserialize)]
struct ColumnRow {
    table: String,
    name: String,
    r#type: String,
}

fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())
}
async fn rows<T: serde::de::DeserializeOwned>(
    profile: &Profile,
    sql: &str,
) -> Result<Vec<T>, String> {
    let response = super::transport::execute(profile, sql).await?;
    let parsed: JsonRows<T> = serde_json::from_slice(&response)
        .map_err(|error| format!("Invalid ClickHouse metadata response: {error}"))?;
    Ok(parsed.data)
}
fn literal(value: &str) -> String {
    format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'"))
}
pub fn databases(profile: &Profile) -> Result<Vec<String>, String> {
    let mut profile = profile.clone();
    profile.database.clear();
    runtime()?.block_on(async {
        Ok(rows::<DatabaseRow>(
            &profile,
            "SELECT name FROM system.databases ORDER BY name FORMAT JSON",
        )
        .await?
        .into_iter()
        .map(|row| row.name)
        .collect())
    })
}
pub fn read(profile: &Profile) -> Result<ImportPreview, String> {
    if profile.database.trim().is_empty() {
        return Err("Enter a ClickHouse database name.".into());
    }
    runtime()?.block_on(async {
        let database = literal(profile.database.trim());
        let table_rows: Vec<TableRow> = rows(profile, &format!("SELECT name, engine, create_table_query FROM system.tables WHERE database = {database} ORDER BY name FORMAT JSON")).await?;
        let column_rows: Vec<ColumnRow> = rows(profile, &format!("SELECT table, name, type FROM system.columns WHERE database = {database} ORDER BY table, position FORMAT JSON")).await?;
        let mut tables = Vec::new();
        let mut native_types = Vec::new();
        let mut definitions = Vec::new();
        let mut views = Vec::new();
        let mut ids = HashMap::new();
        for item in table_rows {
            if item.engine.contains("View") {
                views.push(DatabaseView { name: item.name, schema_name: None, definition: Some(item.create_table_query), postgres_materialized: None, triggers: Vec::new() });
            } else {
                ids.insert(item.name.clone(), tables.len());
                definitions.push(TableDefinition { original_name: item.name.clone(), definition: Some(item.create_table_query), dialect: "clickhouse".into(), ..Default::default() });
                tables.push(InferredTable { name: item.name, schema_name: None, layout: Layout::default(), json_table_prefix: None, columns: Vec::new(), rows: 0 });
                native_types.push(Vec::new());
            }
        }
        for item in column_rows {
            let Some(&index) = ids.get(&item.table) else { continue };
            let nullable = metadata::nullable(&item.r#type);
            let logical = metadata::logical_type(&item.r#type);
            native_types[index].push(item.r#type);
            tables[index].columns.push(InferredColumn { name: item.name, data_type: logical.into(), length: None, nullable, primary_key: false, json: JsonColumn::default() });
        }
        if tables.is_empty() { return Err("No accessible user tables were found in this database.".into()); }
        let selected = vec![true; tables.len()];
        Ok(ImportPreview { case_sensitive_names: false, warnings: Vec::new(), tables, native_types, links: Vec::new(), selected, views, table_definitions: definitions,
            sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(), procedures: Vec::new(),
            functions: Vec::new(), layout: Layout::default() })
    })
}
