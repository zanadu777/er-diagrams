use crate::ddl::{Validated, identifier_quoting::IdentifierQuoting};
use crate::diagram::{Table, models::Schema};
use crate::import::ImportPreview;
use sqlparser::tokenizer::{Token, Tokenizer};
use std::{collections::HashMap, path::Path};

pub fn create_and_verify(
    path: &Path,
    schema: &Schema,
    quoting: IdentifierQuoting,
) -> Result<(), String> {
    let script = super::script::generate(&Validated::new(schema, &super::DuckDb)?, quoting)?;
    let filename = path
        .file_name()
        .ok_or_else(|| format!("DuckDB target '{}' has no file name.", path.display()))?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let staging = tempfile::Builder::new()
        .prefix(".duckdb-create-")
        .tempdir_in(parent)
        .map_err(|error| {
            format!(
                "Could not create DuckDB staging directory in '{}': {error}",
                parent.display()
            )
        })?;
    let staged_path = staging.path().join(filename);
    let result = create_and_verify_staged(&staged_path, schema, &script).and_then(|()| {
        let mut wal = path.as_os_str().to_owned();
        wal.push(".wal");
        match std::fs::symlink_metadata(Path::new(&wal)) {
            Ok(_) => return Err(format!(
                "DuckDB target '{}' has an existing write-ahead log; choose another file.",
                path.display()
            )),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!(
                "Could not inspect the DuckDB target write-ahead log: {error}"
            )),
        }
        std::fs::hard_link(&staged_path, path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                format!("DuckDB target '{}' already exists; choose a new file.", path.display())
            } else {
                format!("Could not publish DuckDB target '{}' without overwriting an existing file: {error}", path.display())
            }
        })
    });
    match (result, staging.close()) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(error), Ok(())) => Err(error),
        (Ok(()), Err(error)) => Err(format!(
            "The database was created and verified, but its staging directory could not be removed: {error}"
        )),
        (Err(operation), Err(cleanup)) => Err(format!(
            "{operation}; additionally, the staging directory could not be removed: {cleanup}"
        )),
    }
}

fn create_and_verify_staged(path: &Path, schema: &Schema, script: &str) -> Result<(), String> {
    let connection = duckdb::Connection::open(path)
        .map_err(|error| format!("Could not initialize DuckDB target: {error}"))?;
    connection
        .execute_batch(script)
        .map_err(|error| format!("Could not write the model to DuckDB: {error}"))?;
    connection
        .execute_batch("CHECKPOINT")
        .map_err(|error| format!("Could not checkpoint the new DuckDB database: {error}"))?;
    drop(connection);
    let preview = super::import::infer_file(path)?;
    preview.require_complete()?;
    verify_schema(schema, &preview)?;
    let mut wal = path.as_os_str().to_owned();
    wal.push(".wal");
    match std::fs::metadata(Path::new(&wal)) {
        Ok(_) => Err(
            "DuckDB left a write-ahead log after checkpointing; the database was not published."
                .into(),
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "Could not inspect the DuckDB write-ahead log: {error}"
        )),
    }
}

