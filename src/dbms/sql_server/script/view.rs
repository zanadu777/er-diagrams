use super::{procedure::qualify_declaration, table::literal};
use crate::{
    dbms::sql_server::{SQL_SERVER, import::metadata::creation_definition},
    ddl::{identifier, identifier_quoting::IdentifierQuoting, view_sql},
    diagram::models::{DatabaseView, Schema},
};
use sqlparser::{keywords::Keyword, parser::Parser};
use std::collections::{HashMap, HashSet};

fn key(view: &DatabaseView) -> Result<(String, String), String> {
    let schema = view.schema_name.as_deref().unwrap_or("dbo");
    identifier(schema, SQL_SERVER)?;
    identifier(&view.name, SQL_SERVER)?;
    Ok((schema.to_lowercase(), view.name.to_lowercase()))
}

fn validated_definition(view: &DatabaseView) -> Result<String, String> {
    let name = view.qualified_name();
    if view
        .sql_server
        .as_ref()
        .is_some_and(|settings| settings.original_identity != view.identity())
    {
        return Err(format!(
            "View '{name}' changed identity since its SQL Server session settings were imported; refresh its metadata before scripting."
        ));
    }
    let sql = view
        .definition
        .as_deref()
        .filter(|sql| !sql.trim().is_empty())
        .ok_or_else(|| format!("The definition of view '{name}' is encrypted or inaccessible."))?;
    let definition = creation_definition(sql).map_err(|error| format!("View '{name}': {error}"))?;
    let mut parser = Parser::new(&sqlparser::dialect::MsSqlDialect {})
        .try_with_sql(&definition)
        .map_err(|error| format!("View '{name}': {error}"))?;
    if !parser.parse_keyword(Keyword::CREATE) {
        return Err(format!(
            "View '{name}' must have a CREATE or ALTER VIEW definition."
        ));
    }
    if parser.parse_keyword(Keyword::OR) && !parser.parse_keyword(Keyword::ALTER) {
        return Err(format!(
            "View '{name}' has an invalid CREATE OR ALTER declaration."
        ));
    }
    if !parser.parse_keyword(Keyword::VIEW) {
        return Err(format!(
            "View '{name}' must have a CREATE or ALTER VIEW definition."
        ));
    }
    let object = parser
        .parse_object_name(false)
        .map_err(|error| format!("View '{name}': {error}"))?;
    let parts = view_sql::object_parts(&object)
        .ok_or_else(|| format!("View '{name}' has an unsupported declaration."))?;
    let matches = match (view.schema_name.as_deref(), parts.as_slice()) {
        (Some(schema), [actual_schema, actual_name]) => {
            schema.eq_ignore_ascii_case(actual_schema)
                && view.name.eq_ignore_ascii_case(actual_name)
        }
        (_, [actual_name]) => view.name.eq_ignore_ascii_case(actual_name),
        _ => false,
    };
    if !matches {
        return Err(format!(
            "View '{name}' has a definition for a different view '{object}'."
        ));
    }
    Ok(definition)
}

pub fn statement(view: &DatabaseView, quoting: IdentifierQuoting) -> Result<String, String> {
    let definition = validated_definition(view)?;
    let definition = if let Some(schema) = &view.schema_name {
        qualify_declaration(&definition, schema, &view.name, &["VIEW"], "View", quoting)?
    } else {
        definition
    };
    let create = format!("EXEC({});", literal(&definition));
    if let Some(settings) = &view.sql_server {
        // A nested batch captures module settings without changing the caller's session.
        let batch = format!(
            "SET ANSI_NULLS {};\nSET QUOTED_IDENTIFIER {};\n{create}",
            if settings.ansi_nulls { "ON" } else { "OFF" },
            if settings.quoted_identifier {
                "ON"
            } else {
                "OFF"
            }
        );
        Ok(format!("EXEC({});", literal(&batch)))
    } else {
        Ok(create)
    }
}

pub fn ordered(schema: &Schema) -> Result<Vec<&DatabaseView>, String> {
    let mut views = HashMap::new();
    let mut unqualified = HashMap::new();
    for (index, view) in schema.views.iter().enumerate() {
        if view.schema_name.is_none() {
            unqualified.insert(view.name.to_lowercase(), index);
        }
        if views.insert(key(view)?, index).is_some() {
            return Err(format!(
                "Duplicate SQL Server view '{}'.",
                view.qualified_name()
            ));
        }
    }
    for view in &schema.views {
        if view.schema_name.is_some() && unqualified.contains_key(&view.name.to_lowercase()) {
            return Err(format!(
                "Cannot order SQL Server view '{}': an unqualified view with the same name may use the same default schema.",
                view.qualified_name()
            ));
        }
    }
    let names = views
        .keys()
        .map(|(_, name)| name.clone())
        .collect::<HashSet<_>>();
    let mut dependencies = Vec::with_capacity(schema.views.len());
    for view in &schema.views {
        let definition = validated_definition(view)?;
        let query = view_sql::parse_view_query(&definition, SQL_SERVER).map_err(|error| {
            format!(
                "Cannot order SQL Server view '{}': {error}",
                view.qualified_name()
            )
        })?;
        view_sql::validate_cte_shadowing(&query, &names).map_err(|error| {
            format!(
                "Cannot order SQL Server view '{}': {error}",
                view.qualified_name()
            )
        })?;
        let references = view_sql::query_references(&query).map_err(|error| {
            format!(
                "Cannot order SQL Server view '{}': {error}",
                view.qualified_name()
            )
        })?;
        let mut deps = HashSet::new();
        for parts in references {
            match parts.as_slice() {
                [name] => {
                    let name = name.to_lowercase();
                    deps.extend(
                        views
                            .iter()
                            .filter_map(|((_, object), index)| (object == &name).then_some(*index)),
                    );
                }
                [schema, name] => {
                    if let Some(index) = views.get(&(schema.to_lowercase(), name.to_lowercase())) {
                        deps.insert(*index);
                    }
                    if let Some(index) = unqualified.get(&name.to_lowercase()) {
                        deps.insert(*index);
                    }
                }
                [.., schema, name] => {
                    if views.contains_key(&(schema.to_lowercase(), name.to_lowercase()))
                        || unqualified.contains_key(&name.to_lowercase())
                    {
                        return Err(format!(
                            "Cannot order SQL Server view '{}': reference '{}' may name a view in another database.",
                            view.qualified_name(),
                            parts.join(".")
                        ));
                    }
                }
                [] => {
                    return Err(format!(
                        "View '{}' has an empty reference.",
                        view.qualified_name()
                    ));
                }
            }
        }
        dependencies.push(deps);
    }
    let mut created = HashSet::new();
    let mut ordered = Vec::with_capacity(schema.views.len());
    while ordered.len() < schema.views.len() {
        let index = (0..schema.views.len())
            .find(|index| !created.contains(index) && dependencies[*index].is_subset(&created))
            .ok_or("SQL Server views have circular or ambiguous dependencies; their creation order cannot be determined.")?;
        created.insert(index);
        ordered.push(&schema.views[index]);
    }
    Ok(ordered)
}
