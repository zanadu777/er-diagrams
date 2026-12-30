use crate::import::{
    ImportPreview,
    csv::{InferredColumn, InferredTable},
    json::JsonColumn,
    layout::Layout,
    plan::{InferredForeignKeyPart, InferredLink},
};
use std::path::Path;

pub fn infer_file(path: &Path) -> Result<ImportPreview, String> {
    let connection = super::query::open(path)?;
    connection
        .execute_batch("BEGIN TRANSACTION")
        .map_err(|e| e.to_string())?;
    let result = read(&connection);
    connection
        .execute_batch("ROLLBACK")
        .map_err(|e| format!("Could not close DuckDB metadata transaction: {e}"))?;
    result
}

fn read(connection: &duckdb::Connection) -> Result<ImportPreview, String> {
    let mut schemas_statement = connection.prepare(
        "SELECT schema_name FROM duckdb_schemas() WHERE database_name = current_database() AND NOT internal AND lower(schema_name) <> 'main' ORDER BY schema_name"
    ).map_err(|error| format!("Could not read DuckDB schemas: {error}"))?;
    let schemas = schemas_statement
        .query_map([], |row| {
            Ok(crate::ddl::metadata::SchemaDefinition {
                name: row.get(0)?,
                owner: String::new(),
            })
        })
        .map_err(|error| format!("Could not read DuckDB schemas: {error}"))?
        .collect::<duckdb::Result<Vec<_>>>()
        .map_err(|error| format!("Could not read DuckDB schemas: {error}"))?;
    let mut types_statement = connection.prepare(
        "SELECT schema_name, type_name, logical_type, CAST(to_json(labels) AS VARCHAR) FROM duckdb_types() WHERE database_name = current_database() AND NOT internal ORDER BY schema_name, type_name"
    ).map_err(|error| format!("Could not read DuckDB user-defined types: {error}"))?;
    let types = types_statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })
        .map_err(|error| format!("Could not read DuckDB user-defined types: {error}"))?
        .collect::<duckdb::Result<Vec<_>>>()
        .map_err(|error| format!("Could not read DuckDB user-defined types: {error}"))?;
    let mut enum_types = Vec::new();
    let mut data_types = Vec::new();
    let mut warnings = Vec::new();
    for (schema, name, kind, labels) in types {
        if kind == "ENUM" {
            let labels = labels.ok_or_else(|| {
                format!("DuckDB enum type '{schema}.{name}' has no readable labels.")
            })?;
            let labels = serde_json::from_str(&labels).map_err(|error| {
                format!("Could not read DuckDB enum type '{schema}.{name}': {error}")
            })?;
            enum_types.push(crate::ddl::metadata::EnumTypeDefinition {
                schema,
                name,
                labels,
            });
        } else {
            let quoted = |name: &str| format!("\"{}\"", name.replace('"', "\"\""));
            let sql = format!(
                "SELECT typeof(CAST(NULL AS {}.{}))",
                quoted(&schema),
                quoted(&name)
            );
            let resolved = connection.query_row(&sql, [], |row| row.get::<_, String>(0));
            let (base_type, unsupported) = match resolved {
                Ok(base_type) if super::script::supported_alias_type(&base_type) => {
                    (base_type, Vec::new())
                }
                Ok(base_type) => {
                    let reason = format!(
                        "DuckDB user-defined type '{schema}.{name}' has an unsupported resolved definition '{base_type}'."
                    );
                    warnings.push(reason.clone());
                    (base_type, vec![reason])
                }
                Err(error) => {
                    let reason = format!(
                        "Could not resolve DuckDB user-defined type '{schema}.{name}': {error}"
                    );
                    warnings.push(reason.clone());
                    (kind, vec![reason])
                }
            };
            data_types.push(crate::ddl::metadata::DataTypeDefinition {
                schema,
                name,
                base_type,
                nullable: true,
                unsupported,
            });
        }
    }
    let mut macro_statement = connection.prepare(
        "SELECT schema_name, function_name, function_type, array_length(parameters), macro_definition, comment, CAST(to_json(tags) AS VARCHAR) FROM duckdb_functions() WHERE database_name = current_database() AND NOT internal ORDER BY schema_name, function_name, function_type"
    ).map_err(|error| format!("Could not read DuckDB functions and macros: {error}"))?;
    let routines = macro_statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<i64>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
            ))
        })
        .map_err(|error| format!("Could not read DuckDB functions and macros: {error}"))?
        .collect::<duckdb::Result<Vec<_>>>()
        .map_err(|error| format!("Could not read DuckDB functions and macros: {error}"))?;
    let mut grouped = std::collections::BTreeMap::new();
    for (schema, name, kind, count, body, comment, tags) in routines {
        grouped
            .entry((schema, name, kind))
            .or_insert_with(Vec::new)
            .push((count, body, comment, tags));
    }
    let functions = grouped.into_iter().map(|((schema, name, kind), overloads)| {
        let (kind, reason) = match kind.as_str() {
            "macro" => ("DUCKDB_MACRO", "DuckDB macro signatures, including parameter defaults, are not fully available in the catalog"),
            "table_macro" => ("DUCKDB_TABLE_MACRO", "DuckDB macro signatures, including parameter defaults, are not fully available in the catalog"),
            _ => ("DUCKDB_UNSUPPORTED", "DuckDB user-defined function metadata is not supported"),
        };
        let sql = match overloads.as_slice() {
            [(Some(0), Some(body), comment, Some(tags))]
                if kind == "DUCKDB_MACRO"
                    && comment.as_deref().is_none_or(str::is_empty)
                    && serde_json::from_str::<serde_json::Value>(tags)
                        .ok()
                        .and_then(|value| value.as_object().map(|map| map.is_empty()))
                        == Some(true)
                    && super::script::constant_macro_body(body) =>
            {
                Some(super::script::constant_macro_sql(&schema, &name, body))
            }
            _ => None,
        };
        let unsupported = if sql.is_none() {
            let reason = if kind == "DUCKDB_MACRO"
                && matches!(overloads.as_slice(), [(Some(0), _, _, _)])
            {
                "DuckDB zero-argument macro body or metadata is outside the reproducible constant-expression subset"
            } else {
                reason
            };
            warnings.push(format!("DuckDB function or macro '{schema}.{name}' cannot be fully imported: {reason}."));
            vec![reason.into()]
        } else {
            Vec::new()
        };
        crate::ddl::metadata::UserFunction {
            schema, name, kind: kind.into(), sql, ansi: false, quoted: false,
            mysql: None,
            unsupported,
        }
    }).collect();
    let mut statement = connection.prepare("SELECT schema_name, table_name, sql, comment FROM duckdb_tables() WHERE NOT internal AND database_name = current_database() ORDER BY schema_name, table_name").map_err(|e| e.to_string())?;
    let definitions = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<duckdb::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    let mut tables = Vec::new();
    let mut native_types = Vec::new();
    let mut table_definitions = Vec::new();
    let table_indices: std::collections::HashMap<_, _> = definitions
        .iter()
        .enumerate()
        .map(|(index, (schema, table, _, _))| ((schema.as_str(), table.as_str()), index))
        .collect();
    for (schema, table, sql, comment) in &definitions {
        let mut stmt = connection.prepare("SELECT column_name, data_type, is_nullable, column_default, comment FROM duckdb_columns() WHERE database_name = current_database() AND schema_name = ? AND table_name = ? ORDER BY column_index").map_err(|e| e.to_string())?;
        let cols = stmt
            .query_map([schema, table], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            })
            .map_err(|e| e.to_string())?
            .collect::<duckdb::Result<Vec<_>>>()
            .map_err(|e| e.to_string())?;
        let mut cols_out = Vec::new();
        let mut types = Vec::new();
        let mut column_metadata = std::collections::BTreeMap::new();
        let generated_columns = generated_columns(sql)?;
        for (name, native, nullable, default, comment) in cols {
            let logical = logical_type(&native);
            types.push(native);
            let generated = generated_columns.get(&name);
            if default.is_some() || comment.is_some() || generated.is_some() {
                column_metadata.insert(
                    name.clone(),
                    crate::ddl::metadata::ColumnDefinition {
                        default: generated
                            .is_none()
                            .then(|| default.map(|default| (String::new(), default)))
                            .flatten(),
                        comment,
                        computed: generated.map(|(expression, _)| expression.clone()),
                        persisted: generated.is_some_and(|(_, persisted)| *persisted),
                        ..Default::default()
                    },
                );
            }
            cols_out.push(InferredColumn {
                name,
                data_type: logical,
                length: None,
                nullable,
                primary_key: false,
                json: JsonColumn::default(),
            });
        }
        native_types.push(types);
        tables.push(InferredTable {
            name: table.clone(),
            schema_name: Some(schema.clone()),
            layout: Layout::default(),
            json_table_prefix: None,
            columns: cols_out,
            rows: 0,
        });
        table_definitions.push(crate::ddl::metadata::TableDefinition {
            original_name: table.clone(),
            original_schema: Some(schema.clone()),
            dialect: "duckdb".into(),
            columns: column_metadata,
            comment: comment.clone(),
            definition: Some(sql.clone()),
            ..Default::default()
        });
    }
    let mut stmt = connection.prepare("SELECT schema_name, table_name, constraint_name, constraint_type, CAST(to_json(constraint_column_names) AS VARCHAR), referenced_table, CAST(to_json(referenced_column_names) AS VARCHAR) FROM duckdb_constraints() WHERE database_name = current_database() AND constraint_type IN ('PRIMARY KEY', 'FOREIGN KEY') ORDER BY schema_name, table_name, constraint_index").map_err(|e| e.to_string())?;
    let constraints = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<duckdb::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    let mut links = Vec::new();
    for (schema, table, name, kind, from_json, parent, to_json) in constraints {
        let child = *table_indices
            .get(&(schema.as_str(), table.as_str()))
            .ok_or("Constraint table not found.")?;
        let from: Vec<String> = serde_json::from_str(&from_json).map_err(|e| e.to_string())?;
        if kind == "PRIMARY KEY" {
            if from.is_empty() {
                return Err(format!(
                    "DuckDB primary key '{name}' has no readable columns."
                ));
            }
            for col in &from {
                tables[child]
                    .columns
                    .iter_mut()
                    .find(|c| c.name == *col)
                    .ok_or("Primary key column not found.")?
                    .primary_key = true;
            }
            table_definitions[child]
                .indexes
                .push(crate::ddl::metadata::IndexDefinition {
                    name,
                    kind: "PRIMARY KEY".into(),
                    primary: true,
                    constraint: true,
                    unique: true,
                    columns: from.into_iter().map(|column| (column, false)).collect(),
                    ..Default::default()
                });
        } else {
            let parent = parent.ok_or("Missing foreign key target.")?;
            let parent = *table_indices
                .get(&(schema.as_str(), parent.as_str()))
                .ok_or("Foreign key target table not found.")?;
            let to: Vec<String> =
                serde_json::from_str(&to_json.ok_or("Missing foreign key target columns.")?)
                    .map_err(|e| e.to_string())?;
            if from.len() != to.len() || from.is_empty() {
                return Err(format!("Invalid foreign key '{name}'."));
            }
            let count = from.len();
            for (ordinal, (from, to)) in from.iter().zip(&to).enumerate() {
                let foreign_key = tables[child]
                    .columns
                    .iter()
                    .position(|c| c.name == *from)
                    .ok_or("Foreign key column not found.")?;
                let primary_key = tables[parent]
                    .columns
                    .iter()
                    .position(|c| c.name == *to)
                    .ok_or("Foreign key target column not found.")?;
                links.push(InferredLink {
                    child,
                    parent,
                    foreign_key,
                    primary_key,
                    foreign_key_group: Some(InferredForeignKeyPart {
                        group: name.clone(),
                        ordinal,
                        count,
                    }),
                });
            }
        }
    }
    let mut stmt = connection.prepare("SELECT schema_name, table_name, constraint_name, constraint_type, CAST(to_json(constraint_column_names) AS VARCHAR), expression FROM duckdb_constraints() WHERE database_name = current_database() AND constraint_type IN ('UNIQUE', 'CHECK') ORDER BY schema_name, table_name, constraint_index").map_err(|e| e.to_string())?;
    let constraints = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<duckdb::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    for (schema, table, constraint_name, kind, columns_json, expression) in constraints {
        let name = format!("{schema}.{table}");
        let index = *table_indices
            .get(&(schema.as_str(), table.as_str()))
            .ok_or_else(|| format!("DuckDB constraint references missing table '{name}'."))?;
        let metadata = &mut table_definitions[index];
        if kind == "CHECK" {
            let expression = expression.ok_or_else(|| {
                format!("DuckDB CHECK constraint '{constraint_name}' has no readable expression.")
            })?;
            metadata.checks.push(crate::ddl::metadata::CheckDefinition {
                name: constraint_name,
                expression,
                ..Default::default()
            });
        } else {
            let columns: Vec<String> =
                serde_json::from_str(&columns_json).map_err(|error| error.to_string())?;
            if columns.is_empty() {
                return Err(format!(
                    "DuckDB UNIQUE constraint '{constraint_name}' has no readable columns."
                ));
            }
            metadata
                .indexes
                .push(crate::ddl::metadata::IndexDefinition {
                    name: constraint_name,
                    kind: "UNIQUE".into(),
                    constraint: true,
                    unique: true,
                    columns: columns.into_iter().map(|column| (column, false)).collect(),
                    ..Default::default()
                });
        }
    }
    let mut stmt = connection.prepare("SELECT schema_name, view_name, sql FROM duckdb_views() WHERE NOT internal AND database_name = current_database() ORDER BY schema_name, view_name").map_err(|e| e.to_string())?;
    let views = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<duckdb::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(
            |(schema, name, definition)| crate::diagram::models::DatabaseView {
                name,
                schema_name: Some(schema),
                definition,
                postgres_materialized: None,
                sql_server: None,
                triggers: Vec::new(),
            },
        )
        .collect();
    let mut stmt = connection.prepare("SELECT schema_name, table_name, index_name, is_unique, is_primary, CAST(expressions AS VARCHAR), sql FROM duckdb_indexes() WHERE database_name = current_database() ORDER BY schema_name, index_name").map_err(|e| e.to_string())?;
    let indexes = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, bool>(3)?,
                r.get::<_, bool>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<String>>(6)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<duckdb::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    for (schema, table, name, unique, primary, expressions, definition) in indexes {
        let table_name = format!("{schema}.{table}");
        let index = *table_indices
            .get(&(schema.as_str(), table.as_str()))
            .ok_or_else(|| {
                format!("DuckDB index '{schema}.{name}' references missing table '{table_name}'.")
            })?;
        let metadata = &mut table_definitions[index];
        if primary {
            continue;
        }
        let definition = definition.filter(|sql| !sql.trim().is_empty());
        if definition.is_none() {
            warnings.push(format!(
                "DuckDB index '{schema}.{name}' has no readable definition."
            ));
            metadata
                .unsupported
                .push(format!("index '{name}' has no readable DDL"));
            continue;
        }
        let columns = parse_index_columns(&expressions)
            .filter(|columns| {
                columns.iter().all(|column| {
                    tables[index]
                        .columns
                        .iter()
                        .any(|item| item.name == *column)
                })
            })
            .unwrap_or_default()
            .into_iter()
            .map(|expression| (expression, false))
            .collect::<Vec<_>>();
        let custom = columns.is_empty();
        metadata
            .indexes
            .push(crate::ddl::metadata::IndexDefinition {
                name,
                kind: "DUCKDB".into(),
                primary: false,
                constraint: false,
                unique,
                columns,
                definition,
                custom,
                ..Default::default()
            });
    }
    let mut stmt = connection.prepare("SELECT schema_name, sequence_name, start_value, min_value, max_value, increment_by, cycle, last_value FROM duckdb_sequences() WHERE database_name = current_database() ORDER BY schema_name, sequence_name").map_err(|e| e.to_string())?;
    let sequences = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, bool>(6)?,
                r.get::<_, Option<i64>>(7)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<duckdb::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    let sequences = sequences
        .into_iter()
        .map(
            |(schema, name, start, minimum, maximum, increment, cycle, current_value)| {
                crate::ddl::metadata::SequenceDefinition {
                    mariadb_definition: None,
                    schema,
                    name,
                    data_type: "BIGINT".into(),
                    start: start.to_string(),
                    increment: increment.to_string(),
                    current_value: current_value.map(|value| value.to_string()),
                    minimum: minimum.to_string(),
                    maximum: maximum.to_string(),
                    cycle,
                    cache: None,
                    unsupported: Vec::new(),
                    owned_by: None,
                }
            },
        )
        .collect();
    Ok(ImportPreview { database_properties: None,
        case_sensitive_names: false,
        warnings,
        selected: vec![true; tables.len()],
        tables,
        native_types,
        table_definitions,
        links,
        views,
        procedures: Vec::new(),
        functions,
        sequences,
        synonyms: Vec::new(),
        catalog: crate::ddl::metadata::DatabaseCatalog {
            schemas,
            enum_types,
            data_types,
            ..Default::default()
        },
        layout: Layout::default(),
    })
}

