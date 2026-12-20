use crate::dbms::Dialect;
use crate::dbms::firebird::Firebird;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::metadata::current_column;
use crate::ddl::object_script::ObjectScript;
use crate::ddl::{Validated, type_declaration};
use crate::diagram::{Table, models::Schema};

const TABLE_HEADER: &str =
    "-- Firebird collations, domains, table definitions and foreign keys; no data or views.";

pub fn generate_object(
    schema: &Schema,
    object: &ObjectScript,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    match object {
        ObjectScript::Index(table_id, Some(name)) => {
            return generate_indexes(schema, Some(*table_id), Some(name), quoting);
        }
        ObjectScript::Indexes(table_id) => {
            return generate_indexes(schema, *table_id, None, quoting);
        }
        ObjectScript::Check(table_id, name) => {
            return generate_checks(schema, Some(*table_id), Some(name), quoting);
        }
        ObjectScript::Checks(table_id) => {
            return generate_checks(schema, *table_id, None, quoting);
        }
        ObjectScript::Default(table_id, name) => {
            return generate_defaults(schema, Some(*table_id), Some(name), quoting);
        }
        ObjectScript::Defaults(table_id) => {
            return generate_defaults(schema, *table_id, None, quoting);
        }
        ObjectScript::ForeignKey(table_id, name) => {
            return generate_foreign_keys(schema, Some(*table_id), Some(name), quoting);
        }
        ObjectScript::ForeignKeys(table_id) => {
            return generate_foreign_keys(schema, *table_id, None, quoting);
        }
        ObjectScript::Key(table_id, name) => {
            return generate_keys(schema, Some(*table_id), Some(name), quoting);
        }
        ObjectScript::Keys(table_id) => {
            return generate_keys(schema, *table_id, None, quoting);
        }
        ObjectScript::Trigger(table_id, name) => {
            return generate_triggers(schema, Some(*table_id), Some(name));
        }
        ObjectScript::Triggers(table_id) => return generate_triggers(schema, *table_id, None),
        ObjectScript::Sequence(name) => return generate_sequences(schema, Some(name), quoting),
        ObjectScript::Sequences => return generate_sequences(schema, None, quoting),
        ObjectScript::Procedure(name) => {
            return generate_procedures(schema, Some(name));
        }
        ObjectScript::Procedures => return generate_procedures(schema, None),
        ObjectScript::Function(name) => return generate_functions(schema, Some(name)),
        ObjectScript::Functions => return generate_functions(schema, None),
        ObjectScript::Catalog(crate::ddl::metadata::CatalogKind::DatabaseTrigger, name) => {
            return generate_database_triggers(schema, name.as_deref());
        }
        ObjectScript::Catalog(crate::ddl::metadata::CatalogKind::Domain, name) => {
            return generate_domains(schema, name.as_deref(), quoting);
        }
        ObjectScript::Catalog(crate::ddl::metadata::CatalogKind::Package, name) => {
            return generate_packages(schema, name.as_deref());
        }
        ObjectScript::Catalog(crate::ddl::metadata::CatalogKind::Exception, name) => {
            return generate_exceptions(schema, name.as_deref());
        }
        ObjectScript::Catalog(crate::ddl::metadata::CatalogKind::BlobFilter, name) => {
            return generate_blob_filters(schema, name.as_deref());
        }
        ObjectScript::Catalog(crate::ddl::metadata::CatalogKind::Collation, name) => {
            return generate_collations(schema, name.as_deref());
        }
        ObjectScript::Catalog(crate::ddl::metadata::CatalogKind::Role, name) => {
            return generate_roles(schema, name.as_deref());
        }
        ObjectScript::Catalog(crate::ddl::metadata::CatalogKind::RoleGrant, name) => {
            return generate_role_grants(schema, name.as_deref());
        }
        ObjectScript::Catalog(crate::ddl::metadata::CatalogKind::RelationGrant, name) => {
            return generate_relation_grants(schema, name.as_deref());
        }
        ObjectScript::Catalog(crate::ddl::metadata::CatalogKind::ObjectGrant, name) => {
            return generate_object_grants(schema, name.as_deref());
        }
        _ => return Err(crate::dbms::unsupported_object("Firebird")),
    }
}