fn verify_schema(schema: &Schema, preview: &ImportPreview) -> Result<(), String> {
    let validated = Validated::new(schema, &super::DuckDb)?;
    if schema
        .catalog
        .data_types
        .iter()
        .chain(&preview.catalog.data_types)
        .any(|item| {
            !item.unsupported.is_empty()
                || !item.nullable
                || !super::script::supported_alias_type(&item.base_type)
        })
    {
        return Err(
            "DuckDB round-trip verification cannot verify unsupported user-defined types.".into(),
        );
    }
    let signatures = |functions: &[crate::ddl::metadata::UserFunction]| {
        let mut signatures = std::collections::BTreeMap::new();
        for function in functions {
            let sql = super::script::constant_macro_definition(function).map_err(|error| {
                format!("DuckDB round-trip verification cannot verify functions or macros: {error}")
            })?;
            let signature = (function.kind.clone(), normalize_sql(sql)?);
            if signatures
                .insert((function.schema.clone(), function.name.clone()), signature)
                .is_some()
            {
                return Err(
                    "DuckDB round-trip verification found duplicate functions or macros."
                        .to_owned(),
                );
            }
        }
        Ok::<_, String>(signatures)
    };
    if signatures(&schema.functions)? != signatures(&preview.functions)? {
        return Err("DuckDB round-trip verification found different functions or macros.".into());
    }
    let mut expected_schemas = super::script::schema_names(schema)?;
    let mut actual_schemas = preview
        .catalog
        .schemas
        .iter()
        .map(|schema| schema.name.as_str())
        .collect::<Vec<_>>();
    expected_schemas.sort_unstable();
    actual_schemas.sort_unstable();
    if expected_schemas != actual_schemas {
        return Err(format!(
            "DuckDB round-trip verification found different schemas (expected {expected_schemas:?}, found {actual_schemas:?})."
        ));
    }
    let signature = |item: &crate::ddl::metadata::EnumTypeDefinition| {
        (item.schema.clone(), item.name.clone(), item.labels.clone())
    };
    let mut expected_enums = schema
        .catalog
        .enum_types
        .iter()
        .map(signature)
        .collect::<Vec<_>>();
    let mut actual_enums = preview
        .catalog
        .enum_types
        .iter()
        .map(signature)
        .collect::<Vec<_>>();
    expected_enums.sort();
    actual_enums.sort();
    if expected_enums != actual_enums {
        return Err("DuckDB round-trip verification found different enum types or labels.".into());
    }
    let alias_signature = |item: &crate::ddl::metadata::DataTypeDefinition| {
        (
            item.schema.clone(),
            item.name.clone(),
            normalize_type(&item.base_type),
        )
    };
    let mut expected_aliases = schema
        .catalog
        .data_types
        .iter()
        .map(alias_signature)
        .collect::<Vec<_>>();
    let mut actual_aliases = preview
        .catalog
        .data_types
        .iter()
        .map(alias_signature)
        .collect::<Vec<_>>();
    expected_aliases.sort();
    actual_aliases.sort();
    if expected_aliases != actual_aliases {
        return Err("DuckDB round-trip verification found different user-defined types.".into());
    }
    let mut expected = schema
        .tables
        .iter()
        .map(|table| (table.schema_name.as_deref().unwrap_or("main"), table.name.as_str()))
        .collect::<Vec<_>>();
    let mut actual = preview
        .tables
        .iter()
        .map(|table| (table.schema_name.as_deref().unwrap_or("main"), table.name.as_str()))
        .collect::<Vec<_>>();
    expected.sort_unstable();
    actual.sort_unstable();
    if expected != actual {
        return Err(format!(
            "DuckDB round-trip verification failed: tables differ (expected {expected:?}, found {actual:?})."
        ));
    }
    for table in &schema.tables {
        let actual_index = preview
            .tables
            .iter()
            .position(|candidate| candidate.name == table.name
                && candidate.schema_name.as_deref().unwrap_or("main")
                    == table.schema_name.as_deref().unwrap_or("main"))
            .ok_or_else(|| {
                format!(
                    "DuckDB round-trip verification lost table '{}'.",
                    table.name
                )
            })?;
        let imported = &preview.tables[actual_index];
        if imported.columns.len() != table.columns.len() {
            return Err(format!(
                "DuckDB round-trip verification found a different column count for '{}'.",
                table.name
            ));
        }
        for (expected_index, column) in table.columns.iter().enumerate() {
            let imported_index = imported
                .columns
                .iter()
                .position(|candidate| candidate.name == column.name)
                .ok_or_else(|| {
                    format!(
                        "DuckDB round-trip verification lost column '{}.{}'.",
                        table.name, column.name
                    )
                })?;
            if imported_index != expected_index {
                return Err(format!(
                    "DuckDB round-trip verification found a different column order for '{}'.",
                    table.name
                ));
            }
            let imported_column = &imported.columns[imported_index];
            let imported_type = &preview.native_types[actual_index][imported_index];
            if normalize_type(&column.data_type) != normalize_type(imported_type)
                || column.nullable != imported_column.nullable
                || column.primary_key != imported_column.primary_key
            {
                return Err(format!(
                    "DuckDB round-trip verification found different type or key metadata for '{}.{}'.",
                    table.name, column.name
                ));
            }
            verify_default(
                table,
                column,
                &preview.table_definitions[actual_index],
                &imported_column.name,
            )?;
        }
        verify_table_constraints(
            table,
            &preview.table_definitions[actual_index],
            validated
                .unique_keys
                .get(&table.id)
                .map(Vec::as_slice)
                .unwrap_or_default(),
        )?;
    }
    verify_relationships(&validated, preview)?;
    verify_views(schema, preview)?;
    verify_sequences(schema, preview)?;
    Ok(())
}

