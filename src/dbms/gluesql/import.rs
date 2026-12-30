use crate::import::{
    ImportPreview,
    csv::{InferredColumn, InferredTable},
    json::JsonColumn,
    layout::Layout,
    plan::{InferredForeignKeyPart, InferredLink},
};
use gluesql::core::{
    ast::{DataType, Expr, ToSql},
    data::SchemaIndexOrd,
    store::Store,
};
use gluesql::prelude::RedbStorage;
use std::path::Path;

pub fn infer_file(path: &Path) -> Result<ImportPreview, String> {
    let storage = open(path)?;
    let mut schemas = storage
        .fetch_all_schemas()
        .map_err(|error| error.to_string())?;
    schemas.sort_by(|a, b| a.table_name.cmp(&b.table_name));
    if schemas.is_empty() {
        return Err("The database contains no user tables.".into());
    }
    read_schemas(schemas)
}

pub(super) fn open(path: &Path) -> Result<RedbStorage, String> {
    // Database::open, unlike RedbStorage::new, never creates a missing database.
    let db = redb::Database::open(path).map_err(|error| {
        format!(
            "Could not open GlueSQL Redb file '{}': {error}",
            path.display()
        )
    })?;
    RedbStorage::from_database(db).map_err(|error| {
        format!(
            "Could not open GlueSQL storage '{}': {error}",
            path.display()
        )
    })
}

fn read_schemas(schemas: Vec<gluesql::core::data::Schema>) -> Result<ImportPreview, String> {
    let mut tables = Vec::new();
    let mut native_types = Vec::new();
    let mut warnings = Vec::new();
    let mut table_definitions = Vec::new();
    for schema in &schemas {
        let columns = schema.column_defs.as_ref().ok_or_else(|| {
            format!(
                "GlueSQL table '{}' has no declared columns; schemaless tables cannot be imported.",
                schema.table_name
            )
        })?;
        if columns.is_empty() {
            return Err(format!(
                "GlueSQL table '{}' has no declared columns.",
                schema.table_name
            ));
        }
        if schema.comment.is_some() {
            warnings.push(format!(
                "GlueSQL table '{}' has a comment that was not imported.",
                schema.table_name
            ));
        }
        let mut metadata = crate::ddl::metadata::TableDefinition {
            original_name: schema.table_name.clone(),
            dialect: "gluesql".into(),
            ..Default::default()
        };
        if let Some(engine) = &schema.engine {
            warnings.push(format!(
                "GlueSQL engine setting '{engine}' on '{}' was not imported.",
                schema.table_name
            ));
        }
        for column in columns {
            if let Some(default) = &column.default {
                if let Some(sql) = reproducible_default(default) {
                    metadata.columns.insert(
                        column.name.clone(),
                        crate::ddl::metadata::ColumnDefinition {
                            default: Some((
                                format!("DF_{}_{}", schema.table_name, column.name),
                                sql,
                            )),
                            ..Default::default()
                        },
                    );
                } else {
                    warnings.push(format!(
                        "GlueSQL default for '{}.{}' was not imported.",
                        schema.table_name, column.name
                    ));
                }
            }
            if let Some(unique) = column.unique {
                warnings.push(format!(
                    "GlueSQL does not retain the declared name of the {} constraint on '{}.{}'.",
                    if unique.is_primary {
                        "primary key"
                    } else {
                        "unique"
                    },
                    schema.table_name,
                    column.name
                ));
                metadata
                    .indexes
                    .push(crate::ddl::metadata::IndexDefinition {
                        name: format!(
                            "{}_{}_{}",
                            if unique.is_primary { "PK" } else { "UQ" },
                            schema.table_name,
                            column.name
                        ),
                        primary: unique.is_primary,
                        constraint: true,
                        unique: true,
                        unnamed: true,
                        columns: vec![(column.name.clone(), false)],
                        ..Default::default()
                    });
            }
            if column.comment.is_some() {
                warnings.push(format!(
                    "GlueSQL comment for '{}.{}' was not imported.",
                    schema.table_name, column.name
                ));
            }
        }
        let mut types = Vec::new();
        let columns = columns
            .iter()
            .map(|column| {
                types.push(column.data_type.to_string());
                InferredColumn {
                    name: column.name.clone(),
                    data_type: logical_type(&column.data_type).into(),
                    length: None,
                    nullable: column.nullable,
                    primary_key: column.unique.is_some_and(|unique| unique.is_primary),
                    json: JsonColumn::default(),
                }
            })
            .collect();
        tables.push(InferredTable {
            name: schema.table_name.clone(),
            schema_name: None,
            layout: Layout::default(),
            json_table_prefix: None,
            columns,
            rows: 0,
        });
        native_types.push(types);
        for index in &schema.indexes {
            if let Expr::Identifier(name) = &index.expr {
                if schema
                    .column_defs
                    .as_ref()
                    .is_some_and(|columns| columns.iter().any(|column| column.name == *name))
                {
                    index_order_warning(index, &schema.table_name, &mut warnings);
                    metadata
                        .indexes
                        .push(crate::ddl::metadata::IndexDefinition {
                            name: index.name.clone(),
                            columns: vec![(name.clone(), index.order == SchemaIndexOrd::Desc)],
                            options: format!("GlueSQL index order: {}", index.order),
                            ..Default::default()
                        });
                    continue;
                }
            }
            if let Some(expression) = reproducible_index_expression(&index.expr) {
                index_order_warning(index, &schema.table_name, &mut warnings);
                metadata
                    .indexes
                    .push(crate::ddl::metadata::IndexDefinition {
                        name: index.name.clone(),
                        expression: Some(expression),
                        custom: true,
                        options: format!("GlueSQL index order: {}", index.order),
                        storage: index.order.to_string(),
                        ..Default::default()
                    });
                continue;
            }
            warnings.push(format!(
                "GlueSQL index '{}' on '{}' was not imported.",
                index.name, schema.table_name
            ));
        }
        table_definitions.push(metadata);
    }
    let mut links = Vec::new();
    for (child, schema) in schemas.iter().enumerate() {
        for fk in &schema.foreign_keys {
            let generated_name = format!(
                "FK_{}-{}_{}",
                fk.referencing_column_name, fk.referenced_table_name, fk.referenced_column_name
            );
            if fk.name == generated_name {
                warnings.push(format!(
                    "GlueSQL foreign key '{}' on '{}' may have a generated name; its original declaration is ambiguous.",
                    fk.name, schema.table_name
                ));
            }
            let parent = tables
                .iter()
                .position(|table| table.name == fk.referenced_table_name)
                .ok_or_else(|| format!("Foreign key '{}' references a missing table.", fk.name))?;
            let foreign_key = tables[child]
                .columns
                .iter()
                .position(|column| column.name == fk.referencing_column_name)
                .ok_or_else(|| {
                    format!(
                        "Foreign key '{}' references a missing source column.",
                        fk.name
                    )
                })?;
            let primary_key = tables[parent]
                .columns
                .iter()
                .position(|column| column.name == fk.referenced_column_name)
                .ok_or_else(|| {
                    format!(
                        "Foreign key '{}' references a missing target column.",
                        fk.name
                    )
                })?;
            if !tables[parent].columns[primary_key].primary_key {
                return Err(format!(
                    "GlueSQL foreign key '{}' targets a column that is not a primary key.",
                    fk.name
                ));
            }
            if table_definitions[child]
                .foreign_keys
                .insert(
                    fk.name.clone(),
                    crate::ddl::metadata::ForeignKeyDefinition {
                        name: fk.name.clone(),
                        delete_action: fk.on_delete.to_string().replace(' ', "_"),
                        update_action: fk.on_update.to_string().replace(' ', "_"),
                        ..Default::default()
                    },
                )
                .is_some()
            {
                return Err(format!(
                    "Duplicate foreign key name '{}' in GlueSQL table '{}'.",
                    fk.name, schema.table_name
                ));
            }
            links.push(InferredLink {
                child,
                parent,
                foreign_key,
                primary_key,
                foreign_key_group: Some(InferredForeignKeyPart {
                    group: fk.name.clone(),
                    ordinal: 0,
                    count: 1,
                }),
            });
        }
    }
    if !warnings.is_empty() {
        for metadata in &mut table_definitions {
            metadata
                .unsupported
                .push("Import warnings indicate omitted or ambiguous schema metadata".into());
        }
    }
    Ok(ImportPreview { database_properties: None,
        case_sensitive_names: false,
        warnings,
        selected: vec![true; tables.len()],
        tables,
        native_types,
        table_definitions,
        links,
        views: Vec::new(),
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        layout: Layout::default(),
    })
}