fn key_clause(
    table: &Table,
    index: &crate::ddl::metadata::IndexDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if !index.constraint
        || !index.unique
        || index.columns.is_empty()
        || index.expression.is_some()
        || index.filter.is_some()
        || index.disabled
        || index.custom
        || !index.included.is_empty()
    {
        return Err(format!(
            "Constraint '{}' on '{}' has incomplete or unsupported Firebird metadata.",
            index.name, table.name
        ));
    }
    let columns = index
        .columns
        .iter()
        .map(|(name, _)| current_column(table, name))
        .collect::<Result<Vec<_>, _>>()?;
    if index.primary {
        let mut current = table
            .columns
            .iter()
            .filter(|column| column.primary_key)
            .map(|column| column.id)
            .collect::<Vec<_>>();
        let mut imported = columns.iter().map(|column| column.id).collect::<Vec<_>>();
        current.sort_unstable();
        imported.sort_unstable();
        if current != imported || columns.iter().any(|column| column.nullable) {
            return Err(format!(
                "Primary key '{}' on '{}' was changed or contains nullable columns.",
                index.name, table.name
            ));
        }
    }
    let quote = |name: &str| quote_name(name, quoting);
    let constraint = if index.unnamed || index.name.is_empty() {
        String::new()
    } else {
        format!("CONSTRAINT {} ", quote(&index.name))
    };
    let using_index = constraint_index_clause(
        index.firebird_constraint_index.as_ref(),
        &index.name,
        index.unnamed,
        &quote,
    )?;
    Ok(format!(
        "{constraint}{} ({}){using_index}",
        if index.primary {
            "PRIMARY KEY"
        } else {
            "UNIQUE"
        },
        columns
            .iter()
            .map(|column| quote(&column.name))
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

fn generate_keys(
    schema: &Schema,
    table_id: Option<u64>,
    selected: Option<&str>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let mut statements = Vec::new();
    for table in crate::ddl::object_script::tables_for(schema, table_id)? {
        let Some(metadata) = &table.native else {
            continue;
        };
        let keys = metadata
            .indexes
            .iter()
            .filter(|index| index.primary || index.constraint)
            .filter(|index| selected.is_none_or(|name| index.name == name))
            .collect::<Vec<_>>();
        if keys.is_empty() {
            continue;
        }
        if metadata.dialect != "firebird" {
            return Err(format!("Missing Firebird metadata for '{}'.", table.name));
        }
        if !metadata.unsupported.is_empty() {
            return Err(format!(
                "Cannot faithfully script keys on '{}': {}.",
                table.name,
                metadata.unsupported.join("; ")
            ));
        }
        for key in keys {
            statements.push(format!(
                "ALTER TABLE {} ADD {};",
                quote_name(&table.name, quoting),
                key_clause(table, key, quoting)?
            ));
        }
    }
    if statements.is_empty() {
        return Err(if selected.is_some() {
            "The key constraint no longer exists."
        } else {
            "No imported Firebird key constraints are available to script."
        }
        .into());
    }
    Ok(format!(
        "-- Firebird primary and unique keys only; target tables and NOT NULL columns must already exist.\n\n{}",
        statements.join("\n\n")
    ))
}

fn generate_foreign_keys(
    schema: &Schema,
    table_id: Option<u64>,
    selected: Option<&str>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let mut statements = Vec::new();
    for table in crate::ddl::object_script::tables_for(schema, table_id)? {
        let Some(metadata) = &table.native else {
            continue;
        };
        let keys = metadata
            .foreign_keys
            .iter()
            .filter(|(_, key)| selected.is_none_or(|name| key.name == name))
            .collect::<Vec<_>>();
        if keys.is_empty() {
            continue;
        }
        if metadata.dialect != "firebird" {
            return Err(format!("Missing Firebird metadata for '{}'.", table.name));
        }
        if !metadata.unsupported.is_empty() {
            return Err(format!(
                "Cannot faithfully script foreign keys on '{}': {}.",
                table.name,
                metadata.unsupported.join("; ")
            ));
        }
        for (group, key) in keys {
            let subset =
                crate::ddl::object_script::foreign_key_schema(schema, table, group, &key.name)?;
            let model = Validated::new(&subset, &Firebird)?;
            let links = model
                .foreign_keys
                .first()
                .ok_or("Foreign key has no column mappings.")?;
            statements.push(foreign_key_statement(&model, links, Some(key), quoting)?);
        }
    }
    if statements.is_empty() {
        return Err(if selected.is_some() {
            "The foreign key no longer exists."
        } else {
            "No imported Firebird foreign keys are available to script."
        }
        .into());
    }
    Ok(format!(
        "-- Firebird foreign keys only; target tables and referenced keys must already exist.\n\n{}",
        statements.join("\n\n")
    ))
}

fn foreign_key_statement(
    model: &Validated<'_>,
    group: &[&crate::diagram::Relationship],
    metadata: Option<&crate::ddl::metadata::ForeignKeyDefinition>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let first = group.first().ok_or("Foreign key has no column mappings.")?;
    let (source, _, target, _) = model.resolve(first);
    let quote = |name: &str| quote_name(name, quoting);
    let sources = group
        .iter()
        .map(|link| quote(&model.resolve(link).1.name))
        .collect::<Vec<_>>();
    let targets = group
        .iter()
        .map(|link| quote(&model.resolve(link).3.name))
        .collect::<Vec<_>>();
    let constraint = metadata
        .filter(|metadata| !metadata.unnamed && !metadata.name.is_empty())
        .map_or_else(String::new, |metadata| {
            format!("CONSTRAINT {} ", quote(&metadata.name))
        });
    let mut actions = String::new();
    if let Some(metadata) = metadata {
        if metadata.disabled
            || metadata.untrusted
            || metadata.not_for_replication
            || !metadata.match_type.is_empty()
            || !metadata.deferrable.is_empty()
            || metadata.default_target
        {
            return Err(format!(
                "Foreign key '{}' has unsupported Firebird metadata.",
                metadata.name
            ));
        }
        for (event, action) in [
            ("DELETE", &metadata.delete_action),
            ("UPDATE", &metadata.update_action),
        ] {
            let action = action.to_ascii_uppercase();
            if action.is_empty() || action == "NO ACTION" || action == "RESTRICT" {
                continue;
            }
            if !matches!(action.as_str(), "CASCADE" | "SET NULL" | "SET DEFAULT") {
                return Err(format!("Invalid Firebird foreign-key action '{action}'."));
            }
            actions.push_str(&format!(" ON {event} {action}"));
        }
    }
    let using_index = if let Some(metadata) = metadata {
        constraint_index_clause(
            metadata.firebird_constraint_index.as_ref(),
            &metadata.name,
            metadata.unnamed,
            &quote,
        )?
    } else {
        String::new()
    };
    Ok(format!(
        "ALTER TABLE {} ADD {constraint}FOREIGN KEY ({}) REFERENCES {} ({}){actions}{using_index};",
        quote(&source.name),
        sources.join(", "),
        quote(&target.name),
        targets.join(", ")
    ))
}

fn generate_defaults(
    schema: &Schema,
    table_id: Option<u64>,
    selected: Option<&str>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let mut statements = Vec::new();
    for table in crate::ddl::object_script::tables_for(schema, table_id)? {
        let Some(metadata) = &table.native else {
            continue;
        };
        let defaults = metadata
            .columns
            .iter()
            .filter_map(|(original, extra)| {
                extra
                    .default
                    .as_ref()
                    .filter(|(name, _)| selected.is_none_or(|selected| name == selected))
                    .map(|(_, expression)| (original, extra, expression))
            })
            .collect::<Vec<_>>();
        if defaults.is_empty() {
            continue;
        }
        if metadata.dialect != "firebird" {
            return Err(format!("Missing Firebird metadata for '{}'.", table.name));
        }
        if !metadata.unsupported.is_empty() {
            return Err(format!(
                "Cannot faithfully script defaults on '{}': {}.",
                table.name,
                metadata.unsupported.join("; ")
            ));
        }
        for (original, extra, expression) in defaults {
            if expression.trim().is_empty() {
                return Err(format!(
                    "The default expression of '{}.{original}' is missing.",
                    table.name
                ));
            }
            let column = current_column(table, original)?;
            if extra.computed.is_some() || extra.identity.is_some() {
                return Err(format!(
                    "Column '{}.{}' is computed or an identity column.",
                    table.name, column.name
                ));
            }
            let saved = metadata
                .original_columns
                .iter()
                .find(|saved| saved.name == *original)
                .ok_or_else(|| {
                    format!(
                        "Original column '{}.{original}' is unavailable.",
                        table.name
                    )
                })?;
            if saved.data_type != column.data_type || saved.length != column.length {
                return Err(format!(
                    "The type of '{}.{}' changed since its default was imported.",
                    table.name, column.name
                ));
            }
            statements.push(format!(
                "ALTER TABLE {} ALTER COLUMN {} SET DEFAULT {};",
                quote_name(&table.name, quoting),
                quote_name(&column.name, quoting),
                expression.trim()
            ));
        }
    }
    if statements.is_empty() {
        return Err(if selected.is_some() {
            "The column default no longer exists."
        } else {
            "No imported Firebird column defaults are available to script."
        }
        .into());
    }
    Ok(format!(
        "-- Firebird column defaults only; target tables and columns must already exist.\n\n{}",
        statements.join("\n\n")
    ))
}

fn quote_name(name: &str, quoting: IdentifierQuoting) -> String {
    if quoting == IdentifierQuoting::Always || name.to_uppercase() != name {
        Firebird.quote_identifier(name)
    } else {
        quoting.quote(name, &Firebird)
    }
}

fn check_clause(
    check: &crate::ddl::metadata::CheckDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if check.expression.trim().is_empty() {
        return Err(format!(
            "The definition of check constraint '{}' is missing.",
            check.name
        ));
    }
    if check.disabled || check.untrusted || check.not_for_replication || check.no_inherit {
        return Err(format!(
            "Check constraint '{}' has unsupported Firebird metadata.",
            check.name
        ));
    }
    let constraint = if check.unnamed || check.name.is_empty() {
        String::new()
    } else {
        format!("CONSTRAINT {} ", quote_name(&check.name, quoting))
    };
    Ok(format!("{constraint}CHECK ({})", check.expression))
}

fn generate_checks(
    schema: &Schema,
    table_id: Option<u64>,
    selected: Option<&str>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let mut statements = Vec::new();
    for table in crate::ddl::object_script::tables_for(schema, table_id)? {
        let Some(metadata) = &table.native else {
            continue;
        };
        let checks = metadata
            .checks
            .iter()
            .filter(|check| selected.is_none_or(|name| check.name == name))
            .collect::<Vec<_>>();
        if checks.is_empty() {
            continue;
        }
        if metadata.dialect != "firebird" {
            return Err(format!("Missing Firebird metadata for '{}'.", table.name));
        }
        if !metadata.unsupported.is_empty() {
            return Err(format!(
                "Cannot faithfully script checks on '{}': {}.",
                table.name,
                metadata.unsupported.join("; ")
            ));
        }
        if !columns_unchanged(table, metadata) {
            return Err(format!(
                "'{}' has imported expressions and renamed/deleted columns; update those expressions before scripting.",
                table.name
            ));
        }
        for check in checks {
            statements.push(format!(
                "ALTER TABLE {} ADD {};",
                quote_name(&table.name, quoting),
                check_clause(check, quoting)?
            ));
        }
    }
    if statements.is_empty() {
        return Err(if selected.is_some() {
            "The check constraint no longer exists."
        } else {
            "No imported Firebird check constraints are available to script."
        }
        .into());
    }
    Ok(format!(
        "-- Firebird check constraints only; target tables must already exist.\n\n{}",
        statements.join("\n\n")
    ))
}

fn generate_indexes(
    schema: &Schema,
    table_id: Option<u64>,
    selected: Option<&str>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let mut statements = Vec::new();
    for table in crate::ddl::object_script::tables_for(schema, table_id)? {
        let Some(metadata) = &table.native else {
            continue;
        };
        let indexes = metadata
            .indexes
            .iter()
            .filter(|index| !index.primary && !index.constraint)
            .filter(|index| selected.is_none_or(|name| index.name == name))
            .collect::<Vec<_>>();
        if indexes.is_empty() {
            continue;
        }
        if metadata.dialect != "firebird" {
            return Err(format!("Missing Firebird metadata for '{}'.", table.name));
        }
        if !metadata.unsupported.is_empty() {
            return Err(format!(
                "Cannot faithfully script indexes on '{}': {}.",
                table.name,
                metadata.unsupported.join("; ")
            ));
        }
        for index in indexes {
            if (index.expression.is_some() || index.filter.is_some())
                && !columns_unchanged(table, metadata)
            {
                return Err(format!(
                    "'{}' has imported expressions and renamed/deleted columns; update those expressions before scripting.",
                    table.name
                ));
            }
            statements.push(index_statement(table, index, quoting)?);
        }
    }
    if statements.is_empty() {
        return Err(if selected.is_some() {
            "The index no longer exists or belongs to a constraint."
        } else {
            "No imported standalone Firebird indexes are available to script."
        }
        .into());
    }
    Ok(format!(
        "-- Firebird indexes only; target tables must already exist.\n\n{}",
        statements.join("\n\n")
    ))
}

fn generate_domains(
    schema: &Schema,
    selected: Option<&str>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let domains = crate::ddl::metadata::select(
        &schema.catalog.domains,
        |domain| crate::ddl::metadata::qualified(&domain.schema, &domain.name),
        selected,
    );
    if domains.is_empty() {
        return Err(if selected.is_some() {
            "The domain no longer exists."
        } else {
            "No imported Firebird domains are available."
        }
        .into());
    }
    let statements = domains
        .into_iter()
        .map(|domain| {
            if !domain.unsupported.is_empty() {
                return Err(format!(
                    "Cannot faithfully script Firebird domain '{}': {}.",
                    domain.name,
                    domain.unsupported.join("; ")
                ));
            }
            if !domain.schema.is_empty() || domain.name.trim().is_empty() {
                return Err(format!(
                    "Firebird domain '{}' has invalid imported metadata.",
                    domain.name
                ));
            }
            let column = crate::diagram::Column {
                id: 0,
                name: domain.name.clone(),
                data_type: domain.base_type.clone(),
                length: None,
                primary_key: false,
                nullable: true,
            };
            let data_type = type_declaration(&column, &Firebird)?;
            let quoted_name = if quoting == IdentifierQuoting::Always
                || domain.name.to_uppercase() != domain.name
            {
                Firebird.quote_identifier(&domain.name)
            } else {
                quoting.quote(&domain.name, &Firebird)
            };
            let mut statement = format!("CREATE DOMAIN {quoted_name} AS {data_type}");
            if let Some(default) = domain.default.as_deref() {
                statement.push_str(&format!(" DEFAULT {default}"));
            }
            if domain.not_null {
                statement.push_str(" NOT NULL");
            }
            for (_, expression) in &domain.checks {
                let expression = expression.trim();
                if expression.is_empty() {
                    return Err(format!(
                        "Firebird domain '{}' has an empty CHECK expression.",
                        domain.name
                    ));
                }
                if expression
                    .get(..5)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("CHECK"))
                {
                    statement.push(' ');
                    statement.push_str(expression);
                } else {
                    statement.push_str(&format!(" CHECK ({expression})"));
                }
            }
            if let Some(collation) = domain.collation.as_deref() {
                statement.push_str(&format!(" COLLATE {}", quoting.quote(collation, &Firebird)));
            }
            statement.push(';');
            Ok(statement)
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(format!(
        "-- Firebird domains; referenced collations must already exist. Create domains before tables and routines that use them.\n\n{}",
        statements.join("\n\n")
    ))
}

pub(super) fn object_grant_statement(
    grant: &crate::ddl::metadata::ObjectGrantDefinition,
) -> Result<String, String> {
    let invalid = || {
        format!(
            "Firebird object privilege '{}' has incomplete or unsupported metadata.",
            grant.display_name()
        )
    };
    if [&grant.object, &grant.grantee, &grant.grantor]
        .iter()
        .any(|name| name.trim().is_empty() || name.contains('\0'))
        || grant.field.is_some()
    {
        return Err(invalid());
    }
    let (privilege, object_type) = match (grant.object_type, grant.privilege.as_str()) {
        (5, "X") => ("EXECUTE", "PROCEDURE"),
        (15, "X") => ("EXECUTE", "FUNCTION"),
        (18, "X") => ("EXECUTE", "PACKAGE"),
        (7, "G") => ("USAGE", "EXCEPTION"),
        (14, "G") => ("USAGE", "SEQUENCE"),
        _ => return Err(invalid()),
    };
    let grantee = match grant.grantee_type {
        Some(8) => "USER",
        Some(13) => "ROLE",
        Some(1) => "VIEW",
        Some(2) => "TRIGGER",
        Some(5) => "PROCEDURE",
        Some(15) => "FUNCTION",
        Some(18) => "PACKAGE",
        _ => return Err(invalid()),
    };
    let option = match grant.grant_option {
        Some(0) => "",
        Some(1) => " WITH GRANT OPTION",
        _ => return Err(invalid()),
    };
    Ok(format!(
        "GRANT {privilege} ON {object_type} {} TO {grantee} {}{option} GRANTED BY {};",
        Firebird.quote_identifier(&grant.object),
        Firebird.quote_identifier(&grant.grantee),
        Firebird.quote_identifier(&grant.grantor)
    ))
}

fn generate_object_grants(schema: &Schema, selected: Option<&str>) -> Result<String, String> {
    let grants = crate::ddl::metadata::select(
        &schema.catalog.object_grants,
        |item| item.display_name(),
        selected,
    );
    if grants.is_empty() {
        return Err(if selected.is_some() {
            "The object privilege no longer exists."
        } else {
            "No imported Firebird object privileges are available."
        }
        .into());
    }
    let statements = grants
        .into_iter()
        .map(object_grant_statement)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!(
        "-- Firebird object privileges; create objects first. Review grant order and grantor privileges.\n\n{}",
        statements.join("\n\n")
    ))
}

pub(super) fn relation_grant_statement(
    grant: &crate::ddl::metadata::RelationGrantDefinition,
) -> Result<String, String> {
    let invalid = || {
        format!(
            "Firebird table or view privilege '{}' has incomplete or unsupported metadata.",
            grant.display_name()
        )
    };
    if [&grant.relation, &grant.grantee, &grant.grantor]
        .iter()
        .any(|name| name.trim().is_empty() || name.contains('\0'))
    {
        return Err(invalid());
    }
    let privilege = match grant.privilege.as_str() {
        "S" => "SELECT",
        "I" => "INSERT",
        "D" => "DELETE",
        "U" => "UPDATE",
        "R" => "REFERENCES",
        _ => return Err(invalid()),
    };
    let field = match grant.field.as_deref() {
        None => String::new(),
        Some(field)
            if matches!(grant.privilege.as_str(), "U" | "R")
                && !field.trim().is_empty()
                && !field.contains('\0') =>
        {
            format!(" ({})", Firebird.quote_identifier(field))
        }
        _ => return Err(invalid()),
    };
    let grantee = match grant.grantee_type {
        Some(8) => "USER",
        Some(13) => "ROLE",
        Some(1) => "VIEW",
        Some(2) => "TRIGGER",
        Some(5) => "PROCEDURE",
        Some(15) => "FUNCTION",
        Some(18) => "PACKAGE",
        _ => return Err(invalid()),
    };
    let option = match grant.grant_option {
        Some(0) => "",
        Some(1) => " WITH GRANT OPTION",
        _ => return Err(invalid()),
    };
    Ok(format!(
        "GRANT {privilege}{field} ON {} TO {grantee} {}{option} GRANTED BY {};",
        Firebird.quote_identifier(&grant.relation),
        Firebird.quote_identifier(&grant.grantee),
        Firebird.quote_identifier(&grant.grantor)
    ))
}

fn generate_relation_grants(schema: &Schema, selected: Option<&str>) -> Result<String, String> {
    let grants = crate::ddl::metadata::select(
        &schema.catalog.relation_grants,
        |item| item.display_name(),
        selected,
    );
    if grants.is_empty() {
        return Err(if selected.is_some() {
            "The table or view privilege no longer exists."
        } else {
            "No imported Firebird table or view privileges are available."
        }
        .into());
    }
    let statements = grants
        .into_iter()
        .map(relation_grant_statement)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!(
        "-- Firebird table and view privileges; create objects first. Review grant order and grantor privileges.\n\n{}",
        statements.join("\n\n")
    ))
}

pub(super) fn role_grant_statement(
    grant: &crate::ddl::metadata::RoleGrantDefinition,
) -> Result<String, String> {
    let invalid = || {
        format!(
            "Firebird role membership '{}' has incomplete or unsupported metadata.",
            grant.display_name()
        )
    };
    if [&grant.role, &grant.grantee, &grant.grantor]
        .iter()
        .any(|name| name.trim().is_empty() || name.contains('\0'))
        || grant.object_type != Some(13)
    {
        return Err(invalid());
    }
    let grantee_type = match grant.grantee_type {
        Some(8) => "USER",
        Some(13) => "ROLE",
        _ => return Err(invalid()),
    };
    let default = match grant.field.as_deref() {
        None => "",
        Some("D") => "DEFAULT ",
        _ => return Err(invalid()),
    };
    let admin = match grant.grant_option {
        Some(0) => "",
        Some(2) => " WITH ADMIN OPTION",
        _ => return Err(invalid()),
    };
    Ok(format!(
        "GRANT {default}{} TO {grantee_type} {}{admin} GRANTED BY {};",
        Firebird.quote_identifier(&grant.role),
        Firebird.quote_identifier(&grant.grantee),
        Firebird.quote_identifier(&grant.grantor)
    ))
}

fn generate_role_grants(schema: &Schema, selected: Option<&str>) -> Result<String, String> {
    let grants = crate::ddl::metadata::select(
        &schema.catalog.role_grants,
        |item| item.display_name(),
        selected,
    );
    if grants.is_empty() {
        return Err(if selected.is_some() {
            "The role membership no longer exists."
        } else {
            "No imported Firebird role memberships are available."
        }
        .into());
    }
    let statements = grants
        .into_iter()
        .map(role_grant_statement)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!(
        "-- Firebird role memberships; create roles first. Review grant order and grantor privileges.\n\n{}",
        statements.join("\n\n")
    ))
}

pub(super) const SYSTEM_PRIVILEGES: [&str; 27] = [
    "USER_MANAGEMENT",
    "READ_RAW_PAGES",
    "CREATE_USER_TYPES",
    "USE_NBACKUP_UTILITY",
    "CHANGE_SHUTDOWN_MODE",
    "TRACE_ANY_ATTACHMENT",
    "MONITOR_ANY_ATTACHMENT",
    "ACCESS_SHUTDOWN_DATABASE",
    "CREATE_DATABASE",
    "DROP_DATABASE",
    "USE_GBAK_UTILITY",
    "USE_GSTAT_UTILITY",
    "USE_GFIX_UTILITY",
    "IGNORE_DB_TRIGGERS",
    "CHANGE_HEADER_SETTINGS",
    "SELECT_ANY_OBJECT_IN_DATABASE",
    "ACCESS_ANY_OBJECT_IN_DATABASE",
    "MODIFY_ANY_OBJECT_IN_DATABASE",
    "CHANGE_MAPPING_RULES",
    "USE_GRANTED_BY_CLAUSE",
    "GRANT_REVOKE_ON_ANY_OBJECT",
    "GRANT_REVOKE_ANY_DDL_RIGHT",
    "CREATE_PRIVILEGED_ROLES",
    "GET_DBCRYPT_INFO",
    "MODIFY_EXT_CONN_POOL",
    "REPLICATE_INTO_DATABASE",
    "PROFILE_ANY_ATTACHMENT",
];

fn generate_roles(schema: &Schema, selected: Option<&str>) -> Result<String, String> {
    let roles =
        crate::ddl::metadata::select(&schema.catalog.roles, |item| item.name.clone(), selected);
    if roles.is_empty() {
        return Err(if selected.is_some() {
            "The role no longer exists."
        } else {
            "No imported Firebird roles are available."
        }
        .into());
    }
    let statements = roles
        .into_iter()
        .map(|role| {
            if !role.unsupported.is_empty() {
                return Err(format!(
                    "Cannot faithfully script Firebird role '{}': {}.",
                    role.name,
                    role.unsupported.join("; ")
                ));
            }
            if role.name.trim().is_empty()
                || role.name.contains('\0')
                || role
                    .system_privileges
                    .iter()
                    .any(|privilege| !SYSTEM_PRIVILEGES.contains(&privilege.as_str()))
            {
                return Err(format!(
                    "Firebird role '{}' has invalid metadata.",
                    role.name
                ));
            }
            let mut statement = format!("CREATE ROLE {}", Firebird.quote_identifier(&role.name));
            if !role.system_privileges.is_empty() {
                statement.push_str(" SET SYSTEM PRIVILEGES TO ");
                statement.push_str(&role.system_privileges.join(", "));
            }
            statement.push(';');
            Ok(statement)
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(format!(
        "-- Firebird roles and system privileges only; ownership and object grants are not scripted.\n\n{}",
        statements.join("\n\n")
    ))
}

pub(super) fn collation_statement(
    collation: &crate::ddl::metadata::CollationDefinition,
) -> Result<String, String> {
    let invalid = || {
        format!(
            "Firebird collation '{}' has incomplete or invalid metadata.",
            collation.name
        )
    };
    let valid = |value: &str| !value.trim().is_empty() && !value.contains('\0');
    if !valid(&collation.name) {
        return Err(invalid());
    }
    let charset = collation
        .character_set
        .as_deref()
        .filter(|value| valid(value))
        .ok_or_else(invalid)?;
    let external = collation
        .external_name
        .as_deref()
        .filter(|value| valid(value))
        .ok_or_else(invalid)?;
    let attributes = collation
        .attributes
        .filter(|value| *value >= 0 && *value & !7 == 0)
        .ok_or_else(invalid)?;
    if collation
        .specific_attributes
        .as_deref()
        .is_some_and(|value| value.contains('\0'))
    {
        return Err(invalid());
    }
    let mut statement = format!(
        "CREATE COLLATION {} FOR {} FROM EXTERNAL ('{}') {} {} {}",
        Firebird.quote_identifier(&collation.name),
        Firebird.quote_identifier(charset),
        external.replace('\'', "''"),
        if attributes & 1 != 0 {
            "PAD SPACE"
        } else {
            "NO PAD"
        },
        if attributes & 2 != 0 {
            "CASE INSENSITIVE"
        } else {
            "CASE SENSITIVE"
        },
        if attributes & 4 != 0 {
            "ACCENT INSENSITIVE"
        } else {
            "ACCENT SENSITIVE"
        },
    );
    if let Some(specific) = collation
        .specific_attributes
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        statement.push_str(&format!(" '{}'", specific.replace('\'', "''")));
    }
    statement.push(';');
    Ok(statement)
}

fn generate_collations(schema: &Schema, selected: Option<&str>) -> Result<String, String> {
    let collations = crate::ddl::metadata::select(
        &schema.catalog.collations,
        |item| item.name.clone(),
        selected,
    );
    if collations.is_empty() {
        return Err(if selected.is_some() {
            "The collation no longer exists."
        } else {
            "No imported Firebird collations are available."
        }
        .into());
    }
    let statements = collations
        .into_iter()
        .map(collation_statement)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!(
        "-- Firebird collations; external definitions must be installed on the target server.\n\n{}",
        statements.join("\n\n")
    ))
}

pub(super) fn blob_filter_statement(
    filter: &crate::ddl::metadata::BlobFilterDefinition,
) -> Result<String, String> {
    let invalid = || {
        format!(
            "Firebird BLOB filter '{}' has incomplete or invalid metadata.",
            filter.name
        )
    };
    if filter.name.trim().is_empty() || filter.name.contains('\0') {
        return Err(invalid());
    }
    let input = filter
        .input_subtype
        .filter(|value| i16::try_from(*value).is_ok())
        .ok_or_else(invalid)?;
    let output = filter
        .output_subtype
        .filter(|value| i16::try_from(*value).is_ok())
        .ok_or_else(invalid)?;
    let module = filter
        .module
        .as_deref()
        .filter(|value| !value.trim().is_empty() && !value.contains('\0'))
        .ok_or_else(invalid)?;
    let entrypoint = filter
        .entrypoint
        .as_deref()
        .filter(|value| !value.trim().is_empty() && !value.contains('\0'))
        .ok_or_else(invalid)?;
    Ok(format!(
        "DECLARE FILTER {} INPUT_TYPE {input} OUTPUT_TYPE {output} ENTRY_POINT '{}' MODULE_NAME '{}';",
        Firebird.quote_identifier(&filter.name),
        entrypoint.replace('\'', "''"),
        module.replace('\'', "''")
    ))
}

fn generate_blob_filters(schema: &Schema, selected: Option<&str>) -> Result<String, String> {
    let filters = crate::ddl::metadata::select(
        &schema.catalog.blob_filters,
        |item| item.name.clone(),
        selected,
    );
    if filters.is_empty() {
        return Err(if selected.is_some() {
            "The BLOB filter no longer exists."
        } else {
            "No imported Firebird BLOB filters are available."
        }
        .into());
    }
    let statements = filters
        .into_iter()
        .map(blob_filter_statement)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!(
        "-- Firebird BLOB filter declarations; external libraries must be installed separately.\n\n{}",
        statements.join("\n\n")
    ))
}

