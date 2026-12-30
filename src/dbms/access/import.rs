use crate::import::{
    ImportPreview,
    csv::{InferredColumn, InferredTable},
    json::JsonColumn,
    layout::Layout,
    plan::{InferredForeignKeyPart, InferredLink},
};
use jetdb::{ColumnType, ObjectType};
use std::path::Path;

pub fn infer_file(path: &Path, password: Option<&str>) -> Result<ImportPreview, String> {
    read(path, password).map_err(|error| format!("{}: {error}", path.display()))
}

fn read(path: &Path, password: Option<&str>) -> Result<ImportPreview, String> {
    let mut reader =
        jetdb::PageReader::open_with_password(path, password).map_err(|error| error.to_string())?;
    let jet3 = reader.header().version.is_jet3();
    let offset = if jet3 { jetdb::format::db_header::LANG_ID_JET3 } else { jetdb::format::db_header::LANG_ID_JET4 };
    let page = reader.read_page(0).map_err(|error| format!("Could not read Access database sort order: {error}"))?;
    let bytes = page.get(offset..offset + if jet3 { 2 } else { 4 })
        .ok_or("Access database sort order header is incomplete.")?;
    let sort_id = u16::from_le_bytes([bytes[0], bytes[1]]);
    let database_properties = if sort_id == 0 {
        None
    } else {
        let version = if jet3 { "Access 97".to_owned() } else { format!("version {}", bytes[3]) };
        let name = if sort_id == 1033 { "General, " } else { "" };
        Some([("collation".into(), format!("{name}sort ID {sort_id}, {version}"))].into_iter().collect())
    };
    let catalog = jetdb::read_catalog(&mut reader).map_err(|error| error.to_string())?;
    let mut warnings = Vec::new();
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
                    sql_server: None,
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
    for entry in catalog.iter().filter(|entry| {
        !entry.is_system_or_hidden()
            && matches!(
                entry.object_type,
                ObjectType::Table | ObjectType::LinkedTable | ObjectType::LinkedOdbcTable
            )
    }) {
        let linked = entry.object_type != ObjectType::Table;
        let definition = match jetdb::read_table_def(&mut reader, &entry.name, entry.table_page) {
            Ok(definition) => definition,
            Err(error) if linked => {
                warnings.push(format!(
                    "Linked table '{}' has no readable cached schema: {error}",
                    entry.name
                ));
                continue;
            }
            Err(error) => return Err(format!("Could not read table '{}': {error}", entry.name)),
        };
        let properties = jetdb::entry_properties(entry, reader.text_encoding())
            .map_err(|error| format!("Could not read properties of '{}': {error}", entry.name))?;
        let calculated = jetdb::calculated_column_types_in(&catalog, &definition);
        for column in definition
            .columns
            .iter()
            .filter(|column| column.is_calculated)
        {
            if !calculated.contains_key(&column.name.to_ascii_lowercase()) {
                return Err(format!(
                    "Could not determine the result type of calculated field '{}.{}'.",
                    entry.name, column.name
                ));
            }
        }
        let mut ddl_definition = jetdb::ddl::with_calculated_column_types(&definition, &calculated);
        let mut unsupported = Vec::new();
        if linked {
            unsupported.push(format!(
                "Linked table '{}' refers to external data and cannot be recreated from this file",
                entry.name
            ));
        }
        for map in &properties.maps {
            for property in &map.properties {
                if property.ddl && property.name != "Required" {
                    unsupported.push(format!(
                        "Access DDL property '{}' on '{}' is not supported",
                        property.name,
                        if map.name.is_empty() {
                            entry.name.as_str()
                        } else {
                            map.name.as_str()
                        }
                    ));
                }
                if map.map_type == jetdb::PropMapType::Column
                    && property.name == "Required"
                    && matches!(property.value, jetdb::Value::Bool(true))
                    && let Some(column) = ddl_definition
                        .columns
                        .iter_mut()
                        .find(|column| column.name == map.name)
                {
                    column.flags &= !jetdb::format::column_flags::NULLABLE;
                }
            }
        }
        let primary = definition
            .indexes
            .iter()
            .find(|index| index.index_type == jetdb::index_type::PRIMARY);
        let mut columns = Vec::new();
        let mut types = Vec::new();
        for column in &ddl_definition.columns {
            if column.is_calculated {
                unsupported.push(format!(
                    "Calculated field '{}' cannot be recreated by Access table DDL",
                    column.name
                ));
            }
            if column.col_type == ColumnType::ComplexType {
                unsupported.push(format!(
                    "Complex field '{}' (attachment, multi-value or version history) cannot be recreated by Access table DDL",
                    column.name
                ));
            }
            if column.is_auto_number() && column.col_type == ColumnType::Guid {
                unsupported.push(format!(
                    "GUID AutoNumber column '{}' cannot be reproduced safely",
                    column.name
                ));
            }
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
            let null_options =
                index.flags & (jetdb::index_flags::IGNORE_NULLS | jetdb::index_flags::REQUIRED);
            if index.index_type == jetdb::index_type::ORDINARY
                && null_options == (jetdb::index_flags::IGNORE_NULLS | jetdb::index_flags::REQUIRED)
            {
                unsupported.push(format!(
                    "Index '{}' combines incompatible IGNORE NULL and DISALLOW NULL options",
                    index.name
                ));
            }
            if index.index_type == jetdb::index_type::PRIMARY
                && index
                    .columns
                    .iter()
                    .any(|column| column.order == jetdb::IndexColumnOrder::Descending)
            {
                unsupported.push(format!(
                    "Descending primary key '{}' cannot be reproduced by the Access DDL generator",
                    index.name
                ));
            }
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
        let native_definition = if linked {
            None
        } else {
            Some(format!(
                "{}{}",
                jetdb::ddl::generate_create_table(&jetdb::ddl::Access, &ddl_definition, &[]),
                access_index_ddl(&ddl_definition)?
            ))
        };
        warnings.extend(
            unsupported
                .iter()
                .map(|reason| format!("Access table '{}': {reason}.", entry.name)),
        );
        table_definitions.push(crate::ddl::metadata::TableDefinition {
            original_name: entry.name.clone(),
            dialect: "access".into(),
            indexes,
            unsupported,
            access_ddl: native_definition,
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
        if relationship.has_referential_integrity() {
            table_definitions[child].foreign_keys.insert(
                relationship.name.clone(),
                crate::ddl::metadata::ForeignKeyDefinition {
                    name: relationship.name.clone(),
                    delete_action: if relationship.flags & jetdb::relationship_flags::CASCADE_DELETE
                        != 0
                    {
                        "CASCADE".into()
                    } else {
                        String::new()
                    },
                    update_action: if relationship.flags & jetdb::relationship_flags::CASCADE_UPDATE
                        != 0
                    {
                        "CASCADE".into()
                    } else {
                        String::new()
                    },
                    ..Default::default()
                },
            );
        }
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
    Ok(ImportPreview { database_properties,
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

fn access_index_ddl(table: &jetdb::TableDef) -> Result<String, String> {
    let quote = |name: &str| format!("[{}]", name.replace(']', "]]"));
    let primary = table
        .indexes
        .iter()
        .find(|index| index.index_type == jetdb::index_type::PRIMARY);
    table
        .indexes
        .iter()
        .filter(|index| {
            index.index_type == jetdb::index_type::ORDINARY
                && !index.columns.is_empty()
                && primary.is_none_or(|primary| primary.index_num != index.index_num)
        })
        .map(|index| {
            let columns = index
                .columns
                .iter()
                .map(|indexed| {
                    let column = table
                        .columns
                        .iter()
                        .find(|column| column.col_num == indexed.col_num)
                        .ok_or_else(|| {
                            format!("Index '{}' references an unavailable column.", index.name)
                        })?;
                    Ok(format!(
                        "{} {}",
                        quote(&column.name),
                        match indexed.order {
                            jetdb::IndexColumnOrder::Ascending => "ASC",
                            jetdb::IndexColumnOrder::Descending => "DESC",
                        }
                    ))
                })
                .collect::<Result<Vec<_>, String>>()?;
            let null_option = match index.flags
                & (jetdb::index_flags::IGNORE_NULLS | jetdb::index_flags::REQUIRED)
            {
                jetdb::index_flags::IGNORE_NULLS => " WITH IGNORE NULL",
                jetdb::index_flags::REQUIRED => " WITH DISALLOW NULL",
                _ => "",
            };
            Ok(format!(
                "CREATE {}INDEX {} ON {} ({}){};\n",
                if index.flags & jetdb::index_flags::UNIQUE != 0 {
                    "UNIQUE "
                } else {
                    ""
                },
                quote(&index.name),
                quote(&table.name),
                columns.join(", "),
                null_option
            ))
        })
        .collect::<Result<String, String>>()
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
        ColumnType::ComplexType => ("LONG".into(), "INTEGER", None),
        other => {
            return Err(format!(
                "Column '{}' has unsupported Access type {other:?}.",
                column.name
            ));
        }
    };
    Ok((native, logical, length))
}