fn verify_default(
    table: &Table,
    column: &crate::diagram::Column,
    imported: &crate::ddl::metadata::TableDefinition,
    imported_name: &str,
) -> Result<(), String> {
    let source_extra = table.native.as_ref().and_then(|metadata| {
        metadata
            .original_columns
            .iter()
            .find(|saved| saved.id == column.id)
            .and_then(|saved| metadata.columns.get(&saved.name))
    });
    let source_default = source_extra
        .and_then(|metadata| metadata.default.as_ref())
        .map(|(_, expression)| normalize_sql(expression))
        .transpose()?;
    let target_extra = imported.columns.get(imported_name);
    let target_default = target_extra
        .and_then(|metadata| metadata.default.as_ref())
        .map(|(_, expression)| normalize_sql(expression))
        .transpose()?;
    let source_comment = source_extra.and_then(|metadata| metadata.comment.as_deref());
    let target_comment = target_extra.and_then(|metadata| metadata.comment.as_deref());
    let source_computed = source_extra.and_then(|metadata| metadata.computed.as_deref());
    let target_computed = target_extra.and_then(|metadata| metadata.computed.as_deref());
    let computed_matches = source_computed.map(normalize_sql).transpose()?
        == target_computed.map(normalize_sql).transpose()?
        && source_extra.is_some_and(|metadata| metadata.persisted)
            == target_extra.is_some_and(|metadata| metadata.persisted);
    if source_default != target_default || source_comment != target_comment || !computed_matches {
        return Err(format!(
            "DuckDB round-trip verification found different column metadata for '{}.{}'.",
            table.name, column.name
        ));
    }
    Ok(())
}