fn generate_exceptions(schema: &Schema, selected: Option<&str>) -> Result<String, String> {
    let exceptions = crate::ddl::metadata::select(
        &schema.catalog.exceptions,
        |item| item.name.clone(),
        selected,
    );
    if exceptions.is_empty() {
        return Err(if selected.is_some() {
            "The exception no longer exists."
        } else {
            "No imported Firebird exceptions are available."
        }
        .into());
    }
    let statements = exceptions
        .into_iter()
        .map(|item| {
            if item.name.trim().is_empty() || item.name.contains('\0') {
                return Err("A Firebird exception has an invalid name.".to_owned());
            }
            let message = item
                .message
                .as_deref()
                .filter(|message| !message.contains('\0'))
                .ok_or_else(|| {
                    format!(
                        "The message of Firebird exception '{}' is unavailable or invalid.",
                        item.name
                    )
                })?;
            Ok(format!(
                "CREATE EXCEPTION {} '{}';",
                Firebird.quote_identifier(&item.name),
                message.replace('\'', "''")
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(format!(
        "-- Firebird exceptions; create these before routines and triggers that use them.\n\n{}",
        statements.join("\n\n")
    ))
}

fn generate_packages(schema: &Schema, selected: Option<&str>) -> Result<String, String> {
    let packages = crate::ddl::metadata::select(
        &schema.catalog.packages,
        |package| package.name.clone(),
        selected,
    );
    if packages.is_empty() {
        return Err(if selected.is_some() {
            "The package no longer exists."
        } else {
            "No imported Firebird packages are available."
        }
        .into());
    }
    let mut headers = Vec::new();
    let mut bodies = Vec::new();
    for package in packages {
        if !package.unsupported.is_empty() {
            return Err(format!(
                "Cannot faithfully script package '{}': {}.",
                package.name,
                package.unsupported.join("; ")
            ));
        }
        let header = package
            .header
            .as_deref()
            .filter(|header| !header.trim().is_empty())
            .ok_or_else(|| {
                format!(
                    "The header of Firebird package '{}' is unavailable.",
                    package.name
                )
            })?;
        headers.push(format!("{};", header.trim().trim_end_matches(';')));
        if let Some(body) = &package.body {
            if body.trim().is_empty() {
                return Err(format!(
                    "The body of Firebird package '{}' is unavailable.",
                    package.name
                ));
            }
            bodies.push(format!("{};", body.trim().trim_end_matches(';')));
        }
    }
    headers.extend(bodies);
    Ok(format!(
        "-- Firebird package headers and bodies; referenced objects must already exist. Review dependency order.\n\n{}",
        headers.join("\n\n")
    ))
}

fn generate_functions(schema: &Schema, selected: Option<&str>) -> Result<String, String> {
    let mut functions = schema
        .functions
        .iter()
        .filter(|function| selected.is_none_or(|name| function.qualified_name() == name))
        .collect::<Vec<_>>();
    functions.sort_by_cached_key(|function| function.qualified_name());
    if functions.is_empty() {
        return Err(if selected.is_some() {
            "The function no longer exists."
        } else {
            "No imported Firebird functions are available."
        }
        .into());
    }
    let statements = functions
        .into_iter()
        .map(|function| {
            if !function.unsupported.is_empty() {
                return Err(format!(
                    "Cannot faithfully script Firebird function '{}': {}.",
                    function.qualified_name(),
                    function.unsupported.join("; ")
                ));
            }
            let sql = function
                .sql
                .as_deref()
                .filter(|sql| !sql.trim().is_empty())
                .ok_or_else(|| {
                    format!(
                        "The definition of Firebird function '{}' is unavailable.",
                        function.qualified_name()
                    )
                })?;
            Ok(format!("{};", sql.trim_end().trim_end_matches(';')))
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(format!(
        "-- Firebird functions only; referenced objects must already exist.\n\n{}",
        statements.join("\n\n")
    ))
}

fn generate_database_triggers(schema: &Schema, selected: Option<&str>) -> Result<String, String> {
    let triggers = crate::ddl::metadata::select(
        &schema.catalog.database_triggers,
        |trigger| trigger.name.clone(),
        selected,
    );
    if triggers.is_empty() {
        return Err(if selected.is_some() {
            "The database trigger no longer exists."
        } else {
            "No imported Firebird database triggers are available."
        }
        .into());
    }
    let statements = triggers
        .into_iter()
        .map(|trigger| {
            if !trigger.unsupported.is_empty() {
                return Err(format!(
                    "Cannot faithfully script database trigger '{}': {}.",
                    trigger.name,
                    trigger.unsupported.join("; ")
                ));
            }
            let sql = trigger
                .sql
                .as_deref()
                .filter(|sql| !sql.trim().is_empty())
                .ok_or_else(|| {
                    format!(
                        "The definition of database trigger '{}' is unavailable.",
                        trigger.name
                    )
                })?;
            Ok(format!("{};", sql.trim_end().trim_end_matches(';')))
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(format!(
        "-- Firebird database triggers only; trigger event handlers execute in connected sessions.\n\n{}",
        statements.join("\n\n")
    ))
}

fn generate_procedures(schema: &Schema, selected: Option<&str>) -> Result<String, String> {
    let mut procedures = schema
        .procedures
        .iter()
        .filter(|procedure| selected.is_none_or(|name| procedure.qualified_name() == name))
        .collect::<Vec<_>>();
    procedures.sort_by_cached_key(|procedure| procedure.qualified_name());
    if procedures.is_empty() {
        return Err(if selected.is_some() {
            "The stored procedure no longer exists."
        } else {
            "No imported Firebird stored procedures are available."
        }
        .into());
    }
    let statements = procedures
        .into_iter()
        .map(|procedure| {
            if !procedure.unsupported.is_empty() {
                return Err(format!(
                    "Cannot faithfully script stored procedure '{}': {}.",
                    procedure.qualified_name(),
                    procedure.unsupported.join("; ")
                ));
            }
            let sql = procedure
                .sql
                .as_deref()
                .filter(|sql| !sql.trim().is_empty())
                .ok_or_else(|| {
                    format!(
                        "The definition of stored procedure '{}' is unavailable.",
                        procedure.qualified_name()
                    )
                })?;
            Ok(format!("{};", sql.trim_end().trim_end_matches(';')))
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(format!(
        "-- Firebird stored procedures only; referenced objects must already exist.\n\n{}",
        statements.join("\n\n")
    ))
}

fn generate_sequences(
    schema: &Schema,
    selected: Option<&str>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let mut sequences = schema
        .sequences
        .iter()
        .filter(|sequence| selected.is_none_or(|name| sequence.qualified_name() == name))
        .collect::<Vec<_>>();
    sequences.sort_by_cached_key(|sequence| sequence.qualified_name());
    if sequences.is_empty() {
        return Err(if selected.is_some() {
            "The sequence no longer exists."
        } else {
            "No imported sequences are available. Refresh the database or model to load sequence metadata."
        }
        .into());
    }
    let statements = sequences
        .into_iter()
        .map(|sequence| sequence_statement(sequence, quoting))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!(
        "-- Firebird sequence definitions only; runtime counter values are preserved.\n\n{}",
        statements.join("\n\n")
    ))
}

fn generate_triggers(
    schema: &Schema,
    table_id: Option<u64>,
    selected: Option<&str>,
) -> Result<String, String> {
    let tables = crate::ddl::object_script::tables_for(schema, table_id)?;
    let mut statements = Vec::new();
    for table in tables {
        let Some(metadata) = &table.native else {
            continue;
        };
        for trigger in metadata.triggers.iter().filter(|trigger| {
            selected.is_none_or(|name| {
                trigger.name == name || format!("{}.{}", trigger.schema, trigger.name) == name
            })
        }) {
            if !trigger.unsupported.is_empty() {
                return Err(format!(
                    "Cannot faithfully script Firebird trigger '{}': {}.",
                    trigger.name,
                    trigger.unsupported.join("; ")
                ));
            }
            if metadata.original_name != table.name
                || !metadata.original_columns.iter().all(|saved| {
                    table
                        .columns
                        .iter()
                        .any(|column| column.id == saved.id && column.name == saved.name)
                })
            {
                return Err(format!(
                    "'{}' has renamed table or columns. Update imported trigger SQL before scripting.",
                    table.name
                ));
            }
            let sql = trigger
                .sql
                .as_deref()
                .filter(|sql| !sql.trim().is_empty())
                .ok_or_else(|| {
                    format!("The definition of trigger '{}' is missing.", trigger.name)
                })?;
            statements.push(format!("{};", sql.trim_end().trim_end_matches(';')));
        }
    }
    if statements.is_empty() {
        return Err(if selected.is_some() {
            "The trigger no longer exists."
        } else {
            "No imported Firebird table triggers are available to script."
        }
        .into());
    }
    Ok(format!(
        "-- Firebird table triggers only; target tables and referenced objects must already exist.\n\n{}",
        statements.join("\n\n")
    ))
}

fn sequence_statement(
    sequence: &crate::ddl::metadata::SequenceDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let name = sequence.qualified_name();
    let invalid = || format!("Sequence '{name}' has unsupported or invalid Firebird metadata.");
    if !sequence.unsupported.is_empty() {
        return Err(format!(
            "Cannot faithfully script sequence '{name}': {}.",
            sequence.unsupported.join("; ")
        ));
    }
    if !sequence.schema.is_empty()
        || sequence.name.trim().is_empty()
        || !sequence.data_type.eq_ignore_ascii_case("bigint")
        || sequence.cycle
        || sequence.cache.is_some()
        || sequence.owned_by.is_some()
        || sequence.minimum.parse::<i64>().ok() != Some(i64::MIN)
        || sequence.maximum.parse::<i64>().ok() != Some(i64::MAX)
    {
        return Err(invalid());
    }
    let start = sequence.start.parse::<i64>().map_err(|_| invalid())?;
    let increment = sequence.increment.parse::<i64>().map_err(|_| invalid())?;
    if increment == 0 {
        return Err(invalid());
    }
    let current_value = sequence
        .current_value
        .as_deref()
        .ok_or_else(|| format!("Cannot preserve the current value of Firebird sequence '{name}'."))?
        .parse::<i64>()
        .map_err(|_| invalid())?;
    let quoted_name =
        if quoting == IdentifierQuoting::Always || sequence.name.to_uppercase() != sequence.name {
            Firebird.quote_identifier(&sequence.name)
        } else {
            quoting.quote(&sequence.name, &Firebird)
        };
    Ok(format!(
        "CREATE SEQUENCE {quoted_name} START WITH {start} INCREMENT BY {increment};\nSET GENERATOR {quoted_name} TO {current_value};"
    ))
}

pub fn generate_schema(
    schema: &Schema,
    quoting: IdentifierQuoting,
    selected: Option<u64>,
) -> Result<String, String> {
    let model = Validated::new(schema, &Firebird)?;
    generate(&model, quoting, selected)
}

pub fn generate(
    model: &Validated<'_>,
    quoting: IdentifierQuoting,
    selected: Option<u64>,
) -> Result<String, String> {
    let tables = model
        .schema
        .tables
        .iter()
        .filter(|table| selected.is_none_or(|id| id == table.id))
        .collect::<Vec<_>>();
    if tables.is_empty() {
        return Err(if selected.is_some() {
            "The selected table no longer exists.".into()
        } else {
            "The schema contains no tables.".into()
        });
    }

    for table in &tables {
        if let Some(metadata) = &table.native {
            if metadata.dialect != "firebird" {
                return Err(format!("Missing Firebird metadata for '{}'.", table.name));
            }
            if !metadata.unsupported.is_empty() {
                return Err(format!(
                    "Cannot faithfully script '{}': {}.",
                    table.name,
                    metadata.unsupported.join("; ")
                ));
            }
            if (!metadata.checks.is_empty()
                || metadata
                    .indexes
                    .iter()
                    .any(|index| index.expression.is_some() || index.filter.is_some())
                || metadata
                    .columns
                    .values()
                    .any(|column| column.computed.is_some()))
                && !columns_unchanged(table, metadata)
            {
                return Err(format!(
                    "'{}' has imported expressions and renamed/deleted columns; update those expressions before scripting.",
                    table.name
                ));
            }
        }
    }

    let mut domain_names = tables
        .iter()
        .flat_map(|table| table.columns.iter())
        .filter_map(|column| domain_name_from_type(&column.data_type))
        .filter(|name| {
            model
                .schema
                .catalog
                .domains
                .iter()
                .any(|domain| domain.name == *name)
        })
        .collect::<Vec<_>>();
    domain_names.sort();
    domain_names.dedup();
    let mut collation_names = std::collections::BTreeSet::new();
    for domain_name in &domain_names {
        if let Some(collation) = model
            .schema
            .catalog
            .domains
            .iter()
            .find(|domain| domain.name == *domain_name)
            .and_then(|domain| domain.collation.as_deref())
        {
            collation_names.insert(collation);
        }
    }
    for table in &tables {
        if let Some(metadata) = &table.native {
            for column in &table.columns {
                if let Some(collation) = metadata
                    .original_columns
                    .iter()
                    .find(|saved| saved.id == column.id)
                    .and_then(|saved| metadata.columns.get(&saved.name))
                    .and_then(|extra| extra.collation.as_deref())
                {
                    collation_names.insert(collation);
                }
            }
        }
    }
    let mut statements = Vec::new();
    for collation_name in collation_names {
        if let Some(collation) = model
            .schema
            .catalog
            .collations
            .iter()
            .find(|collation| collation.name == collation_name)
        {
            statements.push(collation_statement(collation)?);
        }
    }
    for domain_name in domain_names {
        let domain_script = generate_domains(model.schema, Some(&domain_name), quoting)?;
        statements.push(
            domain_script
                .split_once("\n\n")
                .map_or(domain_script.as_str(), |(_, body)| body)
                .to_owned(),
        );
    }

    let quote = |name: &str| quote_name(name, quoting);
    statements.push(TABLE_HEADER.to_owned());
    for table in &tables {
        let mut definitions = Vec::new();
        for column in &table.columns {
            let data_type = type_declaration(column, &Firebird)?;
            let domain = domain_name_from_type(&column.data_type).and_then(|name| {
                model
                    .schema
                    .catalog
                    .domains
                    .iter()
                    .find(|domain| domain.name == name)
            });
            let extra = table.native.as_ref().and_then(|metadata| {
                metadata
                    .original_columns
                    .iter()
                    .find(|saved| saved.id == column.id)
                    .and_then(|saved| metadata.columns.get(&saved.name))
            });
            let mut definition =
                if let Some(expression) = extra.and_then(|extra| extra.computed.as_ref()) {
                    format!(
                        "    {} {} COMPUTED BY ({expression})",
                        quote(&column.name),
                        quoting.format_type(&data_type, &Firebird)?
                    )
                } else {
                    format!(
                        "    {} {}",
                        quote(&column.name),
                        quoting.format_type(&data_type, &Firebird)?
                    )
                };
            if extra.and_then(|extra| extra.computed.as_ref()).is_none() {
                if extra.and_then(|extra| extra.collation.as_deref()).is_some() {
                    let type_changed = table.native.as_ref().is_some_and(|metadata| {
                        metadata
                            .original_columns
                            .iter()
                            .find(|saved| saved.id == column.id)
                            .is_some_and(|saved| {
                                saved.data_type != column.data_type || saved.length != column.length
                            })
                    });
                    if type_changed {
                        return Err(format!(
                            "Collation on '{}.{}' cannot be preserved after changing its type.",
                            table.name, column.name
                        ));
                    }
                }
                if let Some(identity) = extra.and_then(|extra| extra.identity.as_deref()) {
                    let type_changed = table.native.as_ref().is_some_and(|metadata| {
                        metadata
                            .original_columns
                            .iter()
                            .find(|saved| saved.id == column.id)
                            .is_some_and(|saved| {
                                saved.data_type != column.data_type || saved.length != column.length
                            })
                    });
                    if type_changed {
                        return Err(format!(
                            "Identity column '{}.{}' cannot change type independently of its generator.",
                            table.name, column.name
                        ));
                    }
                    definition.push_str(&format!(" {identity}"));
                }
                if let Some((_, default)) = extra.and_then(|extra| extra.default.as_ref()) {
                    definition.push_str(&format!(" DEFAULT {default}"));
                }
                if !column.nullable && !domain.is_some_and(|domain| domain.not_null) {
                    definition.push_str(" NOT NULL");
                }
                if let Some(collation) = extra.and_then(|extra| extra.collation.as_deref()) {
                    definition.push_str(&format!(" COLLATE {}", quote(collation)));
                }
            }
            definitions.push(definition);
        }

        let metadata = table.native.as_ref();
        let mut has_primary = false;
        if let Some(metadata) = metadata {
            let mut current_primary = table
                .columns
                .iter()
                .filter(|column| column.primary_key)
                .map(|column| column.id)
                .collect::<Vec<_>>();
            let mut imported_primary = metadata
                .original_columns
                .iter()
                .filter(|column| column.primary_key)
                .map(|column| column.id)
                .collect::<Vec<_>>();
            current_primary.sort_unstable();
            imported_primary.sort_unstable();
            let primary_unchanged = current_primary == imported_primary;
            for index in metadata
                .indexes
                .iter()
                .filter(|index| index.constraint && (index.primary || index.unique))
            {
                if index.primary {
                    if !primary_unchanged {
                        continue;
                    }
                    has_primary = true;
                }
                definitions.push(format!("    {}", key_clause(table, index, quoting)?));
            }
            for check in &metadata.checks {
                definitions.push(format!("    {}", check_clause(check, quoting)?));
            }
        }
        if !has_primary {
            let primary = table
                .columns
                .iter()
                .filter(|column| column.primary_key)
                .map(|column| quote(&column.name))
                .collect::<Vec<_>>();
            if !primary.is_empty() {
                definitions.push(format!("    PRIMARY KEY ({})", primary.join(", ")));
            }
        }

        if let Some(keys) = model.unique_keys.get(&table.id) {
            for key in keys {
                let mut required = key.clone();
                let represented = metadata.is_some_and(|metadata| {
                    metadata.indexes.iter().any(|index| {
                        if !index.constraint || !index.unique || index.primary {
                            return false;
                        }
                        let mut actual = index
                            .columns
                            .iter()
                            .filter_map(|(name, _)| {
                                metadata
                                    .original_columns
                                    .iter()
                                    .find(|column| column.name == *name)
                                    .map(|column| column.id)
                            })
                            .collect::<Vec<_>>();
                        actual.sort_unstable();
                        required.sort_unstable();
                        actual == required
                    })
                });
                if represented {
                    continue;
                }
                let columns = key
                    .iter()
                    .map(|id| {
                        table
                            .columns
                            .iter()
                            .find(|column| column.id == *id)
                            .map(|column| quote(&column.name))
                            .ok_or("Validated unique-key column is missing.")
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                definitions.push(format!("    UNIQUE ({})", columns.join(", ")));
            }
        }

        let (temporary, storage) = match metadata.map(|metadata| metadata.storage.as_str()) {
            None | Some("") => ("", ""),
            Some("ON COMMIT PRESERVE ROWS") => ("GLOBAL TEMPORARY ", " ON COMMIT PRESERVE ROWS"),
            Some("ON COMMIT DELETE ROWS") => ("GLOBAL TEMPORARY ", " ON COMMIT DELETE ROWS"),
            Some(storage) => {
                return Err(format!(
                    "Unsupported Firebird table storage '{storage}' on '{}'.",
                    table.name
                ));
            }
        };
        let sql_security = match metadata.and_then(|metadata| metadata.sql_security_definer) {
            Some(true) => " SQL SECURITY DEFINER",
            Some(false) => " SQL SECURITY INVOKER",
            None => "",
        };
        // Firebird 5 requires ALTER TABLE to combine a GTT lifetime with SQL SECURITY.
        let inline_security = if temporary.is_empty() {
            sql_security
        } else {
            ""
        };
        statements.push(format!(
            "CREATE {temporary}TABLE {} (\n{}\n){storage}{inline_security};",
            quote(&table.name),
            definitions.join(",\n")
        ));
        if !temporary.is_empty() && !sql_security.is_empty() {
            statements.push(format!(
                "ALTER TABLE {} ALTER{};",
                quote(&table.name),
                sql_security
            ));
        }
    }

    for group in &model.foreign_keys {
        let (source, _, _, _) = model.resolve(group[0]);
        if selected.is_some_and(|id| id != source.id) {
            continue;
        }
        let metadata = source.native.as_ref().and_then(|metadata| {
            group[0]
                .foreign_key
                .as_ref()
                .and_then(|part| metadata.foreign_keys.get(&part.group))
        });
        statements.push(foreign_key_statement(model, group, metadata, quoting)?);
    }

    for table in &tables {
        let Some(metadata) = &table.native else {
            continue;
        };
        for index in metadata
            .indexes
            .iter()
            .filter(|index| !index.constraint && !index.primary)
        {
            statements.push(index_statement(table, index, quoting)?);
        }
    }

    Ok(statements.join("\n\n"))
}

fn constraint_index_clause(
    index: Option<&crate::ddl::metadata::FirebirdConstraintIndex>,
    constraint_name: &str,
    unnamed: bool,
    quote: &impl Fn(&str) -> String,
) -> Result<String, String> {
    let Some(index) = index else {
        return Ok(String::new());
    };
    if index.name.trim().is_empty() {
        return Err(format!(
            "Firebird constraint '{constraint_name}' has no backing index name."
        ));
    }
    let generated = unnamed
        && ["RDB$PRIMARY", "RDB$FOREIGN", "RDB$"].iter().any(|prefix| {
            index.name.strip_prefix(prefix).is_some_and(|suffix| {
                !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
            })
        });
    if generated {
        if index.descending {
            return Err(format!(
                "Firebird constraint '{constraint_name}' has a descending system-named index that cannot be scripted faithfully."
            ));
        }
        return Ok(String::new());
    }
    if !index.descending && index.name == constraint_name && !unnamed {
        return Ok(String::new());
    }
    Ok(format!(
        " USING {}INDEX {}",
        if index.descending { "DESCENDING " } else { "" },
        quote(&index.name)
    ))
}

fn domain_name_from_type(data_type: &str) -> Option<String> {
    let data_type = data_type.trim();
    if let Some(quoted) = data_type
        .strip_prefix('"')
        .and_then(|name| name.strip_suffix('"'))
    {
        Some(quoted.replace("\"\"", "\""))
    } else if !data_type.is_empty()
        && data_type
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
    {
        Some(data_type.to_owned())
    } else {
        None
    }
}

fn columns_unchanged(table: &Table, metadata: &crate::ddl::metadata::TableDefinition) -> bool {
    metadata.original_columns.iter().all(|saved| {
        table
            .columns
            .iter()
            .any(|column| column.id == saved.id && column.name == saved.name)
    })
}

fn index_statement(
    table: &Table,
    index: &crate::ddl::metadata::IndexDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if index.name.is_empty()
        || (index.columns.is_empty() && index.expression.is_none())
        || (index.expression.is_some() && !index.columns.is_empty())
    {
        return Err(format!(
            "Index metadata for '{}' on '{}' is incomplete.",
            index.name, table.name
        ));
    }
    if index.custom || !index.included.is_empty() {
        return Err(format!(
            "Index '{}' on '{}' uses unsupported Firebird index features.",
            index.name, table.name
        ));
    }
    let quote = |name: &str| {
        if quoting == IdentifierQuoting::Always || name.to_uppercase() != name {
            Firebird.quote_identifier(name)
        } else {
            quoting.quote(name, &Firebird)
        }
    };
    let filter = match index.filter.as_deref() {
        Some(filter) if filter.trim().is_empty() => {
            return Err(format!(
                "Partial index '{}' on '{}' has an empty condition.",
                index.name, table.name
            ));
        }
        Some(filter) => format!(" WHERE {}", filter.trim()),
        None => String::new(),
    };
    if let Some(expression) = index.expression.as_deref() {
        if expression.trim().is_empty() {
            return Err(format!(
                "Expression metadata for index '{}' on '{}' is empty.",
                index.name, table.name
            ));
        }
        let descending = index.kind.eq_ignore_ascii_case("DESCENDING");
        if !descending && !index.kind.eq_ignore_ascii_case("ASCENDING") {
            return Err(format!(
                "Index '{}' on '{}' has unsupported Firebird kind '{}'.",
                index.name, table.name, index.kind
            ));
        }
        return Ok(format!(
            "CREATE {}{}INDEX {} ON {} COMPUTED BY ({}){};{}",
            if index.unique { "UNIQUE " } else { "" },
            if descending { "DESCENDING " } else { "" },
            quote(&index.name),
            quote(&table.name),
            expression.trim(),
            filter,
            if index.disabled {
                format!("\nALTER INDEX {} INACTIVE;", quote(&index.name))
            } else {
                String::new()
            }
        ));
    }
    let descending = index.columns.iter().any(|(_, descending)| *descending);
    if descending && index.columns.iter().any(|(_, descending)| !descending) {
        return Err(format!(
            "Index '{}' mixes sort directions unsupported by Firebird.",
            index.name
        ));
    }
    let columns = index
        .columns
        .iter()
        .map(|(name, _)| current_column(table, name).map(|column| quote(&column.name)))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!(
        "CREATE {}{}INDEX {} ON {} ({}){};{}",
        if index.unique { "UNIQUE " } else { "" },
        if descending { "DESCENDING " } else { "" },
        quote(&index.name),
        quote(&table.name),
        columns.join(", "),
        filter,
        if index.disabled {
            format!("\nALTER INDEX {} INACTIVE;", quote(&index.name))
        } else {
            String::new()
        }
    ))
}
