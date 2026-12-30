use crate::import::{
    ImportPreview,
    csv::{InferredColumn, InferredTable},
    json::JsonColumn,
    layout::Layout,
    plan::{InferredForeignKeyPart, InferredLink},
};
use crate::vault::Profile;
use rsfbclient::Queryable;

type FirebirdFunctionArgument = (
    String,
    Option<String>,
    Option<i32>,
    Option<i32>,
    Option<i32>,
    Option<i32>,
    Option<i32>,
    Option<i32>,
    Option<i32>,
    Option<i32>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<i32>,
    Option<i32>,
    Option<String>,
    Option<i32>,
    Option<i32>,
);

type FirebirdFunctionAttributes = (
    Option<i32>,
    Option<String>,
    Option<String>,
    Option<i32>,
    Option<i32>,
    Option<String>,
    Option<i32>,
);

pub fn read(
    source: &crate::diagram::models::DatabaseSource,
    profile: Option<&Profile>,
) -> Result<ImportPreview, String> {
    let mut connection = super::query::connect_source(source, profile)?;
    let (character_set, collation): (String, String) = connection.query_first(
        "SELECT TRIM(COALESCE(d.RDB$CHARACTER_SET_NAME, 'NONE')), TRIM(cs.RDB$DEFAULT_COLLATE_NAME) \
         FROM RDB$DATABASE d JOIN RDB$CHARACTER_SETS cs \
         ON cs.RDB$CHARACTER_SET_NAME=COALESCE(d.RDB$CHARACTER_SET_NAME, 'NONE')", (),
    ).map_err(|error| format!("Could not read Firebird database character set and collation: {error}"))?
        .ok_or("Firebird database character set or default collation is missing.")?;
    let database_properties = [
        ("character_set".into(), character_set),
        ("collation".into(), collation),
    ].into_iter().collect();
    let identity_column: Option<(i64,)> = connection
        .query_first(
            "SELECT COUNT(*) FROM RDB$RELATION_FIELDS WHERE RDB$RELATION_NAME='RDB$RELATION_FIELDS' AND RDB$FIELD_NAME='RDB$IDENTITY_TYPE'",
            (),
        )
        .map_err(|e| format!("Could not inspect Firebird catalog version: {e}"))?;
    let supports_identity = identity_column.is_some_and(|(count,)| count > 0);
    let dimension_rows: Vec<(String, i32, Option<i32>, Option<i32>)> = connection
        .query(
            "SELECT TRIM(RDB$FIELD_NAME), RDB$DIMENSION, RDB$LOWER_BOUND, RDB$UPPER_BOUND FROM RDB$FIELD_DIMENSIONS ORDER BY RDB$FIELD_NAME, RDB$DIMENSION",
            (),
        )
        .map_err(|error| format!("Could not read Firebird array dimensions: {error}"))?;
    let mut array_bounds =
        std::collections::HashMap::<String, Vec<(i32, Option<i32>, Option<i32>)>>::new();
    for (name, dimension, lower, upper) in dimension_rows {
        array_bounds
            .entry(name)
            .or_default()
            .push((dimension, lower, upper));
    }
    let mut warnings = Vec::new();
    let collation_rows: Vec<(String, Option<String>, Option<String>, Option<i32>, Option<String>)> = connection
        .query(
            "SELECT TRIM(c.RDB$COLLATION_NAME), TRIM(cs.RDB$CHARACTER_SET_NAME), TRIM(TRAILING FROM c.RDB$BASE_COLLATION_NAME), c.RDB$COLLATION_ATTRIBUTES, c.RDB$SPECIFIC_ATTRIBUTES FROM RDB$COLLATIONS c LEFT JOIN RDB$CHARACTER_SETS cs ON cs.RDB$CHARACTER_SET_ID=c.RDB$CHARACTER_SET_ID WHERE COALESCE(c.RDB$SYSTEM_FLAG,0)=0 ORDER BY c.RDB$COLLATION_NAME",
            (),
        )
        .map_err(|error| format!("Could not read Firebird collations: {error}"))?;
    let collations: Vec<_> = collation_rows
        .into_iter()
        .map(
            |(name, character_set, external_name, attributes, specific_attributes)| {
                let collation = crate::ddl::metadata::CollationDefinition {
                    name,
                    character_set,
                    external_name,
                    attributes,
                    specific_attributes,
                };
                if super::script::collation_statement(&collation).is_err() {
                    warnings.push(format!(
                        "Firebird custom collation '{}' has incomplete or invalid metadata.",
                        collation.name
                    ));
                }
                collation
            },
        )
        .collect();
    let valid_collations = collations
        .iter()
        .filter(|collation| super::script::collation_statement(collation).is_ok())
        .map(|collation| collation.name.clone())
        .collect::<std::collections::HashSet<_>>();
    let domain_rows: Vec<(
        String,
        i32,
        i32,
        i32,
        i32,
        i32,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<i32>,
        i32,
        i32,
        Option<i32>,
        i32,
        i32,
        Option<i32>,
    )> = connection
        .query(
            "SELECT TRIM(f.RDB$FIELD_NAME), f.RDB$FIELD_TYPE, COALESCE(f.RDB$FIELD_SUB_TYPE,0), COALESCE(f.RDB$FIELD_SCALE,0), COALESCE(f.RDB$FIELD_PRECISION,0), COALESCE(f.RDB$CHARACTER_LENGTH,f.RDB$FIELD_LENGTH), f.RDB$DEFAULT_SOURCE, f.RDB$VALIDATION_SOURCE, TRIM(cs.RDB$CHARACTER_SET_NAME), TRIM(coll.RDB$COLLATION_NAME), coll.RDB$SYSTEM_FLAG, COALESCE(f.RDB$COLLATION_ID,0), COALESCE(f.RDB$DIMENSIONS,0), f.RDB$NULL_FLAG, CASE WHEN f.RDB$DEFAULT_VALUE IS NULL THEN 0 ELSE 1 END, CASE WHEN f.RDB$VALIDATION_BLR IS NULL THEN 0 ELSE 1 END, f.RDB$SEGMENT_LENGTH FROM RDB$FIELDS f LEFT JOIN RDB$CHARACTER_SETS cs ON cs.RDB$CHARACTER_SET_ID=f.RDB$CHARACTER_SET_ID LEFT JOIN RDB$COLLATIONS coll ON coll.RDB$CHARACTER_SET_ID=f.RDB$CHARACTER_SET_ID AND coll.RDB$COLLATION_ID=f.RDB$COLLATION_ID WHERE COALESCE(f.RDB$SYSTEM_FLAG,0)=0 AND f.RDB$FIELD_NAME NOT LIKE 'RDB$%' ORDER BY f.RDB$FIELD_NAME",
            (),
        )
        .map_err(|e| format!("Could not read Firebird domains: {e}"))?;
    let mut domains = Vec::new();
    for (
        name,
        field_type,
        subtype,
        scale,
        precision,
        length,
        default_source,
        validation_source,
        character_set,
        collation,
        collation_system_flag,
        collation_id,
        dimensions,
        not_null,
        has_default,
        has_validation,
        segment_length,
    ) in domain_rows
    {
        let (mut base_type, _, _) = column_type(
            field_type,
            subtype,
            scale,
            precision,
            length,
            segment_length,
        )
        .map_err(|error| {
            format!("Firebird domain '{name}' has an unsupported base type: {error}")
        })?;
        let mut unsupported = Vec::new();
        if dimensions != 0 || array_bounds.contains_key(&name) {
            match array_declaration(dimensions, array_bounds.get(&name)) {
                Ok(bounds) => base_type.push_str(&bounds),
                Err(error) => unsupported.push(error),
            }
        }
        if matches!(field_type, 14 | 37) || (field_type == 261 && subtype == 1) {
            if let Some(character_set) = character_set {
                base_type.push_str(&format!(
                    " CHARACTER SET {}",
                    quote_catalog_identifier(&character_set)
                ));
            }
        }
        let mut domain_collation = None;
        if collation_id != 0 {
            if let Some(collation) = collation {
                if collation_system_flag == Some(1)
                    || (collation_system_flag == Some(0) && valid_collations.contains(&collation))
                {
                    domain_collation = Some(collation);
                } else {
                    unsupported.push(format!(
                        "collation '{collation}' has unavailable or unsupported metadata"
                    ));
                }
            } else {
                unsupported.push("collation metadata is unavailable".into());
            }
        }
        if (has_default != 0 && default_source.is_none())
            || (has_default == 0 && default_source.is_some())
        {
            unsupported.push("domain default source is unavailable or inconsistent".into());
        }
        if (has_validation != 0 && validation_source.is_none())
            || (has_validation == 0 && validation_source.is_some())
        {
            unsupported.push("domain validation source is unavailable or inconsistent".into());
        }
        let mut checks = Vec::new();
        if let Some(source) = validation_source {
            if let Some(expression) = check_expression(&source) {
                checks.push((String::new(), expression));
            } else {
                unsupported.push("domain validation source is empty or unusable".into());
            }
        }
        let default = default_source.and_then(|source| {
            let expression = default_expression(&source);
            if expression.is_empty() {
                unsupported.push("domain default source is empty or unusable".into());
                None
            } else {
                Some(expression.to_owned())
            }
        });
        if !unsupported.is_empty() {
            warnings.push(format!("Firebird domain '{name}' was not fully imported."));
        }
        domains.push(crate::ddl::metadata::DomainDefinition {
            schema: String::new(),
            name,
            base_type,
            not_null: not_null.is_some_and(|flag| flag != 0),
            default,
            collation: domain_collation,
            checks,
            unsupported,
        });
    }
    let has_relation_type =
        catalog_has_field(&mut connection, "RDB$RELATIONS", "RDB$RELATION_TYPE")?;
    let relation_type_expression = if has_relation_type {
        "RDB$RELATION_TYPE"
    } else {
        "CAST(NULL AS INTEGER)"
    };
    let has_relation_sql_security =
        catalog_has_field(&mut connection, "RDB$RELATIONS", "RDB$SQL_SECURITY")?;
    let relation_sql_security_expression = if has_relation_sql_security {
        "CASE WHEN RDB$SQL_SECURITY IS NULL THEN CAST(NULL AS INTEGER) WHEN RDB$SQL_SECURITY THEN 1 ELSE 0 END"
    } else {
        "CAST(NULL AS INTEGER)"
    };
    let tables_sql = format!(
        "SELECT TRIM(RDB$RELATION_NAME), TRIM(RDB$EXTERNAL_FILE), {relation_type_expression}, {relation_sql_security_expression} FROM RDB$RELATIONS WHERE COALESCE(RDB$SYSTEM_FLAG,0)=0 AND RDB$VIEW_BLR IS NULL ORDER BY RDB$RELATION_NAME"
    );
    let names: Vec<(String, Option<String>, Option<i32>, Option<i32>)> = connection
        .query(&tables_sql, ())
        .map_err(|e| format!("Could not read Firebird tables: {e}"))?;
    let mut tables = Vec::new();
    let mut native_types = Vec::new();
    let mut table_definitions = Vec::new();
    let domain_names = domains
        .iter()
        .map(|domain| domain.name.clone())
        .collect::<std::collections::HashSet<_>>();
    let domain_unsupported = domains
        .iter()
        .filter(|domain| !domain.unsupported.is_empty())
        .map(|domain| (domain.name.clone(), domain.unsupported.clone()))
        .collect::<std::collections::HashMap<_, _>>();
    for (name, external_file, relation_type, sql_security) in names {
        let columns: Vec<(String, String, i32, i32, i32, i32, i32, i32, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, Option<i32>, Option<i32>, Option<i32>, i32, i32, i32, i32, Option<i32>, i32)> = connection.query(
            "SELECT TRIM(rf.RDB$FIELD_NAME), TRIM(rf.RDB$FIELD_SOURCE), f.RDB$FIELD_TYPE, COALESCE(f.RDB$FIELD_SUB_TYPE,0), COALESCE(f.RDB$FIELD_SCALE,0), COALESCE(f.RDB$FIELD_PRECISION,0), COALESCE(f.RDB$CHARACTER_LENGTH,f.RDB$FIELD_LENGTH), COALESCE(rf.RDB$NULL_FLAG,f.RDB$NULL_FLAG,0), rf.RDB$DEFAULT_SOURCE, f.RDB$DEFAULT_SOURCE, f.RDB$COMPUTED_SOURCE, TRIM(cs.RDB$CHARACTER_SET_NAME), TRIM(coll.RDB$COLLATION_NAME), coll.RDB$SYSTEM_FLAG, COALESCE(rf.RDB$COLLATION_ID,f.RDB$COLLATION_ID), rf.RDB$COLLATION_ID, COALESCE(f.RDB$SYSTEM_FLAG,0), CASE WHEN f.RDB$COMPUTED_BLR IS NULL THEN 0 ELSE 1 END, CASE WHEN rf.RDB$DEFAULT_VALUE IS NULL THEN 0 ELSE 1 END, CASE WHEN f.RDB$DEFAULT_VALUE IS NULL THEN 0 ELSE 1 END, f.RDB$SEGMENT_LENGTH, COALESCE(f.RDB$DIMENSIONS,0) FROM RDB$RELATION_FIELDS rf JOIN RDB$FIELDS f ON f.RDB$FIELD_NAME=rf.RDB$FIELD_SOURCE LEFT JOIN RDB$CHARACTER_SETS cs ON cs.RDB$CHARACTER_SET_ID=f.RDB$CHARACTER_SET_ID LEFT JOIN RDB$COLLATIONS coll ON coll.RDB$CHARACTER_SET_ID=f.RDB$CHARACTER_SET_ID AND coll.RDB$COLLATION_ID=COALESCE(rf.RDB$COLLATION_ID,f.RDB$COLLATION_ID) WHERE rf.RDB$RELATION_NAME=? ORDER BY rf.RDB$FIELD_POSITION", (name.as_str(),))
            .map_err(|e| format!("Could not read columns of '{name}': {e}"))?;
        let mut inferred = Vec::new();
        let mut types = Vec::new();
        let mut column_metadata = std::collections::BTreeMap::new();
        let mut unsupported = Vec::new();
        if external_file.is_some() || relation_type == Some(2) {
            let message = format!(
                "Firebird external table '{name}' references a file and cannot be reproduced as a regular table."
            );
            warnings.push(message.clone());
            unsupported.push(message);
        }
        let storage = match relation_type {
            Some(0 | 2) => "",
            Some(4) => "ON COMMIT PRESERVE ROWS",
            Some(5) => "ON COMMIT DELETE ROWS",
            other => {
                let message = format!(
                    "Firebird table '{name}' has unavailable or unsupported relation type {other:?}."
                );
                warnings.push(message.clone());
                unsupported.push(message);
                ""
            }
        };
        for (
            column,
            field_source,
            field_type,
            subtype,
            scale,
            precision,
            length,
            not_null,
            column_default_source,
            domain_default_source,
            computed_source,
            character_set,
            collation,
            collation_system_flag,
            collation_id,
            relation_collation_id,
            field_system_flag,
            has_computed_blr,
            has_column_default,
            has_domain_default,
            segment_length,
            dimensions,
        ) in columns
        {
            let (mut native, logical, len) = column_type(
                field_type,
                subtype,
                scale,
                precision,
                length,
                segment_length,
            )
            .map_err(|e| format!("Column '{name}.{column}': {e}"))?;
            let is_domain = field_system_flag == 0 && domain_names.contains(&field_source);
            if is_domain {
                native = quote_catalog_identifier(&field_source);
            } else {
                if dimensions != 0 || array_bounds.contains_key(&field_source) {
                    match array_declaration(dimensions, array_bounds.get(&field_source)) {
                        Ok(bounds) => native.push_str(&bounds),
                        Err(error) => {
                            let message =
                                format!("Firebird array column '{name}.{column}': {error}");
                            warnings.push(message.clone());
                            unsupported.push(message);
                        }
                    }
                }
                if (matches!(field_type, 14 | 37) || (field_type == 261 && subtype == 1))
                    && let Some(character_set) = character_set
                {
                    native.push_str(&format!(
                        " CHARACTER SET {}",
                        quote_catalog_identifier(&character_set)
                    ));
                }
            }
            types.push(native);
            inferred.push(InferredColumn {
                name: column.clone(),
                data_type: logical,
                length: len,
                nullable: not_null == 0,
                primary_key: false,
                json: JsonColumn::default(),
            });
            let mut extra = crate::ddl::metadata::ColumnDefinition::default();
            if is_domain {
                if let Some(reasons) = domain_unsupported.get(&field_source) {
                    for reason in reasons {
                        unsupported.push(format!(
                            "Domain '{field_source}' cannot be scripted faithfully: {reason}."
                        ));
                    }
                }
            }
            if (has_column_default != 0 && column_default_source.is_none())
                || (has_column_default == 0 && column_default_source.is_some())
                || (!is_domain
                    && ((has_domain_default != 0 && domain_default_source.is_none())
                        || (has_domain_default == 0 && domain_default_source.is_some())))
            {
                let message = format!(
                    "Firebird default on '{name}.{column}' has unavailable or inconsistent source metadata."
                );
                warnings.push(message.clone());
                unsupported.push(message);
            }
            let default_source = column_default_source
                .or_else(|| (!is_domain).then_some(domain_default_source).flatten());
            if let Some(source) = default_source {
                let expression = default_expression(&source);
                if expression.is_empty() {
                    let message =
                        format!("Firebird default on '{name}.{column}' has no usable source.");
                    warnings.push(message.clone());
                    unsupported.push(message);
                } else {
                    extra.default = Some((column.clone(), expression.to_owned()));
                }
            }
            extra.computed = computed_source.map(|source| {
                let source = source.trim();
                let expression = source
                    .get(..11)
                    .filter(|prefix| prefix.eq_ignore_ascii_case("COMPUTED BY"))
                    .map_or(source, |_| source[11..].trim());
                unwrap_parenthesized(expression)
                    .unwrap_or(expression)
                    .trim()
                    .to_owned()
            });
            if (has_computed_blr != 0
                && extra.computed.as_ref().is_none_or(|value| value.is_empty()))
                || (has_computed_blr == 0 && extra.computed.is_some())
            {
                let message = format!(
                    "Firebird computed column '{name}.{column}' has unavailable or inconsistent expression metadata."
                );
                warnings.push(message.clone());
                unsupported.push(message);
            }
            if (!is_domain || relation_collation_id.is_some()) && collation_id != Some(0) {
                if let Some(collation) = collation {
                    if collation_system_flag == Some(1)
                        || (collation_system_flag == Some(0)
                            && valid_collations.contains(&collation))
                    {
                        extra.collation = Some(collation);
                    } else {
                        let message = format!(
                            "Firebird collation '{collation}' on '{name}.{column}' has unavailable or unsupported metadata."
                        );
                        warnings.push(message.clone());
                        unsupported.push(message);
                    }
                } else if collation_id.is_some() {
                    let message = format!(
                        "Firebird collation on '{name}.{column}' is unavailable in the catalog."
                    );
                    warnings.push(message.clone());
                    unsupported.push(message);
                }
            }
            if extra != crate::ddl::metadata::ColumnDefinition::default() {
                column_metadata.insert(column, extra);
            }
        }
        table_definitions.push(crate::ddl::metadata::TableDefinition {
            original_name: name.clone(),
            dialect: "firebird".into(),
            storage: storage.into(),
            sql_security_definer: sql_security.map(|value| value != 0),
            columns: column_metadata,
            unsupported,
            ..Default::default()
        });
        native_types.push(types);
        tables.push(InferredTable {
            name,
            schema_name: None,
            columns: inferred,
            layout: Layout::default(),
            json_table_prefix: None,
            rows: 0,
        });
    }
    let keys: Vec<(String, String, String, String, i32, Option<String>, Option<String>)> = connection.query(
        "SELECT TRIM(rc.RDB$RELATION_NAME), TRIM(rc.RDB$CONSTRAINT_NAME), TRIM(rc.RDB$CONSTRAINT_TYPE), TRIM(s.RDB$FIELD_NAME), s.RDB$FIELD_POSITION, TRIM(pk.RDB$RELATION_NAME), TRIM(ps.RDB$FIELD_NAME) FROM RDB$RELATION_CONSTRAINTS rc JOIN RDB$RELATIONS r ON r.RDB$RELATION_NAME=rc.RDB$RELATION_NAME JOIN RDB$INDEX_SEGMENTS s ON s.RDB$INDEX_NAME=rc.RDB$INDEX_NAME LEFT JOIN RDB$REF_CONSTRAINTS ref ON ref.RDB$CONSTRAINT_NAME=rc.RDB$CONSTRAINT_NAME LEFT JOIN RDB$RELATION_CONSTRAINTS pk ON pk.RDB$CONSTRAINT_NAME=ref.RDB$CONST_NAME_UQ LEFT JOIN RDB$INDEX_SEGMENTS ps ON ps.RDB$INDEX_NAME=pk.RDB$INDEX_NAME AND ps.RDB$FIELD_POSITION=s.RDB$FIELD_POSITION WHERE rc.RDB$CONSTRAINT_TYPE IN ('PRIMARY KEY','FOREIGN KEY') AND COALESCE(r.RDB$SYSTEM_FLAG,0)=0 AND r.RDB$VIEW_BLR IS NULL ORDER BY rc.RDB$RELATION_NAME,rc.RDB$CONSTRAINT_NAME,s.RDB$FIELD_POSITION", ())
        .map_err(|e| format!("Could not read Firebird keys: {e}"))?;
    let mut links = Vec::new();
    for (table, name, kind, column, ordinal, target, target_column) in &keys {
        let child = tables
            .iter()
            .position(|t| t.name == *table)
            .ok_or("Key table is unavailable.")?;
        let foreign_key = tables[child]
            .columns
            .iter()
            .position(|c| c.name == *column)
            .ok_or("Key column is unavailable.")?;
        if kind == "FOREIGN KEY" {
            let (Some(target), Some(target_column)) = (target, target_column) else {
                return Err(format!("Foreign key '{name}' has incomplete metadata."));
            };
            let parent = tables
                .iter()
                .position(|t| t.name == *target)
                .ok_or_else(|| {
                    format!("Foreign key '{name}' references unavailable table '{target}'.")
                })?;
            let primary_key = tables[parent]
                .columns
                .iter()
                .position(|c| c.name == *target_column)
                .ok_or("Referenced key column is unavailable.")?;
            let count = keys
                .iter()
                .filter(|(t, n, _, _, _, _, _)| t == table && n == name)
                .count();
            links.push(InferredLink {
                child,
                parent,
                foreign_key,
                primary_key,
                foreign_key_group: Some(InferredForeignKeyPart {
                    group: name.clone(),
                    ordinal: *ordinal as usize,
                    count,
                }),
            });
        } else if kind == "PRIMARY KEY" && target.is_none() && target_column.is_none() {
            tables[child].columns[foreign_key].primary_key = true;
            tables[child].columns[foreign_key].nullable = false;
        } else {
            return Err(format!("Foreign key '{name}' has incomplete metadata."));
        }
    }
    let views: Vec<(String, Option<String>)> = connection.query("SELECT TRIM(RDB$RELATION_NAME), RDB$VIEW_SOURCE FROM RDB$RELATIONS WHERE COALESCE(RDB$SYSTEM_FLAG,0)=0 AND RDB$VIEW_BLR IS NOT NULL ORDER BY RDB$RELATION_NAME", ())
        .map_err(|e| format!("Could not read Firebird views: {e}"))?;
    let view_columns: Vec<(String, String)> = connection.query(
        "SELECT TRIM(rf.RDB$RELATION_NAME), TRIM(rf.RDB$FIELD_NAME) FROM RDB$RELATION_FIELDS rf JOIN RDB$RELATIONS r ON r.RDB$RELATION_NAME=rf.RDB$RELATION_NAME WHERE COALESCE(r.RDB$SYSTEM_FLAG,0)=0 AND r.RDB$VIEW_BLR IS NOT NULL ORDER BY rf.RDB$RELATION_NAME,rf.RDB$FIELD_POSITION", (),
    ).map_err(|e| format!("Could not read Firebird view columns: {e}"))?;
    let mut columns_by_view = std::collections::BTreeMap::<String, Vec<String>>::new();
    for (view, column) in view_columns {
        columns_by_view.entry(view).or_default().push(column);
    }
    let mut views: Vec<crate::diagram::models::DatabaseView> = views
        .into_iter()
        .map(|(name, definition)| {
            let columns = columns_by_view.remove(&name).unwrap_or_default();
            let definition = match (
                definition.filter(|source| !source.trim().is_empty()),
                columns.is_empty(),
            ) {
                (Some(source), false) => Some(format!(
                    "CREATE VIEW {} ({}) AS\n{}",
                    quote_catalog_identifier(&name),
                    columns
                        .iter()
                        .map(|column| quote_catalog_identifier(column))
                        .collect::<Vec<_>>()
                        .join(", "),
                    source.trim_end().trim_end_matches(';')
                )),
                _ => {
                    warnings.push(format!(
                        "Firebird view '{name}' has no usable source or column metadata."
                    ));
                    None
                }
            };
            crate::diagram::models::DatabaseView {
                definition,
                postgres_materialized: None,
                sql_server: None,
                name,
                schema_name: None,
                triggers: Vec::new(),
            }
        })
        .collect();
    let has_trigger_sql_security =
        catalog_has_field(&mut connection, "RDB$TRIGGERS", "RDB$SQL_SECURITY")?;
    let trigger_sql_security_expression = if has_trigger_sql_security {
        "CASE WHEN t.RDB$SQL_SECURITY IS NULL THEN CAST(NULL AS INTEGER) WHEN t.RDB$SQL_SECURITY THEN 1 ELSE 0 END"
    } else {
        "CAST(NULL AS INTEGER)"
    };
    let view_trigger_sql = format!(
        "SELECT TRIM(t.RDB$RELATION_NAME), TRIM(t.RDB$TRIGGER_NAME), t.RDB$TRIGGER_SOURCE, t.RDB$TRIGGER_TYPE, COALESCE(t.RDB$TRIGGER_SEQUENCE,0), COALESCE(t.RDB$TRIGGER_INACTIVE,0), {trigger_sql_security_expression} FROM RDB$TRIGGERS t JOIN RDB$RELATIONS r ON r.RDB$RELATION_NAME=t.RDB$RELATION_NAME WHERE r.RDB$VIEW_BLR IS NOT NULL AND COALESCE(r.RDB$SYSTEM_FLAG,0)=0 AND COALESCE(t.RDB$SYSTEM_FLAG,0)=0 ORDER BY t.RDB$RELATION_NAME,t.RDB$TRIGGER_NAME"
    );
    let view_triggers: Vec<(String, String, Option<String>, i64, i32, i32, Option<i32>)> =
        connection
            .query(&view_trigger_sql, ())
            .map_err(|e| format!("Could not read Firebird view triggers: {e}"))?;
    for (view_name, name, source, trigger_type, position, inactive, sql_security) in view_triggers {
        let view = views
            .iter_mut()
            .find(|view| view.name == view_name)
            .ok_or_else(|| {
                format!("Trigger '{name}' references unavailable view '{view_name}'.")
            })?;
        let mut unsupported = Vec::new();
        let events = trigger_events(trigger_type);
        if events.is_none() {
            let message =
                format!("Firebird view trigger '{name}' has unsupported type {trigger_type}.");
            warnings.push(message.clone());
            unsupported.push(message);
        }
        let source = source.filter(|source| !source.trim().is_empty());
        if source.is_none() {
            let message = format!("Firebird view trigger '{name}' has no usable source.");
            warnings.push(message.clone());
            unsupported.push(message);
        }
        let sql = match (events, source) {
            (Some((timing, events)), Some(source)) => Some(format!(
                "CREATE TRIGGER {} FOR {} {} {} {} POSITION {}{} {}",
                quote_catalog_identifier(&name),
                quote_catalog_identifier(&view_name),
                if inactive == 0 { "ACTIVE" } else { "INACTIVE" },
                timing,
                events,
                position,
                sql_security_clause(sql_security),
                source.trim()
            )),
            _ => None,
        };
        view.triggers.push(crate::ddl::metadata::TriggerDefinition {
            schema: String::new(),
            name,
            sql,
            ansi: true,
            quoted: true,
            disabled: inactive != 0,
            unsupported,
            ..Default::default()
        });
    }
    let unique_keys: Vec<(String, String, String, String, i32, String, i32)> = connection.query(
        "SELECT TRIM(rc.RDB$RELATION_NAME), TRIM(rc.RDB$CONSTRAINT_NAME), TRIM(rc.RDB$CONSTRAINT_TYPE), TRIM(s.RDB$FIELD_NAME), s.RDB$FIELD_POSITION, TRIM(i.RDB$INDEX_NAME), COALESCE(i.RDB$INDEX_TYPE,0) FROM RDB$RELATION_CONSTRAINTS rc JOIN RDB$RELATIONS r ON r.RDB$RELATION_NAME=rc.RDB$RELATION_NAME JOIN RDB$INDICES i ON i.RDB$INDEX_NAME=rc.RDB$INDEX_NAME JOIN RDB$INDEX_SEGMENTS s ON s.RDB$INDEX_NAME=rc.RDB$INDEX_NAME WHERE rc.RDB$CONSTRAINT_TYPE IN ('PRIMARY KEY','UNIQUE') AND COALESCE(r.RDB$SYSTEM_FLAG,0)=0 AND r.RDB$VIEW_BLR IS NULL ORDER BY rc.RDB$RELATION_NAME,rc.RDB$CONSTRAINT_NAME,s.RDB$FIELD_POSITION", ())
        .map_err(|e| format!("Could not read Firebird primary and unique keys: {e}"))?;
    for (table_name, name, kind, column, _, index_name, index_type) in unique_keys {
        let index = tables
            .iter()
            .position(|table| table.name == table_name)
            .ok_or_else(|| {
                format!("Constraint '{name}' references unavailable table '{table_name}'.")
            })?;
        let primary = kind == "PRIMARY KEY";
        if !matches!(index_type, 0 | 1) {
            return Err(format!(
                "Firebird constraint '{name}' has unsupported index direction {index_type}."
            ));
        }
        let key = table_definitions[index]
            .indexes
            .iter_mut()
            .find(|index| index.name == name);
        let index = if let Some(index) = key {
            index
        } else {
            table_definitions[index]
                .indexes
                .push(crate::ddl::metadata::IndexDefinition {
                    name: name.clone(),
                    unnamed: generated_constraint_name(&name),
                    primary,
                    constraint: true,
                    unique: true,
                    firebird_constraint_index: Some(
                        crate::ddl::metadata::FirebirdConstraintIndex {
                            name: index_name,
                            descending: index_type == 1,
                        },
                    ),
                    ..Default::default()
                });
            table_definitions[index]
                .indexes
                .last_mut()
                .expect("index was inserted")
        };
        index.columns.push((column, false));
    }

    let checks: Vec<(String, String, Option<String>)> = connection.query(
        "SELECT TRIM(rc.RDB$RELATION_NAME), TRIM(rc.RDB$CONSTRAINT_NAME), t.RDB$TRIGGER_SOURCE FROM RDB$CHECK_CONSTRAINTS cc JOIN RDB$RELATION_CONSTRAINTS rc ON rc.RDB$CONSTRAINT_NAME=cc.RDB$CONSTRAINT_NAME JOIN RDB$RELATIONS r ON r.RDB$RELATION_NAME=rc.RDB$RELATION_NAME JOIN RDB$TRIGGERS t ON t.RDB$TRIGGER_NAME=cc.RDB$TRIGGER_NAME WHERE rc.RDB$CONSTRAINT_TYPE='CHECK' AND COALESCE(r.RDB$SYSTEM_FLAG,0)=0 AND r.RDB$VIEW_BLR IS NULL ORDER BY rc.RDB$RELATION_NAME,rc.RDB$CONSTRAINT_NAME", ())
        .map_err(|e| format!("Could not read Firebird check constraints: {e}"))?;
    let table_trigger_sql = format!(
        "SELECT TRIM(t.RDB$RELATION_NAME), TRIM(t.RDB$TRIGGER_NAME), t.RDB$TRIGGER_SOURCE, t.RDB$TRIGGER_TYPE, COALESCE(t.RDB$TRIGGER_SEQUENCE,0), COALESCE(t.RDB$TRIGGER_INACTIVE,0), {trigger_sql_security_expression} FROM RDB$TRIGGERS t JOIN RDB$RELATIONS r ON r.RDB$RELATION_NAME=t.RDB$RELATION_NAME WHERE t.RDB$RELATION_NAME IS NOT NULL AND COALESCE(t.RDB$SYSTEM_FLAG,0)=0 AND COALESCE(r.RDB$SYSTEM_FLAG,0)=0 AND r.RDB$VIEW_BLR IS NULL AND NOT EXISTS (SELECT 1 FROM RDB$CHECK_CONSTRAINTS cc WHERE cc.RDB$TRIGGER_NAME=t.RDB$TRIGGER_NAME) ORDER BY t.RDB$RELATION_NAME,t.RDB$TRIGGER_NAME"
    );
    let triggers: Vec<(String, String, Option<String>, i64, i32, i32, Option<i32>)> = connection
        .query(&table_trigger_sql, ())
        .map_err(|e| format!("Could not read Firebird table triggers: {e}"))?;
    for (table_name, name, source, trigger_type, position, inactive, sql_security) in triggers {
        let Some(table_index) = tables.iter().position(|table| table.name == table_name) else {
            return Err(format!(
                "Trigger '{name}' references unavailable table '{table_name}'."
            ));
        };
        let mut trigger_unsupported = Vec::new();
        let events = trigger_events(trigger_type);
        if events.is_none() {
            let message =
                format!("Firebird table trigger '{name}' has unsupported type {trigger_type}.");
            warnings.push(message.clone());
            trigger_unsupported.push(message);
        }
        let source = source.filter(|source| !source.trim().is_empty());
        if source.is_none() {
            let message = format!("Firebird table trigger '{name}' has no usable source.");
            warnings.push(message.clone());
            trigger_unsupported.push(message);
        }
        let definition = match (events, source) {
            (Some((timing, events)), Some(source)) => Some(format!(
                "CREATE TRIGGER {} FOR {} {} {} {} POSITION {}{} {}",
                quote_catalog_identifier(&name),
                quote_catalog_identifier(&table_name),
                if inactive == 0 { "ACTIVE" } else { "INACTIVE" },
                timing,
                events,
                position,
                sql_security_clause(sql_security),
                source.trim()
            )),
            _ => None,
        };
        table_definitions[table_index]
            .triggers
            .push(crate::ddl::metadata::TriggerDefinition {
                schema: String::new(),
                name,
                sql: definition,
                ansi: true,
                quoted: true,
                disabled: inactive != 0,
                unsupported: trigger_unsupported,
                ..Default::default()
            });
    }
    for (table_name, name, source) in checks {
        let index = tables
            .iter()
            .position(|table| table.name == table_name)
            .ok_or_else(|| {
                format!("Check constraint '{name}' references unavailable table '{table_name}'.")
            })?;
        if let Some(expression) = source.and_then(|source| check_expression(&source)) {
            if table_definitions[index]
                .checks
                .iter()
                .any(|check| check.name == name)
            {
                continue;
            }
            table_definitions[index]
                .checks
                .push(crate::ddl::metadata::CheckDefinition {
                    unnamed: generated_constraint_name(&name),
                    name,
                    expression,
                    ..Default::default()
                });
        } else {
            let message = format!("Firebird check constraint '{name}' has no usable source.");
            warnings.push(message.clone());
            table_definitions[index].unsupported.push(message);
        }
    }

    let condition_blr_exists =
        catalog_has_field(&mut connection, "RDB$INDICES", "RDB$CONDITION_BLR")?;
    let condition_source_exists =
        catalog_has_field(&mut connection, "RDB$INDICES", "RDB$CONDITION_SOURCE")?;
    if condition_blr_exists != condition_source_exists {
        return Err("Firebird index condition catalog metadata is incomplete.".into());
    }
    let has_index_condition = condition_blr_exists;
    let (condition_source, has_condition) = if has_index_condition {
        (
            "i.RDB$CONDITION_SOURCE",
            "CASE WHEN i.RDB$CONDITION_BLR IS NULL THEN 0 ELSE 1 END",
        )
    } else {
        ("CAST(NULL AS VARCHAR(1))", "0")
    };
    let indexes_sql = format!(
        "SELECT TRIM(i.RDB$RELATION_NAME), TRIM(i.RDB$INDEX_NAME), COALESCE(i.RDB$UNIQUE_FLAG,0), COALESCE(i.RDB$INDEX_TYPE,0), TRIM(s.RDB$FIELD_NAME), i.RDB$EXPRESSION_SOURCE, COALESCE(i.RDB$INDEX_INACTIVE,0), {condition_source}, {has_condition}, CASE WHEN i.RDB$EXPRESSION_BLR IS NULL THEN 0 ELSE 1 END FROM RDB$INDICES i JOIN RDB$RELATIONS r ON r.RDB$RELATION_NAME=i.RDB$RELATION_NAME LEFT JOIN RDB$INDEX_SEGMENTS s ON s.RDB$INDEX_NAME=i.RDB$INDEX_NAME WHERE COALESCE(i.RDB$SYSTEM_FLAG,0)=0 AND COALESCE(r.RDB$SYSTEM_FLAG,0)=0 AND r.RDB$VIEW_BLR IS NULL AND NOT EXISTS (SELECT 1 FROM RDB$RELATION_CONSTRAINTS rc WHERE rc.RDB$INDEX_NAME=i.RDB$INDEX_NAME) ORDER BY i.RDB$RELATION_NAME,i.RDB$INDEX_NAME,s.RDB$FIELD_POSITION"
    );
    let indexes: Vec<(
        String,
        String,
        i32,
        i32,
        Option<String>,
        Option<String>,
        i32,
        Option<String>,
        i32,
        i32,
    )> = connection
        .query(&indexes_sql, ())
        .map_err(|e| format!("Could not read Firebird indexes: {e}"))?;
    for (
        table_name,
        name,
        unique,
        index_type,
        column,
        expression,
        inactive,
        condition,
        has_condition,
        has_expression,
    ) in indexes
    {
        let index = tables
            .iter()
            .position(|table| table.name == table_name)
            .ok_or_else(|| {
                format!("Index '{name}' references unavailable table '{table_name}'.")
            })?;
        let parsed_condition = condition.as_deref().and_then(|source| {
            let source = source.trim();
            let prefix = source.get(..5)?;
            let rest = source.get(5..)?;
            if !prefix.eq_ignore_ascii_case("WHERE")
                || !rest.starts_with(|c: char| c.is_whitespace() || c == '(')
                || rest.trim().is_empty()
            {
                return None;
            }
            Some(rest.trim().to_owned())
        });
        if (has_condition != 0 && parsed_condition.is_none())
            || (has_condition == 0 && condition.is_some())
        {
            let message =
                format!("Firebird partial index '{name}' has no usable condition source.");
            if !table_definitions[index].unsupported.contains(&message) {
                warnings.push(message.clone());
                table_definitions[index].unsupported.push(message);
            }
        }
        let condition = parsed_condition;
        let expression_usable = expression.as_deref().is_some_and(|source| {
            let source = source.trim();
            !unwrap_parenthesized(source)
                .unwrap_or(source)
                .trim()
                .is_empty()
        });
        if (has_expression != 0 && !expression_usable)
            || (has_expression == 0 && expression.is_some())
        {
            let message = format!(
                "Firebird expression index '{name}' has unavailable or inconsistent expression metadata."
            );
            if !table_definitions[index].unsupported.contains(&message) {
                warnings.push(message.clone());
                table_definitions[index].unsupported.push(message);
            }
        }
        if expression
            .as_ref()
            .is_some_and(|expression| !expression.trim().is_empty())
        {
            let expression = expression.unwrap();
            let expression = expression.trim();
            let expression = unwrap_parenthesized(expression).unwrap_or(expression);
            table_definitions[index]
                .indexes
                .push(crate::ddl::metadata::IndexDefinition {
                    name,
                    kind: if index_type == 1 {
                        "DESCENDING"
                    } else {
                        "ASCENDING"
                    }
                    .into(),
                    unique: unique != 0,
                    disabled: inactive != 0,
                    expression: Some(expression.trim().to_owned()),
                    filter: condition,
                    ..Default::default()
                });
            continue;
        }
        let item = table_definitions[index]
            .indexes
            .iter_mut()
            .find(|item| item.name == name);
        let item = if let Some(item) = item {
            item
        } else {
            table_definitions[index]
                .indexes
                .push(crate::ddl::metadata::IndexDefinition {
                    name: name.clone(),
                    kind: if index_type == 1 {
                        "DESCENDING"
                    } else {
                        "ASCENDING"
                    }
                    .into(),
                    unique: unique != 0,
                    disabled: inactive != 0,
                    filter: condition,
                    ..Default::default()
                });
            table_definitions[index]
                .indexes
                .last_mut()
                .expect("index was inserted")
        };
        if let Some(column) = column {
            item.columns.push((column, index_type == 1));
        }
    }

    let foreign_keys: Vec<(String, String, Option<String>, Option<String>, String, i32)> = connection.query(
        "SELECT TRIM(rc.RDB$RELATION_NAME), TRIM(rc.RDB$CONSTRAINT_NAME), TRIM(ref.RDB$DELETE_RULE), TRIM(ref.RDB$UPDATE_RULE), TRIM(i.RDB$INDEX_NAME), COALESCE(i.RDB$INDEX_TYPE,0) FROM RDB$RELATION_CONSTRAINTS rc JOIN RDB$RELATIONS r ON r.RDB$RELATION_NAME=rc.RDB$RELATION_NAME JOIN RDB$REF_CONSTRAINTS ref ON ref.RDB$CONSTRAINT_NAME=rc.RDB$CONSTRAINT_NAME JOIN RDB$INDICES i ON i.RDB$INDEX_NAME=rc.RDB$INDEX_NAME WHERE rc.RDB$CONSTRAINT_TYPE='FOREIGN KEY' AND COALESCE(r.RDB$SYSTEM_FLAG,0)=0 AND r.RDB$VIEW_BLR IS NULL", ())
        .map_err(|e| format!("Could not read Firebird foreign-key actions: {e}"))?;
    for (table_name, name, delete_action, update_action, index_name, index_type) in foreign_keys {
        if !matches!(index_type, 0 | 1) {
            return Err(format!(
                "Firebird foreign key '{name}' has unsupported index direction {index_type}."
            ));
        }
        let index = tables
            .iter()
            .position(|table| table.name == table_name)
            .ok_or_else(|| {
                format!("Foreign key '{name}' references unavailable table '{table_name}'.")
            })?;
        table_definitions[index].foreign_keys.insert(
            name.clone(),
            crate::ddl::metadata::ForeignKeyDefinition {
                unnamed: generated_constraint_name(&name),
                name,
                delete_action: delete_action.unwrap_or_else(|| "NO ACTION".into()),
                update_action: update_action.unwrap_or_else(|| "NO ACTION".into()),
                firebird_constraint_index: Some(crate::ddl::metadata::FirebirdConstraintIndex {
                    name: index_name,
                    descending: index_type == 1,
                }),
                ..Default::default()
            },
        );
    }
    if supports_identity {
        let has_generator_name =
            catalog_has_field(&mut connection, "RDB$RELATION_FIELDS", "RDB$GENERATOR_NAME")?;
        let has_initial_value =
            catalog_has_field(&mut connection, "RDB$GENERATORS", "RDB$INITIAL_VALUE")?;
        let has_generator_increment =
            catalog_has_field(&mut connection, "RDB$GENERATORS", "RDB$GENERATOR_INCREMENT")?;
        let generator_name = if has_generator_name {
            "TRIM(rf.RDB$GENERATOR_NAME)"
        } else {
            "CAST(NULL AS VARCHAR(63))"
        };
        let identity_sql = format!(
            "SELECT TRIM(rf.RDB$RELATION_NAME), TRIM(rf.RDB$FIELD_NAME), rf.RDB$IDENTITY_TYPE, {generator_name} FROM RDB$RELATION_FIELDS rf JOIN RDB$RELATIONS r ON r.RDB$RELATION_NAME=rf.RDB$RELATION_NAME WHERE COALESCE(r.RDB$SYSTEM_FLAG,0)=0 AND r.RDB$VIEW_BLR IS NULL AND rf.RDB$IDENTITY_TYPE IS NOT NULL"
        );
        let identities: Vec<(String, String, i32, Option<String>)> = connection
            .query(&identity_sql, ())
            .map_err(|e| format!("Could not read Firebird identity columns: {e}"))?;
        for (table_name, column, identity_type, generator) in identities {
            let Some(index) = tables.iter().position(|table| table.name == table_name) else {
                continue;
            };
            let identity = match identity_type {
                0 => "GENERATED ALWAYS AS IDENTITY",
                1 => "GENERATED BY DEFAULT AS IDENTITY",
                _ => {
                    let message = format!(
                        "Firebird identity column '{table_name}.{column}' has an unsupported generation mode."
                    );
                    warnings.push(message.clone());
                    table_definitions[index].unsupported.push(message);
                    continue;
                }
            };
            let identity = if has_initial_value && has_generator_increment {
                let generator = generator.filter(|name| !name.trim().is_empty());
                let configured = if let Some(generator) = generator {
                    let configured: Option<(Option<i64>, Option<i64>)> = connection
                        .query_first(
                            "SELECT RDB$INITIAL_VALUE, RDB$GENERATOR_INCREMENT FROM RDB$GENERATORS WHERE RDB$GENERATOR_NAME=?",
                            (generator.as_str(),),
                        )
                        .map_err(|error| {
                            format!(
                                "Could not read configured identity values for '{table_name}.{column}': {error}"
                            )
                        })?;
                    configured
                } else {
                    None
                };
                match configured.and_then(|(start, increment)| start.zip(increment)) {
                    Some((start, increment)) => {
                        format!("{identity} (START WITH {start} INCREMENT BY {increment})")
                    }
                    None => {
                        let message = format!(
                            "Firebird identity column '{table_name}.{column}' has unavailable configured start or increment metadata."
                        );
                        warnings.push(message.clone());
                        table_definitions[index].unsupported.push(message);
                        identity.to_owned()
                    }
                }
            } else {
                let message = format!(
                    "Firebird identity column '{table_name}.{column}' configured start or increment cannot be read from this Firebird catalog."
                );
                warnings.push(message.clone());
                table_definitions[index].unsupported.push(message);
                identity.to_owned()
            };
            table_definitions[index]
                .columns
                .entry(column)
                .or_default()
                .identity = Some(identity);
        }
    }
    let generator_fields: Option<(i64,)> = connection
        .query_first(
            "SELECT COUNT(*) FROM RDB$RELATION_FIELDS WHERE RDB$RELATION_NAME='RDB$GENERATORS' AND RDB$FIELD_NAME IN ('RDB$INITIAL_VALUE','RDB$GENERATOR_INCREMENT')",
            (),
        )
        .map_err(|e| format!("Could not inspect Firebird sequence metadata: {e}"))?;
    let generator_fields = generator_fields
        .map(|(count,)| count)
        .ok_or("Could not inspect Firebird sequence metadata.")?;
    let sequences = if generator_fields == 2 {
        let rows: Vec<(String, Option<i64>, Option<i64>)> = connection
            .query(
                "SELECT TRIM(RDB$GENERATOR_NAME), RDB$INITIAL_VALUE, RDB$GENERATOR_INCREMENT FROM RDB$GENERATORS WHERE COALESCE(RDB$SYSTEM_FLAG,0)=0 ORDER BY RDB$GENERATOR_NAME",
                (),
            )
            .map_err(|e| format!("Could not read Firebird sequences: {e}"))?;
        rows.into_iter()
            .map(|(name, start, increment)| {
                let unavailable = start.is_none() || increment.is_none();
                let current_value: Option<(i64,)> = connection
                    .query_first(
                        &format!(
                            "SELECT GEN_ID({}, 0) FROM RDB$DATABASE",
                            quote_catalog_identifier(&name)
                        ),
                        (),
                    )
                    .map_err(|error| {
                        format!(
                            "Could not read current value of Firebird sequence '{name}': {error}"
                        )
                    })?;
                let current_value = current_value.map(|(value,)| value.to_string());
                let mut unsupported = Vec::new();
                if unavailable {
                    unsupported.push(
                        "configured start or increment is missing from the Firebird catalog".into(),
                    );
                }
                if current_value.is_none() {
                    unsupported.push("current sequence value is unavailable".into());
                }
                Ok(crate::ddl::metadata::SequenceDefinition {
                    mariadb_definition: None,
                    schema: String::new(),
                    name,
                    data_type: "bigint".into(),
                    start: start.map_or_else(String::new, |value| value.to_string()),
                    increment: increment.map_or_else(String::new, |value| value.to_string()),
                    current_value,
                    minimum: i64::MIN.to_string(),
                    maximum: i64::MAX.to_string(),
                    cycle: false,
                    cache: None,
                    unsupported,
                    owned_by: None,
                })
            })
            .collect::<Result<Vec<_>, String>>()?
    } else {
        let rows: Vec<(String,)> = connection
            .query(
                "SELECT TRIM(RDB$GENERATOR_NAME) FROM RDB$GENERATORS WHERE COALESCE(RDB$SYSTEM_FLAG,0)=0 ORDER BY RDB$GENERATOR_NAME",
                (),
            )
            .map_err(|e| format!("Could not read Firebird sequences: {e}"))?;
        rows.into_iter()
            .map(|(name,)| crate::ddl::metadata::SequenceDefinition {
                mariadb_definition: None,
                schema: String::new(),
                name,
                data_type: "bigint".into(),
                start: String::new(),
                increment: String::new(),
                current_value: None,
                minimum: i64::MIN.to_string(),
                maximum: i64::MAX.to_string(),
                cycle: false,
                cache: None,
                unsupported: vec![
                    "configured start and increment are unavailable in this Firebird version"
                        .into(),
                ],
                owned_by: None,
            })
            .collect()
    };
    let parameter_defaults: Option<(i64,)> = connection
        .query_first(
            "SELECT COUNT(*) FROM RDB$RELATION_FIELDS WHERE RDB$RELATION_NAME='RDB$PROCEDURE_PARAMETERS' AND RDB$FIELD_NAME='RDB$DEFAULT_SOURCE'",
            (),
        )
        .map_err(|e| format!("Could not inspect Firebird procedure metadata: {e}"))?;
    let has_parameter_defaults = parameter_defaults.is_some_and(|(count,)| count > 0);
    let has_parameter_default_value = catalog_has_field(
        &mut connection,
        "RDB$PROCEDURE_PARAMETERS",
        "RDB$DEFAULT_VALUE",
    )?;
    if has_parameter_defaults != has_parameter_default_value {
        return Err("Firebird procedure parameter default catalog metadata is incomplete.".into());
    }
    let has_parameter_package = catalog_has_field(
        &mut connection,
        "RDB$PROCEDURE_PARAMETERS",
        "RDB$PACKAGE_NAME",
    )?;
    let parameter_package_expression = if has_parameter_package {
        "TRIM(pp.RDB$PACKAGE_NAME)"
    } else {
        "CAST(NULL AS VARCHAR(63))"
    };
    let parameters_sql = format!(
        "SELECT TRIM(pp.RDB$PROCEDURE_NAME), {parameter_package_expression}, \
         TRIM(pp.RDB$PARAMETER_NAME), pp.RDB$PARAMETER_TYPE, pp.RDB$PARAMETER_NUMBER, \
         f.RDB$FIELD_TYPE, COALESCE(f.RDB$FIELD_SUB_TYPE,0), COALESCE(f.RDB$FIELD_SCALE,0), \
         COALESCE(f.RDB$FIELD_PRECISION,0), COALESCE(f.RDB$CHARACTER_LENGTH,f.RDB$FIELD_LENGTH), \
         COALESCE(f.RDB$DIMENSIONS,0), COALESCE(f.RDB$SYSTEM_FLAG,0), TRIM(f.RDB$FIELD_NAME), \
          TRIM(cs.RDB$CHARACTER_SET_NAME), {}, {}, f.RDB$DEFAULT_SOURCE, \
          CASE WHEN f.RDB$DEFAULT_VALUE IS NULL THEN 0 ELSE 1 END, f.RDB$SEGMENT_LENGTH FROM RDB$PROCEDURE_PARAMETERS pp \
          JOIN RDB$FIELDS f ON f.RDB$FIELD_NAME=pp.RDB$FIELD_SOURCE \
          LEFT JOIN RDB$CHARACTER_SETS cs ON cs.RDB$CHARACTER_SET_ID=f.RDB$CHARACTER_SET_ID \
          ORDER BY pp.RDB$PROCEDURE_NAME,pp.RDB$PARAMETER_TYPE,pp.RDB$PARAMETER_NUMBER",
        if has_parameter_defaults {
            "pp.RDB$DEFAULT_SOURCE"
        } else {
            "CAST(NULL AS VARCHAR(8191))"
        },
        if has_parameter_default_value {
            "CASE WHEN pp.RDB$DEFAULT_VALUE IS NULL THEN 0 ELSE 1 END"
        } else {
            "CAST(NULL AS INTEGER)"
        }
    );
    type ProcedureParameter = (
        String,
        Option<String>,
        String,
        i32,
        i32,
        i32,
        i32,
        i32,
        i32,
        i32,
        i32,
        i32,
        String,
        Option<String>,
        Option<String>,
        Option<i32>,
        Option<String>,
        i32,
        Option<i32>,
    );
    let parameter_rows: Vec<ProcedureParameter> = connection
        .query(&parameters_sql, ())
        .map_err(|e| format!("Could not read Firebird procedure parameters: {e}"))?;
    let mut parameters =
        std::collections::BTreeMap::<(Option<String>, String), Vec<ProcedureParameter>>::new();
    for row in parameter_rows {
        parameters
            .entry((row.1.clone(), row.0.clone()))
            .or_default()
            .push(row);
    }
    let has_parameter_mechanism = catalog_has_field(
        &mut connection,
        "RDB$PROCEDURE_PARAMETERS",
        "RDB$PARAMETER_MECHANISM",
    )?;
    let has_parameter_relation = catalog_has_field(
        &mut connection,
        "RDB$PROCEDURE_PARAMETERS",
        "RDB$RELATION_NAME",
    )?;
    let has_parameter_field = catalog_has_field(
        &mut connection,
        "RDB$PROCEDURE_PARAMETERS",
        "RDB$FIELD_NAME",
    )?;
    if has_parameter_relation != has_parameter_field {
        return Err(
            "Firebird procedure parameter type reference catalog metadata is incomplete.".into(),
        );
    }
    let has_parameter_null_flag =
        catalog_has_field(&mut connection, "RDB$PROCEDURE_PARAMETERS", "RDB$NULL_FLAG")?;
    let has_parameter_collation = catalog_has_field(
        &mut connection,
        "RDB$PROCEDURE_PARAMETERS",
        "RDB$COLLATION_ID",
    )?;
    let parameter_collation_id = if has_parameter_collation {
        "COALESCE(pp.RDB$COLLATION_ID, CASE WHEN f.RDB$FIELD_NAME STARTING WITH 'RDB$' AND COALESCE(f.RDB$COLLATION_ID,0) <> 0 THEN f.RDB$COLLATION_ID END)"
    } else {
        "CASE WHEN f.RDB$FIELD_NAME STARTING WITH 'RDB$' AND COALESCE(f.RDB$COLLATION_ID,0) <> 0 THEN f.RDB$COLLATION_ID END"
    };
    let parameter_attribute_sql = format!(
        "SELECT TRIM(pp.RDB$PROCEDURE_NAME), {parameter_package_expression}, TRIM(pp.RDB$PARAMETER_NAME), pp.RDB$PARAMETER_TYPE, {}, {}, {}, {}, {parameter_collation_id}, TRIM(c.RDB$COLLATION_NAME), c.RDB$SYSTEM_FLAG \
         FROM RDB$PROCEDURE_PARAMETERS pp JOIN RDB$FIELDS f ON f.RDB$FIELD_NAME=pp.RDB$FIELD_SOURCE LEFT JOIN RDB$COLLATIONS c ON c.RDB$CHARACTER_SET_ID=f.RDB$CHARACTER_SET_ID AND c.RDB$COLLATION_ID={parameter_collation_id}",
        if has_parameter_mechanism {
            "pp.RDB$PARAMETER_MECHANISM"
        } else {
            "CAST(NULL AS INTEGER)"
        },
        if has_parameter_relation {
            "TRIM(pp.RDB$RELATION_NAME)"
        } else {
            "CAST(NULL AS VARCHAR(63))"
        },
        if has_parameter_field {
            "TRIM(pp.RDB$FIELD_NAME)"
        } else {
            "CAST(NULL AS VARCHAR(63))"
        },
        if has_parameter_null_flag {
            "pp.RDB$NULL_FLAG"
        } else {
            "CAST(NULL AS INTEGER)"
        },
    );
    type ProcedureAttributes = (
        String,
        Option<String>,
        String,
        i32,
        Option<i32>,
        Option<String>,
        Option<String>,
        Option<i32>,
        Option<i32>,
        Option<String>,
        Option<i32>,
    );
    let attribute_rows: Vec<ProcedureAttributes> =
        connection
            .query(&parameter_attribute_sql, ())
            .map_err(|e| format!("Could not read Firebird procedure parameter attributes: {e}"))?;
    let mut parameter_attributes = std::collections::BTreeMap::new();
    for (
        procedure,
        package,
        parameter,
        direction,
        mechanism,
        relation,
        field,
        not_null,
        collation_id,
        collation,
        collation_system,
    ) in attribute_rows
    {
        parameter_attributes.insert(
            (package, procedure, parameter, direction),
            (
                mechanism,
                relation,
                field,
                not_null,
                collation_id,
                collation,
                collation_system,
            ),
        );
    }
    let has_packages = catalog_has_field(&mut connection, "RDB$PACKAGES", "RDB$PACKAGE_NAME")?;
    let packages = if has_packages {
        let package_security = if catalog_has_field(
            &mut connection,
            "RDB$PACKAGES",
            "RDB$SQL_SECURITY",
        )? {
            "CASE WHEN RDB$SQL_SECURITY IS NULL THEN CAST(NULL AS INTEGER) WHEN RDB$SQL_SECURITY THEN 1 ELSE 0 END"
        } else {
            "CAST(NULL AS INTEGER)"
        };
        let package_sql = format!(
            "SELECT TRIM(RDB$PACKAGE_NAME), RDB$PACKAGE_HEADER_SOURCE, RDB$PACKAGE_BODY_SOURCE, RDB$VALID_BODY_FLAG, {package_security} FROM RDB$PACKAGES WHERE COALESCE(RDB$SYSTEM_FLAG,0)=0 ORDER BY RDB$PACKAGE_NAME"
        );
        let rows: Vec<(
            String,
            Option<String>,
            Option<String>,
            Option<i32>,
            Option<i32>,
        )> = connection
            .query(&package_sql, ())
            .map_err(|error| format!("Could not read Firebird packages: {error}"))?;
        rows.into_iter()
            .map(|(name, header, body, valid_body, security)| {
                let mut unsupported = Vec::new();
                let security = match security {
                    None => "",
                    Some(0) => " SQL SECURITY INVOKER",
                    Some(1) => " SQL SECURITY DEFINER",
                    Some(value) => {
                        unsupported.push(format!("SQL SECURITY value {value} is unsupported"));
                        ""
                    }
                };
                let header =
                    header.and_then(|source| package_body_source(&source).map(str::to_owned));
                if header.is_none() {
                    unsupported.push("package header source is unavailable".into());
                }
                let body_present = body.is_some();
                let body = body.and_then(|source| package_body_source(&source).map(str::to_owned));
                match (body_present, body.is_some(), valid_body) {
                    (true, true, Some(1)) | (false, false, None) => {}
                    (true, true, _) => unsupported
                        .push("package body is invalid or its validity is unavailable".into()),
                    _ => unsupported
                        .push("package body source is unavailable or inconsistent".into()),
                }
                let header = header.map(|source| {
                    format!(
                        "CREATE PACKAGE {}{security} AS\n{source}",
                        quote_catalog_identifier(&name)
                    )
                });
                let body = body.map(|source| {
                    format!(
                        "CREATE PACKAGE BODY {} AS\n{source}",
                        quote_catalog_identifier(&name)
                    )
                });
                if !unsupported.is_empty() {
                    warnings.push(format!("Firebird package '{name}' was not fully imported."));
                }
                crate::ddl::metadata::PackageDefinition {
                    name,
                    header,
                    body,
                    unsupported,
                }
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let package_names = packages
        .iter()
        .map(|package| package.name.clone())
        .collect::<std::collections::HashSet<_>>();
    let has_procedure_package =
        catalog_has_field(&mut connection, "RDB$PROCEDURES", "RDB$PACKAGE_NAME")?;
    let procedure_package_expression = if has_procedure_package {
        "TRIM(RDB$PACKAGE_NAME)"
    } else {
        "CAST(NULL AS VARCHAR(63))"
    };
    let has_procedure_sql_security =
        catalog_has_field(&mut connection, "RDB$PROCEDURES", "RDB$SQL_SECURITY")?;
    let procedure_sql_security_expression = if has_procedure_sql_security {
        "CASE WHEN RDB$SQL_SECURITY IS NULL THEN CAST(NULL AS INTEGER) \
         WHEN RDB$SQL_SECURITY THEN 1 ELSE 0 END"
    } else {
        "CAST(NULL AS INTEGER)"
    };
    let procedure_engine_expression =
        if catalog_has_field(&mut connection, "RDB$PROCEDURES", "RDB$ENGINE_NAME")? {
            "TRIM(RDB$ENGINE_NAME)"
        } else {
            "CAST(NULL AS VARCHAR(63))"
        };
    let procedure_entry_expression =
        if catalog_has_field(&mut connection, "RDB$PROCEDURES", "RDB$ENTRYPOINT")? {
            "TRIM(TRAILING FROM RDB$ENTRYPOINT)"
        } else {
            "CAST(NULL AS VARCHAR(255))"
        };
    let procedure_sql = format!(
        "SELECT {procedure_package_expression}, TRIM(RDB$PROCEDURE_NAME), RDB$PROCEDURE_SOURCE, \
         {procedure_sql_security_expression}, {procedure_engine_expression}, {procedure_entry_expression} FROM RDB$PROCEDURES \
         WHERE COALESCE(RDB$SYSTEM_FLAG,0)=0 ORDER BY RDB$PROCEDURE_NAME"
    );
    type ProcedureRow = (
        Option<String>,
        String,
        Option<String>,
        Option<i32>,
        Option<String>,
        Option<String>,
    );
    let procedure_rows: Vec<ProcedureRow> = connection
        .query(&procedure_sql, ())
        .map_err(|e| format!("Could not read Firebird stored procedures: {e}"))?;
    let procedures = procedure_rows
        .into_iter()
        .map(|(package, name, source, sql_security, engine, entrypoint)| {
            let mut unsupported = Vec::new();
            if engine.is_some() || entrypoint.is_some() {
                unsupported.push(
                    "engine-based Firebird procedures are not supported for scripting".into(),
                );
            }
            if package.is_some() {
                unsupported
                    .push("packaged Firebird procedures are not supported for scripting".into());
            }
            let mut inputs = Vec::new();
            let mut outputs = Vec::new();
            for row in parameters
                .remove(&(package.clone(), name.clone()))
                .unwrap_or_default()
            {
                let (
                    _,
                    _,
                    parameter,
                    direction,
                    _,
                    field_type,
                    subtype,
                    scale,
                    precision,
                    length,
                    dimensions,
                    system_flag,
                    field_name,
                    charset,
                    default_source,
                    has_default,
                    field_default_source,
                    has_field_default,
                    segment_length,
                ) = row;
                let Some(direction) = (match direction {
                    0 => Some(false),
                    1 => Some(true),
                    _ => None,
                }) else {
                    unsupported.push(format!("parameter '{parameter}' has an unknown direction"));
                    continue;
                };
                let Some((mechanism, relation, referenced_field, not_null, collation_id, collation, collation_system)) =
                    parameter_attributes.remove(&(package.clone(), name.clone(), parameter.clone(), if direction { 1 } else { 0 }))
                else {
                    unsupported.push(format!("parameter '{parameter}' attributes are unavailable"));
                    continue;
                };
                if dimensions > 0 {
                    unsupported.push(format!("array parameter '{parameter}' is unsupported"));
                    continue;
                }
                let is_domain = system_flag == 0 && !field_name.starts_with("RDB$");
                let mut data_type = if is_domain {
                    if !domain_names.contains(&field_name) {
                        unsupported.push(format!(
                            "parameter '{parameter}' uses domain '{field_name}', which is not imported"
                        ));
                        continue;
                    }
                    if let Some(reasons) = domain_unsupported.get(&field_name) {
                        unsupported.push(format!(
                            "parameter '{parameter}' uses domain '{field_name}' that cannot be scripted faithfully: {}",
                            reasons.join("; ")
                        ));
                        continue;
                    }
                    quote_catalog_identifier(&field_name)
                } else {
                    match column_type(field_type, subtype, scale, precision, length, segment_length) {
                        Ok((data_type, _, _)) => data_type,
                        Err(error) => {
                            unsupported.push(format!(
                                "parameter '{parameter}' has unsupported type: {error}"
                            ));
                            continue;
                        }
                    }
                };
                match (mechanism, relation.as_deref(), referenced_field.as_deref()) {
                    (Some(1), Some(relation), Some(field)) if !relation.is_empty() && !field.is_empty() => {
                        data_type = format!("TYPE OF COLUMN {}.{}", quote_catalog_identifier(relation), quote_catalog_identifier(field));
                    }
                    (Some(1), None, None) if is_domain => {
                        data_type = format!("TYPE OF {data_type}");
                    }
                    (None | Some(0), None, None) => {}
                    _ => {
                        unsupported.push(format!("parameter '{parameter}' has unsupported or incomplete type reference metadata"));
                    }
                }
                let mut definition =
                    format!("{} {}", quote_catalog_identifier(&parameter), data_type);
                if !is_domain && mechanism != Some(1)
                    && (matches!(field_type, 14 | 37 | 40) || (field_type == 261 && subtype == 1))
                {
                    if let Some(charset) = charset.filter(|charset| !charset.trim().is_empty()) {
                        definition.push_str(&format!(
                            " CHARACTER SET {}",
                            quote_catalog_identifier(&charset)
                        ));
                    }
                }
                match not_null {
                    Some(1) => definition.push_str(" NOT NULL"),
                    None | Some(0) => {}
                    Some(value) => unsupported.push(format!("parameter '{parameter}' has unsupported nullability value {value}")),
                }
                if let Some(collation_id) = collation_id {
                    match (collation, collation_system) {
                        (Some(collation), Some(1)) => definition.push_str(&format!(" COLLATE {}", quote_catalog_identifier(&collation))),
                        (Some(collation), Some(0)) if valid_collations.contains(&collation) => definition.push_str(&format!(" COLLATE {}", quote_catalog_identifier(&collation))),
                        _ => unsupported.push(format!("parameter '{parameter}' has unavailable or unsupported collation {collation_id}")),
                    }
                }
                let (default_source, has_default) = if !is_domain
                    && has_default.is_none_or(|value| value == 0)
                    && default_source.is_none()
                {
                    (field_default_source, Some(has_field_default))
                } else {
                    (default_source, has_default)
                };
                if has_default.is_some_and(|value| (value != 0) != default_source.is_some()) {
                    unsupported.push(format!("parameter '{parameter}' has unavailable or inconsistent default metadata"));
                }
                if let Some(default_source) = default_source {
                    let default_source = default_source.trim();
                    let default = default_expression(default_source);
                    if default.is_empty() {
                        unsupported
                            .push(format!("parameter '{parameter}' has an unreadable default"));
                    } else {
                        definition.push_str(&format!(" = {default}"));
                    }
                }
                if direction {
                    outputs.push(definition);
                } else {
                    inputs.push(definition);
                }
            }
            let mut definition = format!("CREATE PROCEDURE {}", quote_catalog_identifier(&name));
            if !inputs.is_empty() {
                definition.push_str(&format!(" ({})", inputs.join(", ")));
            }
            if !outputs.is_empty() {
                definition.push_str(&format!(" RETURNS ({})", outputs.join(", ")));
            }
            match sql_security {
                Some(0) => definition.push_str(" SQL SECURITY INVOKER"),
                Some(1) => definition.push_str(" SQL SECURITY DEFINER"),
                Some(value) => {
                    unsupported.push(format!("SQL SECURITY value {value} is unsupported"))
                }
                None => {}
            }
            match source
                .as_deref()
                .map(str::trim)
                .filter(|source| !source.is_empty())
            {
                Some(source) => {
                    definition.push_str("\nAS\n");
                    if source
                        .get(..2)
                        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("AS"))
                    {
                        definition.push_str(source[2..].trim_start());
                    } else {
                        definition.push_str(source);
                    }
                    definition = definition.trim_end().trim_end_matches(';').to_owned();
                }
                None => unsupported.push("procedure source is unavailable".into()),
            }
            if !unsupported.is_empty() && package.as_ref().is_none_or(|package| !package_names.contains(package)) {
                warnings.push(format!(
                    "Firebird procedure '{}' was not fully imported.",
                    package
                        .as_ref()
                        .map_or_else(|| name.clone(), |package| format!("{package}.{name}"))
                ));
            }
            Ok(crate::ddl::metadata::ProcedureDefinition {
                schema: package.unwrap_or_default(),
                name,
                sql: Some(definition),
                ansi: true,
                quoted: true,
                startup: false,
                mysql: None,
                unsupported,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let database_trigger_sql = format!(
        "SELECT TRIM(t.RDB$TRIGGER_NAME), t.RDB$TRIGGER_TYPE, t.RDB$TRIGGER_SOURCE, COALESCE(t.RDB$TRIGGER_INACTIVE,0), COALESCE(t.RDB$TRIGGER_SEQUENCE,0), {trigger_sql_security_expression} FROM RDB$TRIGGERS t WHERE t.RDB$RELATION_NAME IS NULL AND COALESCE(t.RDB$SYSTEM_FLAG,0)=0 ORDER BY t.RDB$TRIGGER_NAME"
    );
    let database_trigger_rows: Vec<(String, i64, Option<String>, i32, i32, Option<i32>)> =
        connection
            .query(&database_trigger_sql, ())
            .map_err(|e| format!("Could not read Firebird database triggers: {e}"))?;
    let exception_rows: Vec<(String, Option<String>)> = connection.query(
        "SELECT TRIM(RDB$EXCEPTION_NAME), RDB$MESSAGE FROM RDB$EXCEPTIONS WHERE COALESCE(RDB$SYSTEM_FLAG,0)=0 ORDER BY RDB$EXCEPTION_NAME",
        (),
    ).map_err(|error| format!("Could not read Firebird exceptions: {error}"))?;
    let exceptions = exception_rows
        .into_iter()
        .map(|(name, message)| {
            if message
                .as_deref()
                .is_none_or(|message| message.contains('\0'))
            {
                warnings.push(format!(
                    "Firebird exception '{name}' has no readable or valid message."
                ));
            }
            crate::ddl::metadata::ExceptionDefinition { name, message }
        })
        .collect();
    let filter_rows: Vec<(String, Option<i32>, Option<i32>, Option<String>, Option<String>)> = connection.query(
        "SELECT TRIM(RDB$FUNCTION_NAME), RDB$INPUT_SUB_TYPE, RDB$OUTPUT_SUB_TYPE, RDB$MODULE_NAME, TRIM(TRAILING FROM RDB$ENTRYPOINT) FROM RDB$FILTERS WHERE COALESCE(RDB$SYSTEM_FLAG,0)=0 ORDER BY RDB$FUNCTION_NAME",
        (),
    ).map_err(|error| format!("Could not read Firebird BLOB filters: {error}"))?;
    let blob_filters = filter_rows
        .into_iter()
        .map(
            |(name, input_subtype, output_subtype, module, entrypoint)| {
                let filter = crate::ddl::metadata::BlobFilterDefinition {
                    name,
                    input_subtype,
                    output_subtype,
                    module,
                    entrypoint,
                };
                if super::script::blob_filter_statement(&filter).is_err() {
                    warnings.push(format!(
                        "Firebird BLOB filter '{}' has incomplete or invalid metadata.",
                        filter.name
                    ));
                }
                filter
            },
        )
        .collect();
    let mut catalog = crate::ddl::metadata::DatabaseCatalog {
        domains,
        packages,
        exceptions,
        blob_filters,
        collations,
        ..Default::default()
    };
    for (name, trigger_type, source, inactive, position, sql_security) in database_trigger_rows {
        let event = match trigger_type {
            8192 => Some("ON CONNECT".to_owned()),
            8193 => Some("ON DISCONNECT".to_owned()),
            8194 => Some("ON TRANSACTION START".to_owned()),
            8195 => Some("ON TRANSACTION COMMIT".to_owned()),
            8196 => Some("ON TRANSACTION ROLLBACK".to_owned()),
            _ => ddl_trigger_event(trigger_type),
        };
        let mut unsupported = Vec::new();
        let sql = match (event, source.filter(|source| !source.trim().is_empty())) {
            (Some(event), Some(source)) => Some(format!(
                "CREATE TRIGGER {} {} {} POSITION {}{} {}",
                quote_catalog_identifier(&name),
                if inactive == 0 { "ACTIVE" } else { "INACTIVE" },
                event,
                position,
                sql_security_clause(sql_security),
                source.trim()
            )),
            (None, _) => {
                unsupported.push(format!(
                    "trigger type {trigger_type} is not a supported Firebird database event"
                ));
                None
            }
            (_, None) => {
                unsupported.push("trigger source is unavailable".into());
                None
            }
        };
        if !unsupported.is_empty() {
            warnings.push(format!(
                "Firebird database trigger '{name}' was not fully imported."
            ));
        }
        catalog
            .database_triggers
            .push(crate::ddl::metadata::DatabaseTrigger {
                name,
                sql,
                ansi: true,
                quoted: true,
                disabled: inactive != 0,
                unsupported,
            });
    }
    let has_function_package =
        catalog_has_field(&mut connection, "RDB$FUNCTIONS", "RDB$PACKAGE_NAME")?;
    let has_function_engine =
        catalog_has_field(&mut connection, "RDB$FUNCTIONS", "RDB$ENGINE_NAME")?;
    let has_function_source =
        catalog_has_field(&mut connection, "RDB$FUNCTIONS", "RDB$FUNCTION_SOURCE")?;
    let has_function_deterministic =
        catalog_has_field(&mut connection, "RDB$FUNCTIONS", "RDB$DETERMINISTIC_FLAG")?;
    let has_function_sql_security =
        catalog_has_field(&mut connection, "RDB$FUNCTIONS", "RDB$SQL_SECURITY")?;
    let package_expression = if has_function_package {
        "TRIM(fn.RDB$PACKAGE_NAME)"
    } else {
        "CAST(NULL AS VARCHAR(63))"
    };
    let engine_expression = if has_function_engine {
        "TRIM(fn.RDB$ENGINE_NAME)"
    } else {
        "CAST(NULL AS VARCHAR(63))"
    };
    let source_expression = if has_function_source {
        "fn.RDB$FUNCTION_SOURCE"
    } else {
        "CAST(NULL AS VARCHAR(8191))"
    };
    let deterministic_expression = if has_function_deterministic {
        "fn.RDB$DETERMINISTIC_FLAG"
    } else {
        "CAST(NULL AS INTEGER)"
    };
    let sql_security_expression = if has_function_sql_security {
        "CASE WHEN fn.RDB$SQL_SECURITY IS NULL THEN CAST(NULL AS INTEGER) \
         WHEN fn.RDB$SQL_SECURITY THEN 1 ELSE 0 END"
    } else {
        "CAST(NULL AS INTEGER)"
    };
    let function_sql = format!(
        "SELECT TRIM(fn.RDB$FUNCTION_NAME), fn.RDB$MODULE_NAME, TRIM(TRAILING FROM fn.RDB$ENTRYPOINT), \
         fn.RDB$RETURN_ARGUMENT, {package_expression}, {engine_expression}, \
         {source_expression}, {deterministic_expression}, {sql_security_expression} \
         FROM RDB$FUNCTIONS fn WHERE COALESCE(fn.RDB$SYSTEM_FLAG,0)=0 ORDER BY fn.RDB$FUNCTION_NAME"
    );
    type FunctionRow = (
        String,
        Option<String>,
        Option<String>,
        Option<i32>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<i32>,
        Option<i32>,
    );
    let function_rows: Vec<FunctionRow> = connection
        .query(&function_sql, ())
        .map_err(|e| format!("Could not read Firebird functions: {e}"))?;
    let has_argument_package = catalog_has_field(
        &mut connection,
        "RDB$FUNCTION_ARGUMENTS",
        "RDB$PACKAGE_NAME",
    )?;
    let has_argument_field_source = catalog_has_field(
        &mut connection,
        "RDB$FUNCTION_ARGUMENTS",
        "RDB$FIELD_SOURCE",
    )?;
    let has_argument_precision = catalog_has_field(
        &mut connection,
        "RDB$FUNCTION_ARGUMENTS",
        "RDB$FIELD_PRECISION",
    )?;
    let has_argument_character_length = catalog_has_field(
        &mut connection,
        "RDB$FUNCTION_ARGUMENTS",
        "RDB$CHARACTER_LENGTH",
    )?;
    let has_argument_character_set = catalog_has_field(
        &mut connection,
        "RDB$FUNCTION_ARGUMENTS",
        "RDB$CHARACTER_SET_ID",
    )?;
    let argument_package_expression = if has_argument_package {
        "TRIM(a.RDB$PACKAGE_NAME)"
    } else {
        "CAST(NULL AS VARCHAR(63))"
    };
    let precision_expression = if has_argument_precision {
        "COALESCE(a.RDB$FIELD_PRECISION,f.RDB$FIELD_PRECISION,0)"
    } else {
        "CAST(0 AS INTEGER)"
    };
    let character_length_expression = if has_argument_character_length {
        "COALESCE(a.RDB$CHARACTER_LENGTH,f.RDB$CHARACTER_LENGTH,CAST(COALESCE(a.RDB$FIELD_LENGTH,f.RDB$FIELD_LENGTH) / COALESCE(NULLIF(cs.RDB$BYTES_PER_CHARACTER,0),1) AS INTEGER),a.RDB$FIELD_LENGTH,f.RDB$FIELD_LENGTH)"
    } else if has_argument_character_set {
        "CAST(COALESCE(a.RDB$FIELD_LENGTH,f.RDB$FIELD_LENGTH) / COALESCE(NULLIF(cs.RDB$BYTES_PER_CHARACTER,0),1) AS INTEGER)"
    } else {
        "COALESCE(a.RDB$FIELD_LENGTH,f.RDB$FIELD_LENGTH)"
    };
    let charset_join = if has_argument_character_set {
        "LEFT JOIN RDB$CHARACTER_SETS cs ON cs.RDB$CHARACTER_SET_ID=COALESCE(a.RDB$CHARACTER_SET_ID,f.RDB$CHARACTER_SET_ID)"
    } else {
        ""
    };
    let charset_expression = if has_argument_character_set {
        "TRIM(cs.RDB$CHARACTER_SET_NAME)"
    } else {
        "CAST(NULL AS VARCHAR(63))"
    };
    let argument_name_expression = if catalog_has_field(
        &mut connection,
        "RDB$FUNCTION_ARGUMENTS",
        "RDB$ARGUMENT_NAME",
    )? {
        "TRIM(a.RDB$ARGUMENT_NAME)"
    } else {
        "CAST(NULL AS VARCHAR(63))"
    };
    let argument_field_name_expression = "TRIM(f.RDB$FIELD_NAME)";
    let argument_system_flag_expression =
        if catalog_has_field(&mut connection, "RDB$FUNCTION_ARGUMENTS", "RDB$SYSTEM_FLAG")? {
            "COALESCE(a.RDB$SYSTEM_FLAG,f.RDB$SYSTEM_FLAG,0)"
        } else {
            "CAST(0 AS INTEGER)"
        };
    let argument_dimensions_expression =
        if catalog_has_field(&mut connection, "RDB$FUNCTION_ARGUMENTS", "RDB$DIMENSIONS")? {
            "COALESCE(a.RDB$DIMENSIONS,f.RDB$DIMENSIONS,0)"
        } else {
            "CAST(0 AS INTEGER)"
        };
    let has_argument_default_source = catalog_has_field(
        &mut connection,
        "RDB$FUNCTION_ARGUMENTS",
        "RDB$DEFAULT_SOURCE",
    )?;
    let has_argument_default_value = catalog_has_field(
        &mut connection,
        "RDB$FUNCTION_ARGUMENTS",
        "RDB$DEFAULT_VALUE",
    )?;
    if has_argument_default_source != has_argument_default_value {
        return Err("Firebird function argument default catalog metadata is incomplete.".into());
    }
    let argument_default_expression = if has_argument_default_source {
        "a.RDB$DEFAULT_SOURCE"
    } else {
        "CAST(NULL AS VARCHAR(8191))"
    };
    let argument_has_default_expression = if has_argument_default_value {
        "CASE WHEN a.RDB$DEFAULT_VALUE IS NULL THEN 0 ELSE 1 END"
    } else {
        "CAST(NULL AS INTEGER)"
    };
    let fields_join = if has_argument_field_source {
        "LEFT JOIN RDB$FIELDS f ON f.RDB$FIELD_NAME=a.RDB$FIELD_SOURCE"
    } else {
        "LEFT JOIN RDB$FIELDS f ON 1=0"
    };
    let function_argument_sql = format!(
        "SELECT TRIM(a.RDB$FUNCTION_NAME), {argument_package_expression}, \
         COALESCE(a.RDB$ARGUMENT_POSITION,-1), COALESCE(a.RDB$MECHANISM,1), COALESCE(a.RDB$FIELD_TYPE,f.RDB$FIELD_TYPE,-1), \
         COALESCE(a.RDB$FIELD_SUB_TYPE,f.RDB$FIELD_SUB_TYPE,0), COALESCE(a.RDB$FIELD_SCALE,f.RDB$FIELD_SCALE,0), \
         {precision_expression}, {character_length_expression}, COALESCE(a.RDB$FIELD_LENGTH,f.RDB$FIELD_LENGTH,-1), \
         {charset_expression}, {argument_name_expression}, {argument_field_name_expression}, \
         {argument_system_flag_expression}, {argument_dimensions_expression}, {argument_default_expression}, {argument_has_default_expression}, f.RDB$SEGMENT_LENGTH \
         FROM RDB$FUNCTION_ARGUMENTS a {fields_join} {charset_join} \
         ORDER BY a.RDB$FUNCTION_NAME,a.RDB$ARGUMENT_POSITION"
    );
    let function_arguments: Vec<FirebirdFunctionArgument> = connection
        .query(&function_argument_sql, ())
        .map_err(|e| format!("Could not read Firebird function arguments: {e}"))?;
    let mut arguments =
        std::collections::BTreeMap::<(Option<String>, String), Vec<FirebirdFunctionArgument>>::new(
        );
    for argument in function_arguments {
        arguments
            .entry((argument.1.clone(), argument.0.clone()))
            .or_default()
            .push(argument);
    }
    let has_argument_mechanism = catalog_has_field(
        &mut connection,
        "RDB$FUNCTION_ARGUMENTS",
        "RDB$ARGUMENT_MECHANISM",
    )?;
    let has_argument_relation = catalog_has_field(
        &mut connection,
        "RDB$FUNCTION_ARGUMENTS",
        "RDB$RELATION_NAME",
    )?;
    let has_argument_field =
        catalog_has_field(&mut connection, "RDB$FUNCTION_ARGUMENTS", "RDB$FIELD_NAME")?;
    if has_argument_relation != has_argument_field {
        return Err(
            "Firebird function argument type reference catalog metadata is incomplete.".into(),
        );
    }
    let has_argument_null =
        catalog_has_field(&mut connection, "RDB$FUNCTION_ARGUMENTS", "RDB$NULL_FLAG")?;
    let has_argument_collation = catalog_has_field(
        &mut connection,
        "RDB$FUNCTION_ARGUMENTS",
        "RDB$COLLATION_ID",
    )?;
    let collation_id = if has_argument_collation {
        "COALESCE(a.RDB$COLLATION_ID, CASE WHEN f.RDB$FIELD_NAME STARTING WITH 'RDB$' AND COALESCE(f.RDB$COLLATION_ID,0) <> 0 THEN f.RDB$COLLATION_ID END)"
    } else {
        "CASE WHEN f.RDB$FIELD_NAME STARTING WITH 'RDB$' AND COALESCE(f.RDB$COLLATION_ID,0) <> 0 THEN f.RDB$COLLATION_ID END"
    };
    let attribute_sql = format!(
        "SELECT TRIM(a.RDB$FUNCTION_NAME), {argument_package_expression}, a.RDB$ARGUMENT_POSITION, {}, {}, {}, {}, {collation_id}, TRIM(c.RDB$COLLATION_NAME), c.RDB$SYSTEM_FLAG \
         FROM RDB$FUNCTION_ARGUMENTS a {fields_join} LEFT JOIN RDB$COLLATIONS c ON c.RDB$CHARACTER_SET_ID=f.RDB$CHARACTER_SET_ID AND c.RDB$COLLATION_ID={collation_id}",
        if has_argument_mechanism {
            "a.RDB$ARGUMENT_MECHANISM"
        } else {
            "CAST(NULL AS INTEGER)"
        },
        if has_argument_relation {
            "TRIM(a.RDB$RELATION_NAME)"
        } else {
            "CAST(NULL AS VARCHAR(63))"
        },
        if has_argument_field {
            "TRIM(a.RDB$FIELD_NAME)"
        } else {
            "CAST(NULL AS VARCHAR(63))"
        },
        if has_argument_null {
            "a.RDB$NULL_FLAG"
        } else {
            "CAST(NULL AS INTEGER)"
        },
    );
    type FunctionAttributeRow = (
        String,
        Option<String>,
        i32,
        Option<i32>,
        Option<String>,
        Option<String>,
        Option<i32>,
        Option<i32>,
        Option<String>,
        Option<i32>,
    );
    let rows: Vec<FunctionAttributeRow> = connection
        .query(&attribute_sql, ())
        .map_err(|e| format!("Could not read Firebird function argument attributes: {e}"))?;
    let mut function_attributes = std::collections::BTreeMap::new();
    for (
        name,
        package,
        position,
        mechanism,
        relation,
        field,
        not_null,
        collation_id,
        collation,
        system,
    ) in rows
    {
        function_attributes.insert(
            (package, name, position),
            (
                mechanism,
                relation,
                field,
                not_null,
                collation_id,
                collation,
                system,
            ),
        );
    }
    let mut functions = Vec::new();
    for (
        name,
        module,
        entrypoint,
        return_argument,
        package,
        engine,
        source,
        deterministic,
        sql_security,
    ) in function_rows
    {
        let display_name = package
            .as_ref()
            .map_or_else(|| name.clone(), |package| format!("{package}.{name}"));
        let mut unsupported = Vec::new();
        let function_arguments = arguments
            .remove(&(package.clone(), name.clone()))
            .unwrap_or_default();
        let sql = if package.is_none() && engine.is_none() {
            if let (Some(module), Some(entrypoint)) = (module.as_deref(), entrypoint.as_deref()) {
                if !module.trim().is_empty() && !entrypoint.trim().is_empty() {
                    if sql_security.is_some() {
                        unsupported.push(
                            "SQL SECURITY metadata on external functions is unsupported".into(),
                        );
                        None
                    } else {
                        build_external_function(
                            &name,
                            module,
                            entrypoint,
                            return_argument.unwrap_or(-1),
                            function_arguments,
                        )
                        .map_err(|reason| unsupported.push(reason))
                        .ok()
                    }
                } else {
                    unsupported.push("external function module or entry point is empty".into());
                    None
                }
            } else if module.is_some() || entrypoint.is_some() {
                unsupported
                    .push("function external module or entry point metadata is incomplete".into());
                None
            } else if let Some(source) =
                source.as_deref().filter(|source| !source.trim().is_empty())
            {
                if let Some(return_argument) = return_argument {
                    build_psql_function(
                        &name,
                        return_argument,
                        deterministic.unwrap_or(0) != 0,
                        sql_security,
                        source,
                        function_arguments,
                        &mut function_attributes,
                        package.as_ref(),
                        &domain_names,
                        &domain_unsupported,
                        &valid_collations,
                    )
                    .map_err(|reason| unsupported.push(reason))
                    .ok()
                } else {
                    unsupported.push("SQL function return argument is unavailable".into());
                    None
                }
            } else {
                unsupported.push(
                    "this Firebird function is neither a supported external nor PSQL function"
                        .into(),
                );
                None
            }
        } else {
            unsupported
                .push("packaged and engine-based Firebird functions are not imported yet".into());
            None
        };
        if !unsupported.is_empty()
            && package
                .as_ref()
                .is_none_or(|package| !package_names.contains(package))
        {
            warnings.push(format!(
                "Firebird function '{display_name}' was not fully imported."
            ));
        }
        functions.push(crate::ddl::metadata::UserFunction {
            schema: package.unwrap_or_default(),
            name,
            kind: "FIREBIRD".into(),
            mysql: None,
            sql,
            ansi: true,
            quoted: true,
            unsupported,
        });
    }
    let role_filter = if catalog_has_field(&mut connection, "RDB$ROLES", "RDB$SYSTEM_FLAG")? {
        "COALESCE(RDB$SYSTEM_FLAG,0)=0"
    } else {
        "RDB$ROLE_NAME <> 'RDB$ADMIN'"
    };
    let supports_system_privileges =
        catalog_has_field(&mut connection, "RDB$ROLES", "RDB$SYSTEM_PRIVILEGES")?;
    let role_privileges = if supports_system_privileges {
        (1..=8)
            .map(|index| format!("ASCII_VAL(SUBSTRING(RDB$SYSTEM_PRIVILEGES FROM {index} FOR 1))"))
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        vec!["CAST(NULL AS INTEGER)"; 8].join(", ")
    };
    let roles_sql = format!(
        "SELECT TRIM(RDB$ROLE_NAME), {role_privileges} FROM RDB$ROLES WHERE {role_filter} ORDER BY RDB$ROLE_NAME"
    );
    type RoleRow = (
        String,
        Option<i32>,
        Option<i32>,
        Option<i32>,
        Option<i32>,
        Option<i32>,
        Option<i32>,
        Option<i32>,
        Option<i32>,
    );
    let roles: Vec<RoleRow> = connection
        .query(&roles_sql, ())
        .map_err(|error| format!("Could not inspect Firebird roles: {error}"))?;
    for (name, b0, b1, b2, b3, b4, b5, b6, b7) in roles {
        let mut role = crate::ddl::metadata::RoleDefinition {
            name,
            system_privileges: Vec::new(),
            unsupported: Vec::new(),
        };
        if supports_system_privileges {
            let bytes = [b0, b1, b2, b3, b4, b5, b6, b7]
                .into_iter()
                .map(|byte| byte.and_then(|value| u8::try_from(value).ok()))
                .collect::<Option<Vec<_>>>();
            if let Some(bytes) = bytes {
                for bit in 0..64 {
                    if bytes[bit / 8] & (1 << (bit % 8)) != 0 {
                        if let Some(privilege) = bit
                            .checked_sub(1)
                            .and_then(|index| super::script::SYSTEM_PRIVILEGES.get(index))
                        {
                            role.system_privileges.push((*privilege).to_owned());
                        } else {
                            role.unsupported
                                .push(format!("unknown system privilege bit {bit}"));
                        }
                    }
                }
            } else {
                role.unsupported
                    .push("system privilege metadata is unavailable or invalid".into());
            }
        }
        if !role.unsupported.is_empty() {
            warnings.push(format!(
                "Firebird role '{}' was not fully imported.",
                role.name
            ));
        }
        catalog.roles.push(role);
    }
    type RoleGrantRow = (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<i32>,
        Option<i32>,
        Option<String>,
        Option<i32>,
    );
    let role_grants: Vec<RoleGrantRow> = connection.query(
        "SELECT TRIM(RDB$RELATION_NAME), TRIM(RDB$USER), TRIM(RDB$GRANTOR), RDB$USER_TYPE, RDB$GRANT_OPTION, TRIM(RDB$FIELD_NAME), RDB$OBJECT_TYPE FROM RDB$USER_PRIVILEGES WHERE RDB$PRIVILEGE='M' AND (RDB$RELATION_NAME IS DISTINCT FROM 'RDB$ADMIN' OR RDB$USER IS DISTINCT FROM 'SYSDBA' OR RDB$GRANTOR IS NOT NULL OR RDB$USER_TYPE IS DISTINCT FROM 8 OR RDB$GRANT_OPTION IS DISTINCT FROM 2 OR RDB$OBJECT_TYPE IS DISTINCT FROM 13 OR RDB$FIELD_NAME IS DISTINCT FROM 'D') ORDER BY RDB$RELATION_NAME, RDB$USER, RDB$GRANTOR",
        (),
    ).map_err(|error| format!("Could not read Firebird role memberships: {error}"))?;
    for (role, grantee, grantor, grantee_type, grant_option, field, object_type) in role_grants {
        let (Some(role), Some(grantee), Some(grantor)) = (role, grantee, grantor) else {
            return Err(
                "Firebird role membership has an unavailable role, grantee, or grantor.".into(),
            );
        };
        let grant = crate::ddl::metadata::RoleGrantDefinition {
            role,
            grantee,
            grantor,
            grantee_type,
            grant_option,
            field,
            object_type,
        };
        if super::script::role_grant_statement(&grant).is_err() {
            warnings.push(format!(
                "Firebird role membership '{}' was not fully imported.",
                grant.display_name()
            ));
        }
        catalog.role_grants.push(grant);
    }
    type RelationGrantRow = (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<i32>,
        Option<i32>,
    );
    let relation_grants: Vec<RelationGrantRow> = connection.query(
        "SELECT TRIM(p.RDB$RELATION_NAME), TRIM(p.RDB$USER), TRIM(p.RDB$GRANTOR), TRIM(p.RDB$PRIVILEGE), TRIM(p.RDB$FIELD_NAME), p.RDB$USER_TYPE, p.RDB$GRANT_OPTION FROM RDB$USER_PRIVILEGES p JOIN RDB$RELATIONS r ON r.RDB$RELATION_NAME=p.RDB$RELATION_NAME WHERE p.RDB$OBJECT_TYPE IN (0,1) AND COALESCE(r.RDB$SYSTEM_FLAG,0)=0 AND (p.RDB$USER IS DISTINCT FROM r.RDB$OWNER_NAME OR p.RDB$GRANTOR IS DISTINCT FROM r.RDB$OWNER_NAME OR p.RDB$USER_TYPE IS DISTINCT FROM 8) ORDER BY p.RDB$RELATION_NAME,p.RDB$USER,p.RDB$PRIVILEGE,p.RDB$FIELD_NAME,p.RDB$GRANTOR",
        (),
    ).map_err(|error| format!("Could not read Firebird table and view privileges: {error}"))?;
    for (relation, grantee, grantor, privilege, field, grantee_type, grant_option) in
        relation_grants
    {
        let (Some(relation), Some(grantee), Some(grantor), Some(privilege)) =
            (relation, grantee, grantor, privilege)
        else {
            return Err(
                "Firebird table or view privilege has unavailable identity metadata.".into(),
            );
        };
        let grant = crate::ddl::metadata::RelationGrantDefinition {
            relation,
            grantee,
            grantor,
            privilege,
            field,
            grantee_type,
            grant_option,
        };
        if super::script::relation_grant_statement(&grant).is_err() {
            warnings.push(format!(
                "Firebird table or view privilege '{}' was not fully imported.",
                grant.display_name()
            ));
        }
        catalog.relation_grants.push(grant);
    }
    type ObjectGrantRow = (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<i32>,
        Option<i32>,
        Option<String>,
        Option<i32>,
    );
    for (object_type, table, name_field) in [
        (5, "RDB$PROCEDURES", "RDB$PROCEDURE_NAME"),
        (7, "RDB$EXCEPTIONS", "RDB$EXCEPTION_NAME"),
        (14, "RDB$GENERATORS", "RDB$GENERATOR_NAME"),
        (15, "RDB$FUNCTIONS", "RDB$FUNCTION_NAME"),
        (18, "RDB$PACKAGES", "RDB$PACKAGE_NAME"),
    ] {
        let has_owner = catalog_has_field(&mut connection, table, "RDB$OWNER_NAME")?;
        if !has_owner {
            let rows: Vec<(i64,)> = connection
                .query(
                    "SELECT COUNT(*) FROM RDB$USER_PRIVILEGES WHERE RDB$OBJECT_TYPE=?",
                    (object_type,),
                )
                .map_err(|error| {
                    format!("Could not inspect Firebird object privileges: {error}")
                })?;
            if rows.first().is_some_and(|row| row.0 != 0) {
                return Err(format!(
                    "Firebird object privileges of type {object_type} cannot be imported because owner metadata is unavailable."
                ));
            }
            continue;
        }
        let package_filter = if matches!(object_type, 5 | 15)
            && catalog_has_field(&mut connection, table, "RDB$PACKAGE_NAME")?
        {
            " AND o.RDB$PACKAGE_NAME IS NULL"
        } else {
            ""
        };
        let sql = format!(
            "SELECT TRIM(p.RDB$RELATION_NAME), TRIM(p.RDB$USER), TRIM(p.RDB$GRANTOR), \
             TRIM(p.RDB$PRIVILEGE), TRIM(p.RDB$FIELD_NAME), p.RDB$USER_TYPE, p.RDB$GRANT_OPTION, \
             TRIM(o.RDB$OWNER_NAME), o.RDB$SYSTEM_FLAG FROM RDB$USER_PRIVILEGES p \
             LEFT JOIN {table} o ON o.{name_field}=p.RDB$RELATION_NAME{package_filter} \
             WHERE p.RDB$OBJECT_TYPE=? ORDER BY p.RDB$RELATION_NAME,p.RDB$USER,p.RDB$PRIVILEGE,p.RDB$GRANTOR"
        );
        let rows: Vec<ObjectGrantRow> =
            connection.query(&sql, (object_type,)).map_err(|error| {
                format!("Could not read Firebird object privileges of type {object_type}: {error}")
            })?;
        for (
            object,
            grantee,
            grantor,
            privilege,
            field,
            grantee_type,
            grant_option,
            owner,
            system_flag,
        ) in rows
        {
            if system_flag.is_some_and(|flag| flag != 0) {
                continue;
            }
            let (Some(object), Some(grantee), Some(grantor), Some(privilege), Some(owner)) =
                (object, grantee, grantor, privilege, owner)
            else {
                return Err(format!(
                    "Firebird object privilege of type {object_type} has unavailable identity or owner metadata."
                ));
            };
            if owner.trim().is_empty() {
                return Err(format!(
                    "Firebird object '{object}' has unavailable owner metadata."
                ));
            }
            if grantee_type == Some(8) && grantee == owner && grantor == owner {
                continue;
            }
            let grant = crate::ddl::metadata::ObjectGrantDefinition {
                object,
                object_type,
                grantee,
                grantor,
                privilege,
                field,
                grantee_type,
                grant_option,
            };
            if super::script::object_grant_statement(&grant).is_err() {
                warnings.push(format!(
                    "Firebird object privilege '{}' was not fully imported.",
                    grant.display_name()
                ));
            }
            catalog.object_grants.push(grant);
        }
    }
    Ok(ImportPreview { database_properties: Some(database_properties),
        case_sensitive_names: false,
        warnings,
        selected: vec![true; tables.len()],
        tables,
        native_types,
        table_definitions,
        links,
        views,
        procedures,
        functions,
        sequences,
        synonyms: Vec::new(),
        catalog,
        layout: Layout::default(),
    })
}

fn array_declaration(
    dimensions: i32,
    bounds: Option<&Vec<(i32, Option<i32>, Option<i32>)>>,
) -> Result<String, String> {
    let bounds = bounds.ok_or("array bounds are unavailable")?;
    if !(1..=16).contains(&dimensions) || bounds.len() != dimensions as usize {
        return Err("array dimensions are incomplete or invalid".into());
    }
    let mut result = Vec::new();
    for (index, (position, lower, upper)) in bounds.iter().enumerate() {
        match (lower, upper) {
            (Some(lower), Some(upper)) if *position == index as i32 && lower <= upper => {
                result.push(format!("{lower}:{upper}"));
            }
            _ => return Err("array bounds are incomplete or invalid".into()),
        }
    }
    Ok(format!("[{}]", result.join(",")))
}

fn trigger_events(trigger_type: i64) -> Option<(&'static str, &'static str)> {
    Some(match trigger_type {
        1 => ("BEFORE", "INSERT"),
        2 => ("AFTER", "INSERT"),
        3 => ("BEFORE", "UPDATE"),
        4 => ("AFTER", "UPDATE"),
        5 => ("BEFORE", "DELETE"),
        6 => ("AFTER", "DELETE"),
        17 => ("BEFORE", "INSERT OR UPDATE"),
        18 => ("AFTER", "INSERT OR UPDATE"),
        25 => ("BEFORE", "INSERT OR DELETE"),
        26 => ("AFTER", "INSERT OR DELETE"),
        27 => ("BEFORE", "UPDATE OR DELETE"),
        28 => ("AFTER", "UPDATE OR DELETE"),
        113 => ("BEFORE", "INSERT OR UPDATE OR DELETE"),
        114 => ("AFTER", "INSERT OR UPDATE OR DELETE"),
        _ => return None,
    })
}

fn package_body_source(source: &str) -> Option<&str> {
    let source = source.trim();
    let source = if source
        .get(..2)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("AS"))
        && source[2..].starts_with(char::is_whitespace)
    {
        source[2..].trim_start()
    } else {
        source
    };
    let source = source.trim_end().trim_end_matches(';').trim_end();
    (!source.is_empty()).then_some(source)
}

fn ddl_trigger_event(trigger_type: i64) -> Option<String> {
    const MARKER: i64 = 0x4000;
    const ANY: i64 = 0x7fff_ffff_ffff_dffe;
    const EVENTS: &[(i64, &str)] = &[
        (1 << 1, "CREATE TABLE"),
        (1 << 2, "ALTER TABLE"),
        (1 << 3, "DROP TABLE"),
        (1 << 4, "CREATE PROCEDURE"),
        (1 << 5, "ALTER PROCEDURE"),
        (1 << 6, "DROP PROCEDURE"),
        (1 << 7, "CREATE FUNCTION"),
        (1 << 8, "ALTER FUNCTION"),
        (1 << 9, "DROP FUNCTION"),
        (1 << 10, "CREATE TRIGGER"),
        (1 << 11, "ALTER TRIGGER"),
        (1 << 12, "DROP TRIGGER"),
        (1 << 16, "CREATE EXCEPTION"),
        (1 << 17, "ALTER EXCEPTION"),
        (1 << 18, "DROP EXCEPTION"),
        (1 << 19, "CREATE VIEW"),
        (1 << 20, "ALTER VIEW"),
        (1 << 21, "DROP VIEW"),
        (1 << 22, "CREATE DOMAIN"),
        (1 << 23, "ALTER DOMAIN"),
        (1 << 24, "DROP DOMAIN"),
        (1 << 25, "CREATE ROLE"),
        (1 << 26, "ALTER ROLE"),
        (1 << 27, "DROP ROLE"),
        (1 << 28, "CREATE INDEX"),
        (1 << 29, "ALTER INDEX"),
        (1 << 30, "DROP INDEX"),
        (1 << 31, "CREATE SEQUENCE"),
        (1 << 32, "ALTER SEQUENCE"),
        (1 << 33, "DROP SEQUENCE"),
        (1 << 34, "CREATE USER"),
        (1 << 35, "ALTER USER"),
        (1 << 36, "DROP USER"),
        (1 << 37, "CREATE COLLATION"),
        (1 << 38, "DROP COLLATION"),
        (1 << 39, "ALTER CHARACTER SET"),
        (1 << 40, "CREATE PACKAGE"),
        (1 << 41, "ALTER PACKAGE"),
        (1 << 42, "DROP PACKAGE"),
        (1 << 43, "CREATE PACKAGE BODY"),
        (1 << 44, "DROP PACKAGE BODY"),
        (1 << 45, "CREATE MAPPING"),
        (1 << 46, "ALTER MAPPING"),
        (1 << 47, "DROP MAPPING"),
    ];
    let timing = if trigger_type & 1 == 0 {
        "BEFORE"
    } else {
        "AFTER"
    };
    let event_bits = trigger_type & !1;
    if event_bits == ANY {
        return Some(format!("{timing} ANY DDL STATEMENT"));
    }
    if event_bits & MARKER == 0 {
        return None;
    }
    let mut remaining = event_bits & !MARKER;
    let mut events = Vec::new();
    for (bit, event) in EVENTS {
        if remaining & bit != 0 {
            remaining &= !bit;
            events.push(*event);
        }
    }
    if remaining != 0 || events.is_empty() {
        return None;
    }
    Some(format!("{timing} {}", events.join(" OR ")))
}

fn sql_security_clause(sql_security: Option<i32>) -> &'static str {
    match sql_security {
        Some(0) => " SQL SECURITY INVOKER",
        Some(1) => " SQL SECURITY DEFINER",
        _ => "",
    }
}

fn catalog_has_field(
    connection: &mut rsfbclient::SimpleConnection,
    relation: &str,
    field: &str,
) -> Result<bool, String> {
    let count: Option<(i64,)> = connection
        .query_first(
            "SELECT COUNT(*) FROM RDB$RELATION_FIELDS WHERE RDB$RELATION_NAME=? AND RDB$FIELD_NAME=?",
            (relation, field),
        )
        .map_err(|error| format!("Could not inspect Firebird catalog field {relation}.{field}: {error}"))?;
    count
        .map(|(count,)| count > 0)
        .ok_or_else(|| format!("Could not inspect Firebird catalog field {relation}.{field}."))
}

fn default_expression(source: &str) -> &str {
    let source = source.trim();
    let source = source
        .get(..7)
        .filter(|prefix| prefix.eq_ignore_ascii_case("DEFAULT"))
        .map_or(source, |_| source[7..].trim());
    source.strip_prefix('=').map_or(source, str::trim)
}

fn build_external_function(
    name: &str,
    module: &str,
    entrypoint: &str,
    return_argument: i32,
    mut arguments: Vec<FirebirdFunctionArgument>,
) -> Result<String, String> {
    arguments.sort_by_key(|argument| argument.2.unwrap_or(i32::MAX));
    let mut inputs = Vec::new();
    let mut return_type = None;
    for (
        _,
        _,
        position,
        mechanism,
        field_type,
        subtype,
        scale,
        precision,
        character_length,
        field_length,
        charset,
        _,
        _,
        _,
        _,
        _,
        _,
        _,
    ) in arguments
    {
        let position = position.ok_or("an argument has no position")?;
        let mechanism = mechanism.unwrap_or(1);
        let field_type = field_type.ok_or("an argument has no type")?;
        let subtype = subtype.unwrap_or(0);
        let scale = scale.unwrap_or(0);
        let precision = precision.unwrap_or(0);
        let field_length = field_length.ok_or("an argument has no length")?;
        let character_length = character_length.unwrap_or(field_length);
        let declaration = if field_type == 261 {
            if subtype != 0 {
                return Err(format!("external BLOB subtype {subtype} is unsupported"));
            }
            "BLOB".to_owned()
        } else {
            external_function_type(
                field_type,
                subtype,
                scale,
                precision,
                character_length,
                field_length,
                charset.as_deref(),
                None,
            )?
        };
        let (mode, free_it) = external_function_mechanism(mechanism, position == return_argument)?;
        if position == return_argument {
            if return_type
                .replace(format!("{declaration}{mode}{free_it}"))
                .is_some()
            {
                return Err("multiple return arguments are present".into());
            }
        } else {
            inputs.push((position, format!("{declaration}{mode}")));
        }
    }
    let return_type = return_type.ok_or("the declared return argument is missing")?;
    inputs.sort_by_key(|(position, _)| *position);
    let arguments = inputs
        .into_iter()
        .map(|(_, declaration)| declaration)
        .collect::<Vec<_>>()
        .join(", ");
    Ok(format!(
        "DECLARE EXTERNAL FUNCTION {}\n    ({arguments})\n    RETURNS {return_type}\n    ENTRY_POINT '{}' MODULE_NAME '{}'",
        quote_catalog_identifier(name),
        entrypoint.replace('\'', "''"),
        module.replace('\'', "''")
    ))
}

fn build_psql_function(
    name: &str,
    return_argument: i32,
    deterministic: bool,
    sql_security: Option<i32>,
    source: &str,
    mut arguments: Vec<FirebirdFunctionArgument>,
    attributes: &mut std::collections::BTreeMap<
        (Option<String>, String, i32),
        FirebirdFunctionAttributes,
    >,
    package: Option<&String>,
    domain_names: &std::collections::HashSet<String>,
    domain_unsupported: &std::collections::HashMap<String, Vec<String>>,
    valid_collations: &std::collections::HashSet<String>,
) -> Result<String, String> {
    arguments.sort_by_key(|argument| argument.2.unwrap_or(i32::MAX));
    let mut inputs = Vec::new();
    let mut return_type = None;
    for argument in arguments {
        let position = argument.2.ok_or("an argument has no position")?;
        let (
            mechanism,
            relation,
            referenced_field,
            not_null,
            collation_id,
            collation,
            collation_system,
        ) = attributes
            .remove(&(package.cloned(), name.to_owned(), position))
            .ok_or("function argument attributes are unavailable")?;
        let field_type = argument.4.ok_or("an argument has no type")?;
        let subtype = argument.5.unwrap_or(0);
        let scale = argument.6.unwrap_or(0);
        let precision = argument.7.unwrap_or(0);
        let field_length = argument.9.ok_or("an argument has no length")?;
        let character_length = argument.8.unwrap_or(field_length);
        let argument_name = argument.11;
        let field_name = argument.12;
        let system_flag = argument.13.unwrap_or(0);
        let dimensions = argument.14.unwrap_or(0);
        let default_source = argument.15;
        if argument
            .16
            .is_some_and(|value| (value != 0) != default_source.is_some())
        {
            return Err(format!(
                "parameter '{}' has unavailable or inconsistent default metadata",
                argument_name.as_deref().unwrap_or("<unnamed>")
            ));
        }
        if dimensions > 0 {
            return Err("array parameters are not supported".into());
        }
        let is_domain = system_flag == 0
            && field_name
                .as_deref()
                .is_some_and(|field_name| !field_name.starts_with("RDB$"));
        let mut declaration = if is_domain {
            let field_name = field_name.as_deref().expect("domain name was checked");
            if !domain_names.contains(field_name) {
                return Err(format!(
                    "parameter '{}' uses domain '{field_name}' that is not imported",
                    argument_name.as_deref().unwrap_or("<unnamed>")
                ));
            }
            if let Some(reasons) = domain_unsupported.get(field_name) {
                return Err(format!(
                    "parameter '{}' uses domain '{field_name}' that cannot be scripted faithfully: {}",
                    argument_name.as_deref().unwrap_or("<unnamed>"),
                    reasons.join("; ")
                ));
            }
            quote_catalog_identifier(field_name)
        } else {
            let mut declaration = external_function_type(
                field_type,
                subtype,
                scale,
                precision,
                character_length,
                field_length,
                argument.10.as_deref(),
                argument.17,
            )?;
            if field_type == 261 && subtype == 1 {
                let charset = argument
                    .10
                    .as_deref()
                    .filter(|charset| !charset.trim().is_empty())
                    .ok_or("a text BLOB argument has no readable character set")?;
                declaration.push_str(&format!(
                    " CHARACTER SET {}",
                    quote_catalog_identifier(charset)
                ));
            }
            declaration
        };
        match (mechanism, relation.as_deref(), referenced_field.as_deref()) {
            (Some(1), Some(relation), Some(field)) if !relation.is_empty() && !field.is_empty() => {
                declaration = format!(
                    "TYPE OF COLUMN {}.{}",
                    quote_catalog_identifier(relation),
                    quote_catalog_identifier(field)
                );
            }
            (Some(1), None, None) if is_domain => {
                declaration = format!("TYPE OF {declaration}");
            }
            (None | Some(0), None, None) => {}
            _ => {
                return Err(
                    "argument has unsupported or incomplete type reference metadata".into(),
                );
            }
        }
        match (position == return_argument, not_null) {
            (false, Some(1)) => declaration.push_str(" NOT NULL"),
            (_, None | Some(0)) => {}
            (true, Some(1)) => {
                return Err("function return has unsupported NOT NULL metadata".into());
            }
            (_, Some(value)) => {
                return Err(format!(
                    "argument has unsupported nullability value {value}"
                ));
            }
        }
        if let Some(id) = collation_id {
            match (collation, collation_system) {
                (Some(collation), Some(1)) => declaration.push_str(&format!(
                    " COLLATE {}",
                    quote_catalog_identifier(&collation)
                )),
                (Some(collation), Some(0)) if valid_collations.contains(&collation) => declaration
                    .push_str(&format!(
                        " COLLATE {}",
                        quote_catalog_identifier(&collation)
                    )),
                _ => {
                    return Err(format!(
                        "argument has unavailable or unsupported collation {id}"
                    ));
                }
            }
        }
        if position == return_argument {
            if default_source.is_some() {
                return Err("function return has unsupported default metadata".into());
            }
            if return_type.replace(declaration).is_some() {
                return Err("multiple return arguments are present".into());
            }
        } else {
            let argument_name = argument_name
                .as_deref()
                .filter(|argument_name| !argument_name.trim().is_empty())
                .ok_or("an input parameter has no name")?;
            let mut parameter =
                format!("{} {declaration}", quote_catalog_identifier(argument_name));
            if let Some(default_source) = default_source {
                let default = default_expression(&default_source);
                if default.is_empty() {
                    return Err(format!(
                        "parameter '{argument_name}' has an unreadable default"
                    ));
                }
                parameter.push_str(&format!(" = {default}"));
            }
            inputs.push((position, parameter));
        }
    }
    let return_type = return_type.ok_or("the declared return argument is missing")?;
    let sql_security = match sql_security {
        Some(0) => " SQL SECURITY INVOKER",
        Some(1) => " SQL SECURITY DEFINER",
        Some(value) => return Err(format!("SQL SECURITY value {value} is unsupported")),
        None => "",
    };
    inputs.sort_by_key(|(position, _)| *position);
    let parameters = inputs
        .into_iter()
        .map(|(_, parameter)| parameter)
        .collect::<Vec<_>>()
        .join(", ");
    let source = source.trim();
    let source = if source
        .get(..2)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("AS"))
    {
        source[2..].trim_start()
    } else {
        source
    };
    if source.is_empty() {
        return Err("function source is unavailable".into());
    }
    Ok(format!(
        "CREATE FUNCTION {} ({parameters}) RETURNS {}{}{} AS\n{}",
        quote_catalog_identifier(name),
        return_type,
        if deterministic { " DETERMINISTIC" } else { "" },
        sql_security,
        source.trim_end().trim_end_matches(';')
    ))
}

fn external_function_type(
    field_type: i32,
    subtype: i32,
    scale: i32,
    precision: i32,
    character_length: i32,
    field_length: i32,
    charset: Option<&str>,
    segment_length: Option<i32>,
) -> Result<String, String> {
    let declaration = if field_type == 40 {
        if field_length <= 0 {
            return Err("a CSTRING argument has no usable length".into());
        }
        format!("CSTRING({field_length})")
    } else {
        column_type(
            field_type,
            subtype,
            scale,
            precision,
            character_length,
            segment_length,
        )
        .map_err(|error| format!("an argument uses unsupported type: {error}"))?
        .0
    };
    if matches!(field_type, 14 | 37 | 40) {
        let charset = charset
            .filter(|charset| !charset.trim().is_empty())
            .ok_or("a character argument has no readable character set")?;
        Ok(format!(
            "{declaration} CHARACTER SET {}",
            quote_catalog_identifier(charset)
        ))
    } else {
        Ok(declaration)
    }
}

fn external_function_mechanism(
    mechanism: i32,
    is_return: bool,
) -> Result<(&'static str, &'static str), String> {
    let kind = mechanism
        .checked_abs()
        .ok_or("an argument has an invalid passing mechanism")?;
    let suffix = match kind {
        0 if is_return => " BY VALUE",
        0 => {
            return Err("BY VALUE input arguments cannot be represented by Firebird DDL".into());
        }
        1 | 3 => "",
        2 => " BY DESCRIPTOR",
        4 => " BY SCALAR_ARRAY",
        5 => " NULL",
        _ => return Err(format!("passing mechanism {mechanism} is unsupported")),
    };
    if mechanism < 0 && !is_return {
        return Err("an input argument uses an unsupported negative passing mechanism".into());
    }
    Ok((suffix, if mechanism < 0 { " FREE_IT" } else { "" }))
}

fn quote_catalog_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn generated_constraint_name(name: &str) -> bool {
    name.strip_prefix("INTEG_").is_some_and(|suffix| {
        !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn check_expression(source: &str) -> Option<String> {
    let source = source.trim();
    let source = source
        .get(..5)
        .filter(|prefix| prefix.eq_ignore_ascii_case("CHECK"))
        .map_or(source, |_| source[5..].trim());
    if source.is_empty() {
        return None;
    }
    let expression = unwrap_parenthesized(source).unwrap_or(source).trim();
    (!expression.is_empty()).then(|| expression.to_owned())
}

fn unwrap_parenthesized(source: &str) -> Option<&str> {
    let source = source.trim();
    if !source.starts_with('(') || !source.ends_with(')') {
        return None;
    }
    let mut depth = 0usize;
    let mut quote = None;
    let mut chars = source.char_indices().peekable();
    while let Some((index, c)) = chars.next() {
        if let Some(delimiter) = quote {
            if c == delimiter {
                if chars.peek().is_some_and(|(_, next)| *next == delimiter) {
                    chars.next();
                } else {
                    quote = None;
                }
            }
            continue;
        }
        match c {
            '\'' | '"' => quote = Some(c),
            '(' => depth += 1,
            ')' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 && index != source.len() - 1 {
                    return None;
                }
            }
            _ => {}
        }
    }
    (depth == 0 && quote.is_none()).then_some(&source[1..source.len() - 1])
}

fn column_type(
    kind: i32,
    subtype: i32,
    scale: i32,
    precision: i32,
    length: i32,
    segment_length: Option<i32>,
) -> Result<(String, String, Option<u32>), String> {
    if matches!(kind, 7 | 8 | 16 | 26) && matches!(subtype, 1 | 2) {
        let p = if precision > 0 {
            precision
        } else {
            match kind {
                7 => 4,
                8 => 9,
                16 => 18,
                _ => 38,
            }
        };
        let native = format!(
            "{}({p},{})",
            if subtype == 1 { "NUMERIC" } else { "DECIMAL" },
            -scale
        );
        return Ok((native, format!("DECIMAL({p},{})", -scale), None));
    }
    let (native, logical, len) = match kind {
        7 => ("SMALLINT".into(), "INTEGER", None),
        8 => ("INTEGER".into(), "INTEGER", None),
        16 => ("BIGINT".into(), "INTEGER", None),
        26 => ("INT128".into(), "INTEGER", None),
        24 => ("DECFLOAT(16)".into(), "REAL", None),
        25 => ("DECFLOAT(34)".into(), "REAL", None),
        10 => ("FLOAT".into(), "REAL", None),
        27 => ("DOUBLE PRECISION".into(), "REAL", None),
        12 => ("DATE".into(), "DATE", None),
        13 => ("TIME".into(), "TIME", None),
        28 => ("TIME WITH TIME ZONE".into(), "TIME", None),
        29 => ("TIMESTAMP WITH TIME ZONE".into(), "DATETIME", None),
        35 => ("TIMESTAMP".into(), "DATETIME", None),
        23 => ("BOOLEAN".into(), "BOOLEAN", None),
        14 | 37 if length > 0 => (
            format!("{}({length})", if kind == 14 { "CHAR" } else { "VARCHAR" }),
            "TEXT",
            Some(length as u32),
        ),
        261 if subtype <= 1 => {
            let raw_segment = segment_length.ok_or("BLOB segment length is unavailable.")?;
            // Firebird stores this unsigned 16-bit value in a SMALLINT catalog column.
            let segment = i16::try_from(raw_segment)
                .map(|value| u16::from_ne_bytes(value.to_ne_bytes()))
                .map_err(|_| format!("Invalid Firebird BLOB segment length {raw_segment}."))?;
            if segment == 0 {
                return Err(format!("Invalid Firebird BLOB segment length {segment}."));
            }
            let native = if subtype == 1 {
                if segment == 80 {
                    "BLOB SUB_TYPE TEXT".into()
                } else {
                    format!("BLOB SUB_TYPE TEXT SEGMENT SIZE {segment}")
                }
            } else if segment == 80 && subtype == 0 {
                "BLOB SUB_TYPE BINARY".into()
            } else {
                format!("BLOB({segment},{subtype})")
            };
            (native, if subtype == 1 { "TEXT" } else { "BINARY" }, None)
        }
        _ => {
            return Err(format!(
                "Unsupported Firebird field type {kind}, subtype {subtype}."
            ));
        }
    };
    Ok((native, logical.into(), len))
}
