use crate::{
    dbms::DatabaseSystem,
    ddl::{
        identifier_quoting::IdentifierQuoting, metadata::CatalogKind, object_script::ObjectScript,
    },
    diagram::models::{Dbms, Schema},
};

pub fn generate(
    schema: &Schema,
    object: &ObjectScript,
    quoting: IdentifierQuoting,
    dialect: &dyn DatabaseSystem,
) -> Result<String, String> {
    let ObjectScript::Catalog(CatalogKind::DatabaseGrant, selected) = object else {
        return Err("Not a MySQL/MariaDB database privilege selection.".into());
    };
    if schema.refresh_baseline.as_deref() != Some(schema.definition_key(true).as_str()) {
        return Err("Imported MySQL/MariaDB metadata has been edited; refresh it before scripting database privileges.".into());
    }
    let mut grants = schema
        .catalog
        .database_grants
        .iter()
        .filter(|grant| {
            selected
                .as_ref()
                .is_none_or(|name| grant.display_name() == *name)
        })
        .collect::<Vec<_>>();
    grants.sort_by_key(|grant| grant.display_name());
    if grants.is_empty() {
        return Err("No matching imported MySQL/MariaDB database privileges are available.".into());
    }
    let mut identities = std::collections::HashSet::new();
    let mut statements = Vec::new();
    for grant in grants {
        if !identities.insert((&grant.database, &grant.grantee, &grant.privilege)) {
            return Err("Duplicate MySQL/MariaDB database privilege metadata.".into());
        }
        let allowed = [
            "ALTER",
            "ALTER ROUTINE",
            "CREATE",
            "CREATE ROUTINE",
            "CREATE TEMPORARY TABLES",
            "CREATE VIEW",
            "DELETE",
            "DELETE HISTORY",
            "DROP",
            "EVENT",
            "EXECUTE",
            "INDEX",
            "INSERT",
            "LOCK TABLES",
            "REFERENCES",
            "SELECT",
            "SHOW VIEW",
            "TRIGGER",
            "UPDATE",
        ];
        if !allowed.contains(&grant.privilege.as_str())
            || (grant.privilege == "DELETE HISTORY" && dialect.dbms() != Dbms::MariaDb)
            || grant.database.is_empty()
            || grant.database.contains('\\')
            || !matches!(grant.grant_option, Some(0 | 1))
        {
            return Err(format!(
                "Unsupported MySQL/MariaDB database privilege metadata for '{}'.",
                grant.database
            ));
        }
        let option = if grant.grant_option == Some(1) {
            " WITH GRANT OPTION"
        } else {
            ""
        };
        let database = grant.database.replace('%', "\\%").replace('_', "\\_");
        statements.push(format!(
            "GRANT {} ON {}.* TO {}{option};",
            grant.privilege,
            quoting.quote(&database, dialect),
            super::grant::account(&grant.grantee, dialect)?
        ));
    }
    Ok(format!(
        "-- Direct privileges on the imported database only, not a complete security backup.\n\
         -- The database and recipient accounts must already exist. Execute with grant authority.\n\
         -- Grants are additive: existing privileges are not revoked. The executing account is the new grantor.\n\
         -- Roles, memberships, global privileges, partial revokes and grant chains are not reproduced.\n{}",
        statements.join("\n\n")
    ))
}
