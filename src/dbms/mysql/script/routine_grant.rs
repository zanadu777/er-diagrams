use crate::{
    dbms::DatabaseSystem,
    ddl::{
        identifier_quoting::IdentifierQuoting, metadata::CatalogKind, object_script::ObjectScript,
    },
    diagram::models::Schema,
};

pub fn generate(
    schema: &Schema,
    object: &ObjectScript,
    quoting: IdentifierQuoting,
    dialect: &dyn DatabaseSystem,
) -> Result<String, String> {
    let ObjectScript::Catalog(CatalogKind::ObjectGrant, selected) = object else {
        return Err("Not a MySQL/MariaDB routine privilege selection.".into());
    };
    if schema.refresh_baseline.as_deref() != Some(schema.definition_key(true).as_str()) {
        return Err("Imported MySQL/MariaDB metadata has been edited; refresh it before scripting privileges.".into());
    }
    let mut grants = schema
        .catalog
        .object_grants
        .iter()
        .filter(|grant| {
            selected
                .as_ref()
                .is_none_or(|name| grant.display_name() == *name)
        })
        .collect::<Vec<_>>();
    grants.sort_by_key(|grant| grant.display_name());
    if grants.is_empty() {
        return Err("No matching imported MySQL/MariaDB routine privileges are available.".into());
    }
    let mut identities = std::collections::HashSet::new();
    let mut statements = Vec::new();
    for grant in grants {
        if !identities.insert((
            grant.object_type,
            &grant.object,
            &grant.grantee,
            &grant.privilege,
        )) {
            return Err("Duplicate MySQL/MariaDB routine privilege metadata.".into());
        }
        if !matches!(
            grant.privilege.as_str(),
            "EXECUTE" | "ALTER ROUTINE" | "GRANT OPTION"
        ) || (grant.privilege == "GRANT OPTION" && grant.grant_option != Some(1))
            || grant.field.is_some()
            || grant.grantee_type.is_some()
            || !grant.grantor.is_empty()
            || !matches!(grant.grant_option, Some(0 | 1))
        {
            return Err(format!(
                "Unsupported MySQL/MariaDB routine privilege metadata for '{}'.",
                grant.object
            ));
        }
        let (kind, count) = match grant.object_type {
            5 => (
                "PROCEDURE",
                schema
                    .procedures
                    .iter()
                    .filter(|routine| routine.schema.is_empty() && routine.name == grant.object)
                    .count(),
            ),
            15 => (
                "FUNCTION",
                schema
                    .functions
                    .iter()
                    .filter(|routine| routine.schema.is_empty() && routine.name == grant.object)
                    .count(),
            ),
            _ => return Err("Unsupported MySQL/MariaDB routine privilege object type.".into()),
        };
        if count != 1 {
            return Err(format!(
                "Privilege target {kind} '{}' is missing or ambiguous in the imported database.",
                grant.object
            ));
        }
        let option = if grant.grant_option == Some(1) {
            " WITH GRANT OPTION"
        } else {
            ""
        };
        statements.push(format!(
            "GRANT {} ON {kind} {} TO {}{option};",
            if grant.privilege == "GRANT OPTION" {
                "USAGE"
            } else {
                &grant.privilege
            },
            quoting.quote(&grant.object, dialect),
            super::grant::account(&grant.grantee, dialect)?
        ));
    }
    Ok(format!(
        "-- Direct procedure/function grants from mysql.procs_priv, not a complete security backup.\n\
         -- Select the target database. Routines and recipient accounts must already exist; execute with grant authority.\n\
         -- Grants are additive: existing privileges are not revoked. The executing account is the new grantor.\n\
         -- Roles, memberships, database/global grants, partial revokes and grant chains are not reproduced.\n{}",
        statements.join("\n\n")
    ))
}
