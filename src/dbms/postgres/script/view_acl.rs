use crate::{
    dbms::postgres::POSTGRES,
    ddl::{identifier, identifier_quoting::IdentifierQuoting},
    diagram::models::{DatabaseView, PostgresMaterializedGrant, PostgresMaterializedView},
};
use std::collections::HashSet;

use super::view::comment_literal as literal;

pub(super) fn statement(
    view: &DatabaseView,
    metadata: &PostgresMaterializedView,
) -> Result<String, String> {
    let owner = metadata
        .owner
        .as_deref()
        .ok_or("PostgreSQL ACL replay requires an imported owner.")?;
    let schema = view
        .schema_name
        .as_deref()
        .ok_or("PostgreSQL ACL replay requires a schema-qualified view.")?;
    identifier(owner, POSTGRES)?;
    identifier(schema, POSTGRES)?;
    let quote = |name: &str| IdentifierQuoting::Always.quote(name, POSTGRES);
    let target = format!("{}.{}", quote(schema), quote(&view.name));
    let target_literal = literal(&target)?;
    let owner_literal = literal(owner)?;
    let mut scopes = vec![format!(
        "(NULL::text, {})",
        match &metadata.acl {
            Some(acl) => format!("{}::pg_catalog.aclitem[]", literal(acl)?),
            None => "NULL::pg_catalog.aclitem[]".into(),
        }
    )];
    let mut columns = HashSet::new();
    for column in &metadata.columns {
        if !columns.insert(&column.name) {
            return Err("Duplicate PostgreSQL ACL column metadata.".into());
        }
        if let Some(acl) = &column.acl {
            identifier(&column.name, POSTGRES)?;
            scopes.push(format!(
                "({}, {}::pg_catalog.aclitem[])",
                literal(&column.name)?,
                literal(acl)?
            ));
        }
    }

    let mut keys = HashSet::new();
    for grant in &metadata.grants {
        identifier(&grant.grantor, POSTGRES)?;
        if let Some(grantee) = &grant.grantee {
            identifier(grantee, POSTGRES)?;
        } else if grant.grantable {
            return Err("PostgreSQL PUBLIC cannot receive a grant option.".into());
        }
        match &grant.column {
            Some(column) => {
                if !metadata
                    .columns
                    .iter()
                    .any(|saved| saved.name == *column && saved.acl.is_some())
                {
                    return Err("A PostgreSQL column grant has no matching explicit ACL.".into());
                }
                if !matches!(
                    grant.privilege.as_str(),
                    "SELECT" | "INSERT" | "UPDATE" | "REFERENCES"
                ) {
                    return Err("Unsupported PostgreSQL column privilege.".into());
                }
            }
            None => {
                if metadata.acl.is_none() {
                    return Err("A PostgreSQL object grant has no matching explicit ACL.".into());
                }
                if !matches!(
                    grant.privilege.as_str(),
                    "SELECT"
                        | "INSERT"
                        | "UPDATE"
                        | "DELETE"
                        | "TRUNCATE"
                        | "REFERENCES"
                        | "TRIGGER"
                        | "MAINTAIN"
                ) {
                    return Err("Unsupported PostgreSQL object privilege.".into());
                }
            }
        }
        if !keys.insert((
            &grant.column,
            &grant.grantor,
            &grant.grantee,
            &grant.privilege,
        )) {
            return Err("Duplicate PostgreSQL ACL grant metadata.".into());
        }
    }
    let structured =
        if metadata.grants.is_empty() {
            "SELECT NULL::text, 0::oid, 0::oid, NULL::text, false WHERE false".into()
        } else {
            // Resolve names by equality so dots, quotes, and case never acquire regrole syntax.
            let rows = metadata.grants.iter().map(|grant| {
            Ok(format!("({}, (SELECT oid FROM pg_catalog.pg_roles WHERE rolname = {}), {}, {}, {})",
                grant.column.as_deref().map(literal).transpose()?.unwrap_or("NULL::text".into()),
                literal(&grant.grantor)?,
                grant.grantee.as_deref().map(|name| literal(name).map(|name|
                    format!("(SELECT oid FROM pg_catalog.pg_roles WHERE rolname = {name})")))
                    .transpose()?.unwrap_or("0::oid".into()),
                literal(&grant.privilege)?, grant.grantable))
        }).collect::<Result<Vec<_>, String>>()?;
            format!("VALUES {}", rows.join(",\n"))
        };

    let mut pending: Vec<_> = metadata.grants.iter().collect();
    let mut ordered: Vec<&PostgresMaterializedGrant> = Vec::new();
    while !pending.is_empty() {
        let Some(position) = pending.iter().position(|grant| {
            grant.grantor == owner
                || ordered.iter().any(|parent| {
                    parent.grantable
                        && parent.grantee.as_deref() == Some(grant.grantor.as_str())
                        && parent.privilege == grant.privilege
                        && (parent.column.is_none() || parent.column == grant.column)
                })
        }) else {
            return Err("Cannot order PostgreSQL grant chain: a grantor has no modeled grant-option path from the owner; role-membership-dependent chains require review.".into());
        };
        ordered.push(pending.remove(position));
    }
    let mut replay = Vec::new();
    for grant in ordered {
        let privilege = match &grant.column {
            Some(column) => format!("{} ({})", grant.privilege, quote(column)),
            None => grant.privilege.clone(),
        };
        let grantee = grant
            .grantee
            .as_deref()
            .map(quote)
            .unwrap_or("PUBLIC".into());
        replay.push(format!(
            "EXECUTE {};\nEXECUTE {};",
            literal(&format!("SET LOCAL ROLE {}", quote(&grant.grantor)))?,
            literal(&format!(
                "GRANT {privilege} ON TABLE {target} TO {grantee}{}",
                if grant.grantable {
                    " WITH GRANT OPTION"
                } else {
                    ""
                }
            ))?
        ));
    }
    let scopes = format!("VALUES {}", scopes.join(",\n"));
    let raw = format!(
        "SELECT s.column_name, a.grantor, a.grantee, a.privilege_type, a.is_grantable \
         FROM ({scopes}) s(column_name, acl) CROSS JOIN LATERAL pg_catalog.aclexplode( \
         CASE WHEN pg_catalog.cardinality(s.acl) > 0 THEN s.acl END) a"
    );
    let expected = format!(
        "SELECT s.column_name, a.grantor, a.grantee, a.privilege_type, a.is_grantable \
         FROM ({scopes}) s(column_name, acl) CROSS JOIN LATERAL (SELECT \
         CASE WHEN s.column_name IS NULL THEN COALESCE(s.acl, pg_catalog.acldefault('r', owner_oid)) ELSE s.acl END AS acl) e \
         CROSS JOIN LATERAL pg_catalog.aclexplode(CASE WHEN pg_catalog.cardinality(e.acl) > 0 THEN e.acl END) a"
    );
    let actual = format!(
        "SELECT s.column_name, a.grantor, a.grantee, a.privilege_type, a.is_grantable \
         FROM (SELECT NULL::text AS column_name, COALESCE(c.relacl, pg_catalog.acldefault('r', c.relowner)) AS acl \
         FROM pg_catalog.pg_class c WHERE c.oid = target_oid \
         UNION ALL SELECT attname::text, attacl FROM pg_catalog.pg_attribute \
         WHERE attrelid = target_oid AND attnum > 0 AND NOT attisdropped) s \
         CROSS JOIN LATERAL pg_catalog.aclexplode(s.acl) a"
    );
    let clear = if metadata.acl.is_some() {
        format!(
            "EXECUTE {};",
            literal(&format!(
                "REVOKE ALL PRIVILEGES ON TABLE {target} FROM {}",
                quote(owner)
            ))?
        )
    } else {
        String::new()
    };
    let body = format!(
        "DECLARE
    target_oid oid := {target_literal}::pg_catalog.regclass;
    owner_oid oid := (SELECT oid FROM pg_catalog.pg_roles WHERE rolname = {owner_literal});
    previous_role text := pg_catalog.current_setting('role');
BEGIN
    IF owner_oid IS NULL OR NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_class c WHERE c.oid = target_oid AND c.relowner = owner_oid
        AND COALESCE(c.relacl, pg_catalog.acldefault('r', c.relowner)) = pg_catalog.acldefault('r', c.relowner)
    ) OR EXISTS (
        SELECT 1 FROM pg_catalog.pg_attribute WHERE attrelid = target_oid AND attacl IS NOT NULL
    ) THEN
        RAISE EXCEPTION 'Cannot restore materialized-view ACL: target default privileges must match PostgreSQL defaults';
    END IF;
    IF EXISTS (
        (({raw}) EXCEPT ALL ({structured}))
        UNION ALL (({structured}) EXCEPT ALL ({raw}))
    ) THEN
        RAISE EXCEPTION 'PostgreSQL raw and structured ACL metadata disagree, or a required role is missing';
    END IF;
    EXECUTE {set_owner};
    {clear}
    {replay}
    PERFORM pg_catalog.set_config('role', previous_role, true);
    IF EXISTS (
        (({actual}) EXCEPT ALL ({expected}))
        UNION ALL (({expected}) EXCEPT ALL ({actual}))
    ) THEN
        RAISE EXCEPTION 'PostgreSQL ACL replay did not preserve all grantors, grantees, privileges and grant options';
    END IF;
EXCEPTION WHEN OTHERS THEN
    PERFORM pg_catalog.set_config('role', previous_role, true);
    RAISE;
END;",
        set_owner = literal(&format!("SET LOCAL ROLE {}", quote(owner)))?,
        replay = replay.join("\n    "),
    );
    Ok(format!(
        "-- ACL replay requires permission to SET ROLE to every grantor; target roles must already exist.\nDO {};",
        literal(&body)?
    ))
}