fn verify_table_constraints(
    source: &Table,
    target: &crate::ddl::metadata::TableDefinition,
    generated_unique_keys: &[Vec<u64>],
) -> Result<(), String> {
    let source_metadata = source.native.as_ref();
    let expected_primary = super::script::primary_columns(source)
        .into_iter()
        .map(|column| column.name.as_str())
        .collect::<Vec<_>>();
    let actual_primary = target
        .indexes
        .iter()
        .find(|index| index.primary && index.constraint)
        .map(|index| {
            index
                .columns
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if expected_primary != actual_primary {
        return Err(format!(
            "DuckDB round-trip verification found a different primary-key column order on '{}'.",
            source.name
        ));
    }
    if source_metadata.and_then(|metadata| metadata.comment.as_deref()) != target.comment.as_deref()
    {
        return Err(format!(
            "DuckDB round-trip verification found a different table comment on '{}'.",
            source.name
        ));
    }
    let mut source_checks = source_metadata
        .into_iter()
        .flat_map(|metadata| &metadata.checks)
        .map(|check| normalize_sql(&check.expression))
        .collect::<Result<Vec<_>, _>>()?;
    let mut target_checks = target
        .checks
        .iter()
        .map(|check| normalize_sql(&check.expression))
        .collect::<Result<Vec<_>, _>>()?;
    source_checks.sort();
    target_checks.sort();
    if source_checks != target_checks {
        return Err(format!(
            "DuckDB round-trip verification found different CHECK constraints on '{}'.",
            source.name
        ));
    }
    let signature = |index: &crate::ddl::metadata::IndexDefinition, columns| {
        Ok::<_, String>((
            index.name.clone(),
            index.unique,
            columns,
            index
                .custom
                .then_some(index.definition.as_deref())
                .flatten()
                .map(normalize_sql)
                .transpose()?,
        ))
    };
    let mut source_indexes = source_metadata
        .into_iter()
        .flat_map(|metadata| &metadata.indexes)
        .filter(|index| !index.primary && !index.constraint)
        .map(|index| {
            let columns = index
                .columns
                .iter()
                .map(|(name, descending)| {
                    let column = super::script::index_column(source, name)?;
                    Ok((column.name.clone(), *descending))
                })
                .collect::<Result<Vec<_>, String>>()?;
            signature(index, columns)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut target_indexes = target
        .indexes
        .iter()
        .filter(|index| !index.primary && !index.constraint)
        .map(|index| signature(index, index.columns.clone()))
        .collect::<Result<Vec<_>, _>>()?;
    source_indexes.sort();
    target_indexes.sort();
    if source_indexes != target_indexes {
        return Err(format!(
            "DuckDB round-trip verification found different indexes on '{}'.",
            source.name
        ));
    }
    let mut source_unique = source_metadata
        .into_iter()
        .flat_map(|metadata| &metadata.indexes)
        .filter(|index| index.constraint && index.unique && !index.primary)
        .map(|index| {
            index
                .columns
                .iter()
                .map(|(name, descending)| {
                    let column = crate::ddl::metadata::current_column(source, name)?;
                    Ok((column.name.clone(), *descending))
                })
                .collect::<Result<Vec<_>, String>>()
        })
        .collect::<Result<Vec<_>, _>>()?;
    for key in generated_unique_keys {
        let columns = key
            .iter()
            .map(|id| {
                source
                    .columns
                    .iter()
                    .find(|column| column.id == *id)
                    .map(|column| (column.name.clone(), false))
                    .ok_or_else(|| {
                        format!(
                            "DuckDB round-trip verification lost a key column on '{}'.",
                            source.name
                        )
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        if !source_unique.contains(&columns) {
            source_unique.push(columns);
        }
    }
    let mut target_unique = target
        .indexes
        .iter()
        .filter(|index| index.constraint && index.unique && !index.primary)
        .map(|index| index.columns.clone())
        .collect::<Vec<_>>();
    source_unique.sort();
    target_unique.sort();
    if source_unique != target_unique {
        return Err(format!(
            "DuckDB round-trip verification found different UNIQUE constraints on '{}'.",
            source.name
        ));
    }
    Ok(())
}

type TableIdentity = (String, String);
type RelationshipPart = (TableIdentity, String, TableIdentity, String);

fn table_identity(schema: Option<&str>, name: &str) -> TableIdentity {
    (schema.unwrap_or("main").to_owned(), name.to_owned())
}

fn verify_relationships(model: &Validated<'_>, preview: &ImportPreview) -> Result<(), String> {
    let mut source = model
        .foreign_keys
        .iter()
        .map(|group| {
            group
                .iter()
                .map(|link| {
                    let (child, from, parent, to) = model.resolve(link);
                    (
                        table_identity(child.schema_name.as_deref(), &child.name),
                        from.name.clone(),
                        table_identity(parent.schema_name.as_deref(), &parent.name),
                        to.name.clone(),
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let mut groups: HashMap<(usize, &str), Vec<(usize, usize, RelationshipPart)>> = HashMap::new();
    let mut target = Vec::new();
    for link in &preview.links {
        let child = preview
            .tables
            .get(link.child)
            .ok_or("Imported relationship source table is missing.")?;
        let parent = preview
            .tables
            .get(link.parent)
            .ok_or("Imported relationship target table is missing.")?;
        let from = child
            .columns
            .get(link.foreign_key)
            .ok_or("Imported relationship source column is missing.")?;
        let to = parent
            .columns
            .get(link.primary_key)
            .ok_or("Imported relationship target column is missing.")?;
        let part = (
            table_identity(child.schema_name.as_deref(), &child.name),
            from.name.clone(),
            table_identity(parent.schema_name.as_deref(), &parent.name),
            to.name.clone(),
        );
        if let Some(metadata) = &link.foreign_key_group {
            groups
                .entry((link.child, &metadata.group))
                .or_default()
                .push((metadata.ordinal, metadata.count, part));
        } else {
            target.push(vec![part]);
        }
    }
    for ((_, name), mut group) in groups {
        group.sort_by_key(|(ordinal, _, _)| *ordinal);
        if group
            .iter()
            .enumerate()
            .any(|(ordinal, (actual, count, part))| {
                *actual != ordinal || *count != group.len() || part.2 != group[0].2.2
            })
        {
            return Err(format!(
                "DuckDB round-trip verification found incomplete or inconsistent foreign-key metadata for '{name}'."
            ));
        }
        target.push(group.into_iter().map(|(_, _, part)| part).collect());
    }
    source.sort();
    target.sort();
    if source != target {
        return Err(
            "DuckDB round-trip verification found different foreign-key relationships or column groupings.".into(),
        );
    }
    Ok(())
}

#[cfg(feature = "test-support")]
pub fn verify_schema_for_test(schema: &Schema, preview: &ImportPreview) -> Result<(), String> {
    verify_schema(schema, preview)
}

fn verify_views(schema: &Schema, preview: &ImportPreview) -> Result<(), String> {
    let mut source = schema
        .views
        .iter()
        .map(|view| {
            Ok::<_, String>((
                view.schema_name.as_deref().unwrap_or("main"),
                view.name.as_str(),
                view.definition.as_deref().map(normalize_sql).transpose()?,
            ))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut target = preview
        .views
        .iter()
        .map(|view| {
            Ok::<_, String>((
                view.schema_name.as_deref().unwrap_or("main"),
                view.name.as_str(),
                view.definition.as_deref().map(normalize_sql).transpose()?,
            ))
        })
        .collect::<Result<Vec<_>, _>>()?;
    source.sort();
    target.sort();
    if source != target {
        return Err(
            "DuckDB round-trip verification found different views or view definitions.".into(),
        );
    }
    Ok(())
}

fn verify_sequences(schema: &Schema, preview: &ImportPreview) -> Result<(), String> {
    let mut expected = schema
        .sequences
        .iter()
        .map(|sequence| {
            let start = super::script::sequence_next_value(sequence)?;
            Ok((
                (sequence.schema.clone(), sequence.name.clone()),
                start,
                sequence.increment.clone(),
                sequence.minimum.clone(),
                sequence.maximum.clone(),
                sequence.cycle,
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut actual = preview
        .sequences
        .iter()
        .map(|sequence| {
            Ok((
                (sequence.schema.clone(), sequence.name.clone()),
                super::script::sequence_next_value(sequence)?,
                sequence.increment.clone(),
                sequence.minimum.clone(),
                sequence.maximum.clone(),
                sequence.cycle,
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    expected.sort();
    actual.sort();
    if expected != actual {
        return Err(
            "DuckDB round-trip verification found different sequence definitions or next values."
                .into(),
        );
    }
    Ok(())
}

fn normalize_type(value: &str) -> String {
    let upper = normalize_type_tokens(value.trim());
    match upper.as_str() {
        "INT" | "INT4" | "SIGNED" => "INTEGER".into(),
        "INT8" | "LONG" => "BIGINT".into(),
        "INT2" | "SHORT" => "SMALLINT".into(),
        "STRING" | "TEXT" => "VARCHAR".into(),
        _ => upper,
    }
}

fn normalize_sql(value: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Tokenizer::new(&sqlparser::dialect::DuckDbDialect {}, value)
        .tokenize()
        .map_err(|error| {
            format!("DuckDB round-trip verification could not tokenize stored SQL: {error}")
        })?;
    tokens.retain(|token| !matches!(token, Token::Whitespace(_)));
    if tokens.last() == Some(&Token::SemiColon) {
        tokens.pop();
    }
    Ok(tokens)
}

fn normalize_type_tokens(value: &str) -> String {
    let mut result = String::new();
    let mut chars = value.chars().peekable();
    let mut pending_space = false;
    while let Some(ch) = chars.next() {
        if ch.is_whitespace() {
            pending_space = !result.is_empty();
            continue;
        }
        if pending_space {
            result.push(' ');
            pending_space = false;
        }
        if ch == '\'' || ch == '"' {
            result.push(ch);
            while let Some(inner) = chars.next() {
                result.push(inner);
                if inner == ch {
                    if chars.peek() == Some(&ch) {
                        result.push(chars.next().expect("peeked quote"));
                    } else {
                        break;
                    }
                }
            }
        } else {
            result.push(ch.to_ascii_uppercase());
        }
    }
    result
}