fn index_order_warning(
    index: &gluesql::core::data::SchemaIndex,
    table: &str,
    warnings: &mut Vec<String>,
) {
    let reason = if index.order == SchemaIndexOrd::Both {
        "does not retain its declared sort direction"
    } else {
        "has a sort direction that Redb cannot reliably recreate"
    };
    warnings.push(format!("GlueSQL index '{}' on '{table}' {reason}.", index.name));
}

fn reproducible_index_expression(expression: &Expr) -> Option<String> {
    let sql = expression.to_sql();
    let ddl = format!(
        "CREATE TABLE index_probe (value INT); CREATE INDEX probe_index ON index_probe ({sql});"
    );
    let schema = gluesql::core::data::Schema::from_ddl(&ddl).ok()?;
    if schema.indexes.len() != 1 || schema.indexes[0].expr != *expression {
        return None;
    }
    Some(sql)
}

fn reproducible_default(default: &Expr) -> Option<String> {
    let sql = default.to_sql();
    let ddl = format!("CREATE TABLE default_probe (value INT DEFAULT {sql});");
    let schema = gluesql::core::data::Schema::from_ddl(&ddl).ok()?;
    let columns = schema.column_defs?;
    if schema.engine.is_some()
        || schema.comment.is_some()
        || !schema.foreign_keys.is_empty()
        || !schema.indexes.is_empty()
        || columns.len() != 1
        || columns[0].default.as_ref() != Some(default)
    {
        return None;
    }
    Some(sql)
}

fn logical_type(data_type: &DataType) -> &'static str {
    match data_type {
        DataType::Boolean => "BOOLEAN",
        DataType::Int8
        | DataType::Int16
        | DataType::Int32
        | DataType::Int
        | DataType::Int128
        | DataType::Uint8
        | DataType::Uint16
        | DataType::Uint32
        | DataType::Uint64
        | DataType::Uint128 => "INTEGER",
        DataType::Float32 | DataType::Float => "REAL",
        DataType::Text | DataType::Inet => "TEXT",
        DataType::Bytea => "BINARY",
        DataType::Date => "DATE",
        DataType::Timestamp => "DATETIME",
        DataType::Time => "TIME",
        DataType::Uuid => "UUID",
        DataType::Decimal => "DECIMAL",
        DataType::Interval => "INTERVAL",
        DataType::Map => "MAP",
        DataType::List => "LIST",
        DataType::Point => "POINT",
    }
}
