use crate::import::{
    ImportPreview,
    csv::{InferredColumn, InferredTable},
    json::JsonColumn,
    layout::Layout,
    plan::{InferredForeignKeyPart, InferredLink},
};
use jetdb::{ColumnType, ObjectType};
use std::path::Path;

pub fn infer_file(path: &Path) -> Result<ImportPreview, String> {
    read(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn read(path: &Path) -> Result<ImportPreview, String> {
    let mut reader = jetdb::PageReader::open(path).map_err(|error| error.to_string())?;
    let catalog = jetdb::read_catalog(&mut reader).map_err(|error| error.to_string())?;
    let mut warnings = Vec::new();
    for entry in catalog.iter().filter(|entry| {
        !entry.is_system_or_hidden()
            && matches!(
                entry.object_type,
                ObjectType::LinkedTable | ObjectType::LinkedOdbcTable
            )
    }) {
        warnings.push(format!("Linked table '{}' was not imported.", entry.name));
    }
    let queries = jetdb::read_queries_in(&mut reader, &catalog)
        .map_err(|error| format!("Could not read saved queries: {error}"))?;
    let mut views = Vec::new();
    for entry in catalog
        .iter()
        .filter(|entry| !entry.is_system_or_hidden() && entry.object_type == ObjectType::Query)
    {
        match queries
            .iter()
            .find(|query| query.name.eq_ignore_ascii_case(&entry.name))
        {
            Some(query)
                if !query.incomplete
                    && matches!(
                        query.query_type,
                        jetdb::QueryType::Select | jetdb::QueryType::Union
                    ) =>
            {
                views.push(crate::diagram::models::DatabaseView {
                    name: entry.name.clone(),
                    schema_name: None,
                    definition: Some(jetdb::query_to_sql(query)),
                    postgres_materialized: None,
                    triggers: Vec::new(),
                });
            }
            Some(query) if query.incomplete => warnings.push(format!(
                "Saved query '{}' could not be read completely.",
                entry.name
            )),
            Some(query) => warnings.push(format!(
                "Saved query '{}' has unsupported type {:?} and was not imported.",
                entry.name, query.query_type
            )),
            None => warnings.push(format!("Saved query '{}' could not be read.", entry.name)),
        }
    }
    let mut tables = Vec::new();
    let mut native_types = Vec::new();
    let mut table_definitions = Vec::new();
    for entry in catalog
        .iter()
        .filter(|entry| entry.object_type == ObjectType::Table && !entry.is_system_or_hidden())
    {
        let definition = jetdb::read_table_def(&mut reader, &entry.name, entry.table_page)
            .map_err(|error| format!("Could not read table '{}': {error}", entry.name))?;
        let properties = jetdb::entry_properties(entry, reader.text_encoding())
            .map_err(|error| format!("Could not read properties of '{}': {error}", entry.name))?;
        let primary = definition
            .indexes
            .iter()
            .find(|index| index.index_type == jetdb::index_type::PRIMARY);
        let mut columns = Vec::new();
        let mut types = Vec::new();
        for column in &definition.columns {
            let (native, logical, length) = column_types(column, definition.shown_size(column))?;
            let is_key = primary.is_some_and(|index| {
                index
                    .columns
                    .iter()
                    .any(|key| key.col_num == column.col_num)
            });
            let required = properties
                .maps
                .iter()
                .filter(|map| map.map_type == jetdb::PropMapType::Column && map.name == column.name)
                .flat_map(|map| &map.properties)
                .any(|p| p.name == "Required" && matches!(p.value, jetdb::Value::Bool(true)));
            columns.push(InferredColumn {
                name: column.name.clone(),
                data_type: logical.into(),
                length,
                nullable: !required && !is_key,
                primary_key: is_key,
                json: JsonColumn::default(),
            });
            types.push(native);
        }
        let mut indexes = Vec::new();
        for index in definition
            .indexes
            .iter()
            .filter(|index| !index.columns.is_empty())
        {
            let columns = index
                .columns
                .iter()
                .map(|indexed| {
                    definition
                        .columns
                        .iter()
                        .find(|column| column.col_num == indexed.col_num)
                        .map(|column| {
                            (
                                column.name.clone(),
                                indexed.order == jetdb::IndexColumnOrder::Descending,
                            )
                        })
                        .ok_or_else(|| {
                            format!("Index '{}' references an unavailable column.", index.name)
                        })
                })
                .collect::<Result<Vec<_>, _>>()?;
            indexes.push(crate::ddl::metadata::IndexDefinition {
                name: index.name.clone(),
                primary: index.index_type == jetdb::index_type::PRIMARY,
                unique: index.flags & jetdb::index_flags::UNIQUE != 0,
                columns,
                ..Default::default()
            });
        }
        table_definitions.push(crate::ddl::metadata::TableDefinition {
            original_name: entry.name.clone(),
            dialect: "access".into(),
            indexes,
            unsupported: vec!["Access table scripting is not supported".into()],
            ..Default::default()
        });
        tables.push(InferredTable {
            layout: Layout::default(),
            name: entry.name.clone(),
            schema_name: None,
            json_table_prefix: None,
            columns,
            rows: 0,
        });
        native_types.push(types);
    }
    if tables.is_empty() {
        return Err("The database contains no accessible user tables.".into());
    }
    let mut links = Vec::new();
    for relationship in jetdb::read_relationships(&mut reader)
        .map_err(|error| format!("Could not read relationships: {error}"))?
    {
        let is_internal = |name: &str| {
            catalog.iter().any(|entry| {
                entry.object_type == ObjectType::Table
                    && entry.name.eq_ignore_ascii_case(name)
                    && entry.is_system_or_hidden()
            })
        };
        if is_internal(&relationship.from_table) && is_internal(&relationship.to_table) {
            continue;
        }
        let find_table = |name: &str| {
            tables
                .iter()
                .position(|table| table.name.eq_ignore_ascii_case(name))
        };
        let (Some(child), Some(parent)) = (
            find_table(&relationship.from_table),
            find_table(&relationship.to_table),
        ) else {
            warnings.push(format!(
                "Relationship '{}' refers to an unavailable table.",
                relationship.name
            ));
            continue;
        };
        for (ordinal, pair) in relationship.columns.iter().enumerate() {
            let from = tables[child]
                .columns
                .iter()
                .position(|column| column.name.eq_ignore_ascii_case(&pair.from_column))
                .ok_or_else(|| {
                    format!(
                        "Relationship '{}' references a missing column.",
                        relationship.name
                    )
                })?;
            let to = tables[parent]
                .columns
                .iter()
                .position(|column| column.name.eq_ignore_ascii_case(&pair.to_column))
                .ok_or_else(|| {
                    format!(
                        "Relationship '{}' references a missing column.",
                        relationship.name
                    )
                })?;
            links.push(InferredLink {
                child,
                parent,
                foreign_key: from,
                primary_key: to,
                foreign_key_group: relationship.has_referential_integrity().then(|| {
                    InferredForeignKeyPart {
                        group: relationship.name.clone(),
                        ordinal,
                        count: relationship.columns.len(),
                    }
                }),
            });
        }
    }
    Ok(ImportPreview {
        case_sensitive_names: false,
        warnings,
        selected: vec![true; tables.len()],
        tables,
        native_types,
        table_definitions,
        links,
        views,
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        layout: Layout::default(),
    })
}

fn column_types(
    column: &jetdb::ColumnDef,
    size: u16,
) -> Result<(String, &'static str, Option<u32>), String> {
    let (native, logical, length) = match column.col_type {
        ColumnType::Boolean => ("YESNO".into(), "BOOLEAN", None),
        ColumnType::Byte => ("BYTE".into(), "INTEGER", None),
        ColumnType::Int => ("SHORT".into(), "INTEGER", None),
        ColumnType::Long => ("LONG".into(), "INTEGER", None),
        ColumnType::BigInt => ("BIGINT".into(), "INTEGER", None),
        ColumnType::Float => ("SINGLE".into(), "REAL", None),
        ColumnType::Double => ("DOUBLE".into(), "REAL", None),
        ColumnType::Money => ("CURRENCY".into(), "DECIMAL", None),
        ColumnType::Numeric => (
            format!("DECIMAL({},{})", column.precision, column.scale),
            "DECIMAL",
            None,
        ),
        ColumnType::Timestamp => ("DATETIME".into(), "DATETIME", None),
        ColumnType::DateTimeExtended => ("DATETIMEEXTENDED".into(), "DATETIME", None),
        ColumnType::Text => (format!("TEXT({size})"), "TEXT", Some(size as u32)),
        ColumnType::Memo => ("MEMO".into(), "TEXT", None),
        ColumnType::Guid => ("UNIQUEIDENTIFIER".into(), "UUID", None),
        ColumnType::Binary => (format!("BINARY({size})"), "BINARY", Some(size as u32)),
        ColumnType::Ole => ("OLEOBJECT".into(), "BINARY", None),
        other => {
            return Err(format!(
                "Column '{}' has unsupported Access type {other:?}.",
                column.name
            ));
        }
    };
    if column.is_calculated {
        return Err(format!(
            "Calculated column '{}' is not yet supported.",
            column.name
        ));
    }
    Ok((native, logical, length))
}
