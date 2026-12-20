use super::check::constraint_name;
use crate::dbms::sqlite::SQLITE;
use crate::ddl::Validated;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::metadata::ForeignKeyDefinition;
use crate::diagram::Relationship;

/// The table-level `FOREIGN KEY` clause of one foreign key.
pub fn foreign_key_clause(
    model: &Validated<'_>,
    group: &[&Relationship],
    extra: Option<&ForeignKeyDefinition>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let quote = |name: &str| quoting.quote(name, SQLITE);
    let first = group.first().ok_or("Foreign key has no column mappings.")?;
    let (_, _, target, _) = model.resolve(first);
    let mut clauses = String::new();
    if let Some(extra) = extra {
        if !extra.match_type.is_empty() {
            if !matches!(
                extra.match_type.as_str(),
                "MATCH SIMPLE" | "MATCH FULL" | "MATCH PARTIAL"
            ) {
                return Err("Invalid foreign-key match metadata.".into());
            }
            clauses.push_str(&format!(" {}", extra.match_type));
        }
        for (event, action) in [
            ("DELETE", &extra.delete_action),
            ("UPDATE", &extra.update_action),
        ] {
            if !action.is_empty() && action != "NO_ACTION" {
                if !matches!(
                    action.as_str(),
                    "RESTRICT" | "CASCADE" | "SET_NULL" | "SET_DEFAULT"
                ) {
                    return Err("Invalid foreign-key action metadata.".into());
                }
                clauses.push_str(&format!(" ON {event} {}", action.replace('_', " ")));
            }
        }
        if !extra.deferrable.is_empty() {
            if !matches!(
                extra.deferrable.as_str(),
                "DEFERRABLE" | "DEFERRABLE INITIALLY DEFERRED" | "DEFERRABLE INITIALLY IMMEDIATE"
            ) {
                return Err("Invalid foreign-key deferrability metadata.".into());
            }
            clauses.push_str(&format!(" {}", extra.deferrable));
        }
    }
    let name = extra.map_or(String::new(), |extra| {
        constraint_name(&extra.name, extra.unnamed, quoting)
    });
    let mut referenced = group
        .iter()
        .map(|link| model.resolve(link).3.id)
        .collect::<Vec<_>>();
    let mut target_key = target
        .columns
        .iter()
        .filter(|column| column.primary_key)
        .map(|column| column.id)
        .collect::<Vec<_>>();
    referenced.sort_unstable();
    target_key.sort_unstable();
    // Keeps a declaration that referenced the parent's primary key implicitly.
    let targets = if extra.is_some_and(|extra| extra.default_target) && referenced == target_key {
        String::new()
    } else {
        format!(
            " ({})",
            group
                .iter()
                .map(|link| quote(&model.resolve(link).3.name))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    Ok(format!(
        "{name}FOREIGN KEY ({}) REFERENCES {}{targets}{clauses}",
        group
            .iter()
            .map(|link| quote(&model.resolve(link).1.name))
            .collect::<Vec<_>>()
            .join(", "),
        quote(&target.name)
    ))
}
