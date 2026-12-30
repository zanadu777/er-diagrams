use super::metadata_connection::{Connection, Row, Rows};
use crate::import::{
    ImportPreview,
    csv::{InferredColumn, InferredTable},
    json::JsonColumn,
    layout::Layout,
    plan::{InferredForeignKeyPart, InferredLink},
};
use std::collections::BTreeMap;
use std::path::Path;

pub fn infer_file(path: &Path) -> Result<ImportPreview, String> {
    super::runtime()?.block_on(async {
        let connection = super::open(path).await?;
        read(&connection).await
    })
}

pub(crate) async fn read(connection: &impl Connection) -> Result<ImportPreview, String> {
    connection
        .execute("BEGIN")
        .await
        .map_err(|error| error.to_string())?;
    let result = read_snapshot(connection).await;
    let rollback = connection.execute("ROLLBACK").await;
    match (result, rollback) {
        (Ok(preview), Ok(())) => Ok(preview),
        (Err(error), Ok(())) => Err(error),
        (Ok(_), Err(error)) => Err(format!(
            "Could not close Turso metadata transaction: {error}"
        )),
        (Err(error), Err(rollback)) => Err(format!(
            "{error}; could not close Turso metadata transaction: {rollback}"
        )),
    }
}

async fn read_snapshot(connection: &impl Connection) -> Result<ImportPreview, String> {
    let mut table_list = connection
        .query("PRAGMA table_list")
        .await
        .map_err(|error| format!("Could not read Turso table options: {error}"))?;
    let mut table_options = BTreeMap::new();
    while let Some(row) = table_list.next().await.map_err(|error| error.to_string())? {
        let schema = row.get::<String>(0).map_err(|error| error.to_string())?;
        if schema != "main" {
            continue;
        }
        let name = row.get::<String>(1).map_err(|error| error.to_string())?;
        let without_rowid = row.get::<i64>(4).map_err(|error| error.to_string())?;
        let strict = row.get::<i64>(5).map_err(|error| error.to_string())?;
        if !matches!(without_rowid, 0 | 1) || !matches!(strict, 0 | 1) {
            return Err(format!("Invalid table options for Turso table '{name}'."));
        }
        table_options.insert(name, (without_rowid == 1, strict == 1));
    }
    drop(table_list);
    let mut objects = connection.query(
        "SELECT name, type, sql, tbl_name FROM sqlite_schema WHERE name NOT LIKE 'sqlite\\_%' ESCAPE '\\' ORDER BY name"
    ).await.map_err(|error| format!("Could not read Turso schema: {error}"))?;
    let mut definitions = Vec::new();
    while let Some(row) = objects.next().await.map_err(|error| error.to_string())? {
        definitions.push((
            row.get::<String>(0).map_err(|error| error.to_string())?,
            row.get::<String>(1).map_err(|error| error.to_string())?,
            row.get::<Option<String>>(2)
                .map_err(|error| error.to_string())?,
            row.get::<String>(3).map_err(|error| error.to_string())?,
        ));
    }
    drop(objects);
    let mut tables = Vec::new();
    let mut native_types = Vec::new();
    let mut table_definitions = Vec::new();
    let mut views = Vec::new();
    let mut warnings = Vec::new();
    let mut primary_keys = Vec::new();
    let mut index_definitions = BTreeMap::new();
    let mut triggers = Vec::new();
    for (name, kind, sql, owner) in definitions {
        match kind.as_str() {
            "table" => {
                let (without_rowid, strict) = table_options
                    .get(&name)
                    .copied()
                    .ok_or_else(|| format!("Could not read options for Turso table '{name}'."))?;
                if sql.as_deref().is_some_and(|sql| {
                    sql.trim_start()
                        .to_ascii_uppercase()
                        .starts_with("CREATE VIRTUAL")
                }) {
                    return Err(format!("Turso virtual table '{name}' is not supported."));
                }
                let pragma = format!("PRAGMA table_xinfo({})", super::sqlite_quote(&name));
                let mut rows = connection
                    .query(&pragma)
                    .await
                    .map_err(|error| format!("Could not read columns of '{name}': {error}"))?;
                let mut columns = Vec::new();
                let mut types = Vec::new();
                let mut keys = Vec::new();
                let mut column_metadata = BTreeMap::new();
                let mut generated = BTreeMap::new();
                while let Some(row) = rows.next().await.map_err(|error| error.to_string())? {
                    let column_name = row.get::<String>(1).map_err(|error| error.to_string())?;
                    let native = row.get::<String>(2).map_err(|error| error.to_string())?;
                    let not_null = row.get::<i64>(3).map_err(|error| error.to_string())? != 0;
                    let default = row
                        .get::<Option<String>>(4)
                        .map_err(|error| error.to_string())?;
                    let primary = row.get::<i64>(5).map_err(|error| error.to_string())?;
                    let hidden = row.get::<i64>(6).map_err(|error| error.to_string())?;
                    match hidden {
                        0 => {}
                        1 => {
                            warnings.push(format!(
                                "Hidden Turso column '{name}.{column_name}' was not imported."
                            ));
                            continue;
                        }
                        2 | 3 => {
                            generated.insert(column_name.clone(), hidden == 3);
                        }
                        _ => {
                            return Err(format!(
                                "Unknown column kind {hidden} for '{name}.{column_name}'."
                            ));
                        }
                    }
                    if primary < 0 {
                        return Err(format!(
                            "Invalid primary key position in Turso table '{name}'."
                        ));
                    }
                    if primary > 0 {
                        keys.push((primary, columns.len()));
                    }
                    let (data_type, length) = crate::dbms::sqlite::import::logical_type(&native);
                    types.push(if native.trim().is_empty() {
                        "BINARY".into()
                    } else {
                        native
                    });
                    if default.is_some() || (primary > 0 && !not_null) {
                        column_metadata.insert(
                            column_name.clone(),
                            crate::ddl::metadata::ColumnDefinition {
                                default: default
                                    .map(|value| (format!("DF_{name}_{column_name}"), value)),
                                nullable_key: primary > 0 && !not_null,
                                ..Default::default()
                            },
                        );
                    }
                    columns.push(InferredColumn {
                        name: column_name,
                        data_type,
                        length,
                        nullable: !not_null && primary == 0,
                        primary_key: primary > 0,
                        json: JsonColumn::default(),
                    });
                }
                keys.sort_unstable();
                primary_keys.push(keys.into_iter().map(|(_, index)| index).collect::<Vec<_>>());
                let mut checks = Vec::new();
                let unsupported = Vec::new();
                if let Some(parsed) = sql
                    .as_deref()
                    .and_then(crate::dbms::sqlite::import::metadata::parse::create_table)
                {
                    if parsed.conflict_clauses {
                        warnings.push(format!(
                            "Turso table '{name}' contains ON CONFLICT clauses; their declarations are preserved in the stored table definition."
                        ));
                    }
                    for column in parsed.columns {
                        if let Some(imported) = columns
                            .iter()
                            .find(|entry| entry.name.eq_ignore_ascii_case(&column.name))
                        {
                            let extra = column_metadata
                                .entry(imported.name.clone())
                                .or_insert_with(crate::ddl::metadata::ColumnDefinition::default);
                            extra.collation = column.collation;
                            if let Some(persisted) = generated.remove(&imported.name) {
                                extra.computed = Some(column.generated.ok_or_else(|| format!(
                                    "Could not read the expression for generated Turso column '{name}.{}'.", column.name
                                ))?);
                                extra.persisted = persisted;
                            } else if column.generated.is_some() {
                                return Err(format!(
                                    "Turso metadata disagrees about generated column '{name}.{}'.",
                                    column.name
                                ));
                            }
                            if column.autoincrement {
                                extra.identity = Some("AUTOINCREMENT".into());
                            }
                        } else {
                            warnings.push(format!(
                                "Turso column '{name}.{}' was not imported.",
                                column.name
                            ));
                        }
                    }
                    for (index, (declared, expression)) in parsed.checks.into_iter().enumerate() {
                        checks.push(crate::ddl::metadata::CheckDefinition {
                            name: declared
                                .clone()
                                .unwrap_or_else(|| format!("CK_{name}_{}", index + 1)),
                            expression,
                            unnamed: declared.is_none(),
                            ..Default::default()
                        });
                    }
                } else {
                    warnings.push(format!("Turso table '{name}' definition could not be inspected for omitted columns."));
                }
                if !generated.is_empty() {
                    return Err(format!(
                        "Could not read generated-column expressions for Turso table '{name}'."
                    ));
                }
                if columns.is_empty() {
                    return Err(format!(
                        "No columns could be read for Turso table '{name}'."
                    ));
                }
                native_types.push(types);
                table_definitions.push(crate::ddl::metadata::TableDefinition {
                    original_name: name.clone(),
                    dialect: "turso".into(),
                    definition: sql,
                    columns: column_metadata,
                    checks,
                    storage: [(without_rowid, "WITHOUT ROWID"), (strict, "STRICT")]
                        .into_iter()
                        .filter_map(|(enabled, option)| enabled.then_some(option))
                        .collect::<Vec<_>>()
                        .join(", "),
                    unsupported,
                    ..Default::default()
                });
                tables.push(InferredTable {
                    name,
                    schema_name: None,
                    layout: Layout::default(),
                    json_table_prefix: None,
                    columns,
                    rows: 0,
                });
            }
            "index" => {
                index_definitions.insert(name, sql);
            }
            "trigger" => triggers.push((name, owner, sql)),
            "view" => views.push(crate::diagram::models::DatabaseView {
                name,
                schema_name: None,
                definition: sql,
                postgres_materialized: None,
                sql_server: None,
                triggers: Vec::new(),
            }),
            _ => warnings.push(format!("Turso {kind} '{name}' was not imported.")),
        }
    }
    if tables.is_empty() {
        return Err("The database contains no user tables.".into());
    }
    for (name, owner, sql) in triggers {
        if let Some(index) = tables
            .iter()
            .position(|table| table.name.eq_ignore_ascii_case(&owner))
        {
            if sql.is_none() {
                warnings.push(format!(
                    "Definition of Turso trigger '{name}' is unavailable."
                ));
            }
            table_definitions[index]
                .triggers
                .push(crate::ddl::metadata::TriggerDefinition {
                    schema: "main".into(),
                    name,
                    sql,
                    ..Default::default()
                });
        } else {
            warnings.push(format!(
                "Turso trigger '{name}' on '{owner}' was not imported."
            ));
        }
    }
    let mut unique_keys = Vec::new();
    for (index, table) in tables.iter().enumerate() {
        let parsed = table_definitions[index]
            .definition
            .as_deref()
            .and_then(crate::dbms::sqlite::import::metadata::parse::create_table);
        let (indexes, unique) = super::indexes::read(
            connection,
            table,
            &primary_keys[index],
            parsed.as_ref(),
            &index_definitions,
            &mut warnings,
        )
        .await?;
        table_definitions[index].indexes = indexes;
        unique_keys.push(unique);
    }
    let mut links = Vec::new();
    for (child, table) in tables.iter().enumerate() {
        let parsed = table_definitions[child]
            .definition
            .as_deref()
            .and_then(crate::dbms::sqlite::import::metadata::parse::create_table);
        let mut used_references = Vec::new();
        let pragma = format!(
            "PRAGMA foreign_key_list({})",
            super::sqlite_quote(&table.name)
        );
        let mut rows = connection
            .query(&pragma)
            .await
            .map_err(|error| format!("Could not read foreign keys of '{}': {error}", table.name))?;
        let mut groups =
            BTreeMap::<i64, Vec<(usize, String, String, Option<String>, String, String)>>::new();
        while let Some(row) = rows.next().await.map_err(|error| error.to_string())? {
            let id = row.get::<i64>(0).map_err(|error| error.to_string())?;
            let sequence = row.get::<i64>(1).map_err(|error| error.to_string())?;
            let sequence = usize::try_from(sequence)
                .map_err(|_| format!("Invalid foreign key sequence on '{}'.", table.name))?;
            groups.entry(id).or_default().push((
                sequence,
                row.get::<String>(2).map_err(|error| error.to_string())?,
                row.get::<String>(3).map_err(|error| error.to_string())?,
                row.get::<Option<String>>(4)
                    .map_err(|error| error.to_string())?,
                row.get::<String>(5).map_err(|error| error.to_string())?,
                row.get::<String>(6).map_err(|error| error.to_string())?,
            ));
        }
        for (id, mut parts) in groups {
            parts.sort_by_key(|part| part.0);
            let count = parts.len();
            let parent = tables
                .iter()
                .position(|candidate| candidate.name.eq_ignore_ascii_case(&parts[0].1))
                .ok_or_else(|| {
                    format!(
                        "Table '{}' references missing table '{}'.",
                        table.name, parts[0].1
                    )
                })?;
            if parts
                .iter()
                .any(|part| !part.1.eq_ignore_ascii_case(&parts[0].1))
            {
                return Err(format!(
                    "Foreign key {id} on '{}' has inconsistent targets.",
                    table.name
                ));
            }
            if parts.iter().any(|part| part.3.is_none()) && count != primary_keys[parent].len() {
                return Err(format!(
                    "Foreign key {id} on '{}' does not match the target primary key.",
                    table.name
                ));
            }
            let mut resolved = Vec::new();
            for (position, (sequence, _, from, to, update, delete)) in parts.iter().enumerate() {
                if *sequence != position {
                    return Err(format!(
                        "Foreign key {id} on '{}' has an invalid column sequence.",
                        table.name
                    ));
                }
                let source = table
                    .columns
                    .iter()
                    .position(|column| column.name.eq_ignore_ascii_case(from))
                    .ok_or_else(|| {
                        format!(
                            "Foreign key {id} on '{}' references missing column '{from}'.",
                            table.name
                        )
                    })?;
                let target = match to {
                    Some(to) => tables[parent]
                        .columns
                        .iter()
                        .position(|column| column.name.eq_ignore_ascii_case(to)),
                    None => primary_keys[parent].get(*sequence).copied(),
                }
                .ok_or_else(|| {
                    format!(
                        "Foreign key {id} on '{}' references a missing target column.",
                        table.name
                    )
                })?;
                if update != &parts[0].4 || delete != &parts[0].5 {
                    return Err(format!(
                        "Foreign key {id} on '{}' has inconsistent actions.",
                        table.name
                    ));
                }
                resolved.push((source, target));
            }
            let mut targets = resolved
                .iter()
                .map(|(_, target)| *target)
                .collect::<Vec<_>>();
            targets.sort_unstable();
            let mut primary = primary_keys[parent].clone();
            primary.sort_unstable();
            let is_primary = !primary.is_empty() && targets == primary;
            let is_unique = unique_keys[parent].iter().any(|key| {
                let mut key = key.clone();
                key.sort_unstable();
                !key.is_empty() && key == targets
            });
            let valid_target = is_primary || is_unique;
            if !valid_target {
                warnings.push(format!("Turso foreign key {id} on '{}' targets a non-primary key; its constraint metadata was not imported.", table.name));
                if !parts[0].4.eq_ignore_ascii_case("NO ACTION")
                    || !parts[0].5.eq_ignore_ascii_case("NO ACTION")
                {
                    warnings.push(format!(
                        "Turso foreign key actions for '{}' were not imported.",
                        table.name
                    ));
                }
            } else {
                let matching =
                    parsed
                        .as_ref()
                        .map(|parsed| {
                            parsed
                                .references
                                .iter()
                                .enumerate()
                                .filter(|(index, reference)| {
                                    !used_references.contains(index)
                                        && reference.table.eq_ignore_ascii_case(&parts[0].1)
                                        && reference.columns.len() == count
                                        && reference.columns.iter().zip(&parts).all(
                                            |(column, part)| column.eq_ignore_ascii_case(&part.2),
                                        )
                                        && (reference.targets.is_empty()
                                            && parts.iter().all(|part| part.3.is_none())
                                            || reference.targets.len() == count
                                                && reference.targets.iter().zip(&parts).all(
                                                    |(target, part)| {
                                                        part.3.as_ref().is_some_and(|name| {
                                                            target.eq_ignore_ascii_case(name)
                                                        })
                                                    },
                                                ))
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                let reference = if matching.len() == 1 {
                    used_references.push(matching[0].0);
                    Some(matching[0].1)
                } else {
                    warnings.push(format!("Turso foreign key {id} on '{}' could not be matched unambiguously to its declaration.", table.name));
                    None
                };
                if let Some(reference) = reference {
                    let declared = reference.name.clone();
                    table_definitions[child].foreign_keys.insert(
                        format!("{child}:{id}"),
                        crate::ddl::metadata::ForeignKeyDefinition {
                            name: declared
                                .clone()
                                .unwrap_or_else(|| format!("FK_{}_{id}", table.name)),
                            delete_action: parts[0].5.replace(' ', "_"),
                            update_action: parts[0].4.replace(' ', "_"),
                            deferrable: reference.deferrable.clone(),
                            default_target: reference.targets.is_empty(),
                            unnamed: declared.is_none(),
                            ..Default::default()
                        },
                    );
                }
            }
            for (ordinal, (foreign_key, primary_key)) in resolved.into_iter().enumerate() {
                links.push(InferredLink {
                    child,
                    parent,
                    foreign_key,
                    primary_key,
                    foreign_key_group: valid_target.then(|| InferredForeignKeyPart {
                        group: format!("{child}:{id}"),
                        ordinal,
                        count,
                    }),
                });
            }
        }
    }
    if !warnings.is_empty() {
        for definition in &mut table_definitions {
            definition.unsupported.push(
                "Import warnings indicate omitted or ambiguous schema metadata".into(),
            );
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
        views,
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        layout: Layout::default(),
    })
}