fn generated_columns(
    sql: &str,
) -> Result<std::collections::HashMap<String, (String, bool)>, String> {
    if !sql.to_ascii_uppercase().contains("GENERATED") {
        return Ok(std::collections::HashMap::new());
    }
    let statements =
        sqlparser::parser::Parser::parse_sql(&sqlparser::dialect::DuckDbDialect {}, sql).map_err(
            |error| format!("Could not parse DuckDB generated-column metadata: {error}"),
        )?;
    let Some(sqlparser::ast::Statement::CreateTable(table)) = statements.first() else {
        return Err("DuckDB generated-column metadata is not a CREATE TABLE statement.".into());
    };
    let mut generated = std::collections::HashMap::new();
    for column in &table.columns {
        for option in &column.options {
            if let sqlparser::ast::ColumnOption::Generated {
                generation_expr: Some(expression),
                generation_expr_mode,
                ..
            } = &option.option
            {
                generated.insert(
                    column.name.value.clone(),
                    (
                        expression.to_string(),
                        matches!(
                            generation_expr_mode,
                            Some(sqlparser::ast::GeneratedExpressionMode::Stored)
                        ),
                    ),
                );
            }
        }
    }
    Ok(generated)
}

fn parse_index_columns(expressions: &str) -> Option<Vec<String>> {
    let expressions = expressions.trim();
    let expressions = expressions.strip_prefix('[')?.strip_suffix(']')?.trim();
    if expressions.is_empty() {
        return None;
    }
    let mut tokens = Vec::new();
    let mut start = 0;
    let mut in_string = false;
    let mut escaped = false;
    for (index, character) in expressions.char_indices() {
        if escaped {
            escaped = false;
        } else if character == '\\' && in_string {
            escaped = true;
        } else if character == '\'' {
            in_string = !in_string;
        } else if character == ',' && !in_string {
            tokens.push(expressions[start..index].trim());
            start = index + 1;
        }
    }
    if in_string {
        return None;
    }
    tokens.push(expressions[start..].trim());
    tokens
        .into_iter()
        .map(|token| {
            let token = if let Some(token) = token
                .strip_prefix('\'')
                .and_then(|token| token.strip_suffix('\''))
            {
                token.replace("\\'", "'").replace("\\\\", "\\")
            } else {
                token.to_owned()
            };
            let identifier = if let Some(identifier) = token
                .strip_prefix('"')
                .and_then(|token| token.strip_suffix('"'))
            {
                identifier.replace("\"\"", "\"")
            } else if token.chars().enumerate().all(|(index, character)| {
                character == '_'
                    || character.is_ascii_alphanumeric()
                        && (index > 0 || !character.is_ascii_digit())
            }) {
                token
            } else {
                return None;
            };
            (!identifier.is_empty() && !identifier.contains('\0')).then_some(identifier)
        })
        .collect()
}

pub(crate) fn logical_type(native: &str) -> String {
    let upper = native.to_ascii_uppercase();
    if upper.starts_with("DECIMAL") {
        return upper;
    }
    match upper.as_str() {
        "VARCHAR" | "STRING" | "JSON" => "TEXT",
        "BLOB" | "BYTEA" => "BINARY",
        "BOOLEAN" => "BOOLEAN",
        "DATE" => "DATE",
        "TIME" => "TIME",
        "TIMESTAMP" | "TIMESTAMP WITH TIME ZONE" => "DATETIME",
        "UUID" => "UUID",
        "TINYINT" | "SMALLINT" | "INTEGER" | "BIGINT" | "HUGEINT" | "UTINYINT" | "USMALLINT"
        | "UINTEGER" | "UBIGINT" | "UHUGEINT" => "INTEGER",
        "FLOAT" | "DOUBLE" => "REAL",
        _ => return native.to_owned(),
    }
    .into()
}
