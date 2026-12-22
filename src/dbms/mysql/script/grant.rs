use crate::{
    dbms::DatabaseSystem,
    ddl::{
        identifier_quoting::IdentifierQuoting,
        metadata::{CatalogKind, RelationGrantDefinition},
        object_script::ObjectScript,
    },
    diagram::models::Schema,
};

pub(super) fn account(grantee: &str, dialect: &dyn DatabaseSystem) -> Result<String, String> {
    let (user, host) = grantee
        .strip_prefix('\'')
        .and_then(|value| value.strip_suffix('\''))
        .and_then(|value| value.split_once("'@'"))
        .ok_or("Unsupported or ambiguous MySQL/MariaDB grant account.")?;
    // INFORMATION_SCHEMA's display form is not an escaping contract. Reject
    // ambiguous account names instead of guessing how to decode quote escapes.
    if user.contains(['\'', '\\', '\0'])
        || host.contains(['\'', '\\', '\0'])
        || user.is_empty()
        || host.is_empty()
    {
        return Err("Ambiguous, anonymous or role-only MySQL/MariaDB grant accounts cannot yet be scripted.".into());
    }
    Ok(format!(
        "{}@{}",
        dialect.quote_identifier(user),
        dialect.quote_identifier(host)
    ))
}

fn statement(
    schema: &Schema,
    grant: &RelationGrantDefinition,
    quoting: IdentifierQuoting,
    dialect: &dyn DatabaseSystem,
) -> Result<String, String> {
    let allowed = if grant.field.is_some() {
        &["SELECT", "INSERT", "UPDATE", "REFERENCES"][..]
    } else {
        &[
            "ALTER",
            "CREATE",
            "CREATE VIEW",
            "DELETE",
            "DELETE HISTORY",
            "DROP",
            "INDEX",
            "INSERT",
            "REFERENCES",
            "SELECT",
            "SHOW VIEW",
            "TRIGGER",
            "UPDATE",
        ][..]
    };
    if !allowed.contains(&grant.privilege.as_str())
        || (grant.privilege == "DELETE HISTORY"
            && dialect.dbms() != crate::diagram::models::Dbms::MariaDb)
        || !grant.grantor.is_empty()
        || grant.grantee_type.is_some()
        || !matches!(grant.grant_option, Some(0 | 1))
    {
        return Err(format!(
            "Unsupported MySQL/MariaDB privilege metadata for '{}'.",
            grant.relation
        ));
    }
    let tables: Vec<_> = schema
        .tables
        .iter()
        .filter(|table| table.schema_name.is_none() && table.name == grant.relation)
        .collect();
    let views: Vec<_> = schema
        .views
        .iter()
        .filter(|view| view.schema_name.is_none() && view.name == grant.relation)
        .collect();
    let sequences: Vec<_> = schema
        .sequences
        .iter()
        .filter(|sequence| sequence.schema.is_empty() && sequence.name == grant.relation)
        .collect();
    if tables.len() + views.len() + sequences.len() != 1 {
        return Err(format!(
            "Privilege target '{}' is missing or ambiguous in the imported database.",
            grant.relation
        ));
    }
    if !sequences.is_empty()
        && (dialect.dbms() != crate::diagram::models::Dbms::MariaDb || grant.field.is_some())
    {
        return Err("Only whole-object MariaDB sequence privileges can be scripted.".into());
    }
    if let Some(column) = &grant.field {
        if column.is_empty()
            || tables
                .first()
                .is_some_and(|table| !table.columns.iter().any(|saved| saved.name == *column))
        {
            return Err(format!(
                "Privilege column '{}.{column}' is unavailable.",
                grant.relation
            ));
        }
    }
    let columns = grant
        .field
        .as_ref()
        .map(|column| format!(" ({})", quoting.quote(column, dialect)))
        .unwrap_or_default();
    let option = if grant.grant_option == Some(1) {
        " WITH GRANT OPTION"
    } else {
        ""
    };
    Ok(format!(
        "GRANT {}{columns} ON {} TO {}{option};",
        grant.privilege,
        quoting.quote(&grant.relation, dialect),
        account(&grant.grantee, dialect)?
    ))
}

pub fn generate(
    schema: &Schema,
    object: &ObjectScript,
    quoting: IdentifierQuoting,
    dialect: &dyn DatabaseSystem,
) -> Result<String, String> {
    let ObjectScript::Catalog(CatalogKind::RelationGrant, selected) = object else {
        return Err("Not a MySQL/MariaDB relation privilege selection.".into());
    };
    if schema.refresh_baseline.as_deref() != Some(schema.definition_key(true).as_str()) {
        return Err("Imported MySQL/MariaDB metadata has been edited; refresh it before scripting privileges.".into());
    }
    let mut grants = schema
        .catalog
        .relation_grants
        .iter()
        .filter(|grant| {
            selected
                .as_ref()
                .is_none_or(|selected| grant.display_name() == *selected)
        })
        .collect::<Vec<_>>();
    // Grant-option variants of the same privilege are duplicates, not upgrades.
    let mut identities = std::collections::HashSet::new();
    for grant in &grants {
        if !identities.insert((
            &grant.relation,
            &grant.field,
            &grant.grantee,
            &grant.privilege,
        )) {
            return Err("Duplicate MySQL/MariaDB privilege metadata.".into());
        }
    }
    grants.sort_by_key(|grant| grant.display_name());
    if grants.is_empty() {
        return Err("No matching imported MySQL/MariaDB relation privileges are available.".into());
    }
    let statements = grants
        .into_iter()
        .map(|grant| statement(schema, grant, quoting, dialect))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!(
        "-- Visible direct table/view, MariaDB sequence and column grants only, not a complete security backup.\n\
         -- Select the target database. Objects and user accounts must already exist; execute with grant authority.\n\
         -- Grants are additive: existing privileges are not revoked. The executing account is the new grantor.\n\
         -- Roles, memberships, database/global/routine privileges, partial revokes and grant chains are not reproduced.\n{}",
        statements.join("\n\n")
    ))
}
