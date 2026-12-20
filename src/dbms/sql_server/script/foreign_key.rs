use crate::dbms::sql_server::SQL_SERVER;
use crate::ddl::{
    Validated, identifier_quoting::IdentifierQuoting, metadata::ForeignKeyDefinition,
};
use crate::diagram::Relationship;

pub fn statements(
    model: &Validated<'_>,
    group: &[&Relationship],
    extra: Option<&ForeignKeyDefinition>,
    quoting: IdentifierQuoting,
) -> Result<Vec<String>, String> {
    let first = group.first().ok_or("Foreign key has no column mappings.")?;
    let (source, _, target, _) = model.resolve(first);
    let quote = |name: &str| quoting.quote(name, SQL_SERVER);
    let constraint = extra.map_or(String::new(), |extra| {
        format!("CONSTRAINT {} ", quote(&extra.name))
    });
    let mut actions = String::new();
    if let Some(extra) = extra {
        for (event, action) in [
            ("DELETE", &extra.delete_action),
            ("UPDATE", &extra.update_action),
        ] {
            if !action.is_empty() && action != "NO_ACTION" {
                if !matches!(action.as_str(), "CASCADE" | "SET_NULL" | "SET_DEFAULT") {
                    return Err("Invalid foreign-key action metadata.".into());
                }
                actions.push_str(&format!(" ON {event} {}", action.replace('_', " ")));
            }
        }
        if extra.not_for_replication {
            actions.push_str(" NOT FOR REPLICATION");
        }
    }
    let target_name = crate::dbms::sql_server::dialect::table_name(source, quoting)?;
    let mut statements = vec![format!(
        "ALTER TABLE {target_name} WITH {} ADD {constraint}FOREIGN KEY ({}) REFERENCES {} ({}){actions};",
        if extra.is_some_and(|extra| extra.disabled || extra.untrusted) {
            "NOCHECK"
        } else {
            "CHECK"
        },
        group
            .iter()
            .map(|link| quote(&model.resolve(link).1.name))
            .collect::<Vec<_>>()
            .join(", "),
        crate::dbms::sql_server::dialect::table_name(target, quoting)?,
        group
            .iter()
            .map(|link| quote(&model.resolve(link).3.name))
            .collect::<Vec<_>>()
            .join(", ")
    )];
    if let Some(extra) = extra {
        statements.push(format!(
            "ALTER TABLE {target_name} {} CONSTRAINT {};",
            if extra.disabled { "NOCHECK" } else { "CHECK" },
            quote(&extra.name)
        ));
    }
    Ok(statements)
}
