use crate::dbms::postgres::POSTGRES;
use crate::dbms::postgres::dialect::table_name;
use crate::ddl::Validated;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::metadata::ForeignKeyDefinition;
use crate::diagram::Relationship;

pub fn foreign_key_statement(
    model: &Validated<'_>,
    group: &[&Relationship],
    extra: Option<&ForeignKeyDefinition>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let first = group.first().ok_or("Foreign key has no column mappings.")?;
    let (source, _, target, _) = model.resolve(first);
    let quote = |name: &str| quoting.quote(name, POSTGRES);
    let mut clauses = String::new();
    if let Some(extra) = extra {
        if !extra.match_type.is_empty() {
            if !matches!(extra.match_type.as_str(), "MATCH FULL" | "MATCH PARTIAL") {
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
                "DEFERRABLE" | "DEFERRABLE INITIALLY DEFERRED"
            ) {
                return Err("Invalid foreign-key deferrability metadata.".into());
            }
            clauses.push_str(&format!(" {}", extra.deferrable));
        }
        if extra.untrusted {
            clauses.push_str(" NOT VALID");
        }
    }
    let constraint = extra.map_or(String::new(), |extra| {
        format!("CONSTRAINT {} ", quote(&extra.name))
    });
    Ok(format!(
        "ALTER TABLE {} ADD {constraint}FOREIGN KEY ({}) REFERENCES {} ({}){clauses};",
        table_name(source, quoting)?,
        group
            .iter()
            .map(|link| quote(&model.resolve(link).1.name))
            .collect::<Vec<_>>()
            .join(", "),
        table_name(target, quoting)?,
        group
            .iter()
            .map(|link| quote(&model.resolve(link).3.name))
            .collect::<Vec<_>>()
            .join(", ")
    ))
}
