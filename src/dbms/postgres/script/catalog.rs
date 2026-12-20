use super::{literal, schema_prefix, two_part};
use crate::dbms::postgres::POSTGRES;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::metadata::{
    CatalogKind, CompositeTypeDefinition, DomainDefinition, EnumTypeDefinition,
    ExtensionDefinition, SchemaDefinition, finish_catalog, qualified, select,
};
use crate::diagram::models::Schema;

pub fn catalog(
    schema: &Schema,
    kind: CatalogKind,
    name: Option<&str>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let catalog = &schema.catalog;
    let statements: Vec<Result<String, String>> = match kind {
        CatalogKind::Schema => select(&catalog.schemas, |item| item.name.clone(), name)
            .into_iter()
            .map(|item| schema_statement(item, quoting))
            .collect(),
        CatalogKind::EnumType => select(
            &catalog.enum_types,
            |item| qualified(&item.schema, &item.name),
            name,
        )
        .into_iter()
        .map(|item| enum_statement(item, quoting))
        .collect(),
        CatalogKind::Domain => select(
            &catalog.domains,
            |item| qualified(&item.schema, &item.name),
            name,
        )
        .into_iter()
        .map(|item| domain_statement(item, quoting))
        .collect(),
        CatalogKind::CompositeType => select(
            &catalog.composite_types,
            |item| qualified(&item.schema, &item.name),
            name,
        )
        .into_iter()
        .map(|item| composite_statement(item, quoting))
        .collect(),
        CatalogKind::Extension => select(&catalog.extensions, |item| item.name.clone(), name)
            .into_iter()
            .map(|item| extension_statement(item, quoting))
            .collect(),
        _ => {
            return Err(format!(
                "{} cannot be scripted for PostgreSQL.",
                kind.folder()
            ));
        }
    };
    finish_catalog(kind, name, statements)
}

pub fn schema_statement(
    schema: &SchemaDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if schema.name.trim().is_empty() {
        return Err("Imported schema name is missing.".into());
    }
    let mut statement = format!(
        "CREATE SCHEMA IF NOT EXISTS {};",
        quoting.quote(&schema.name, POSTGRES)
    );
    if !schema.owner.is_empty()
        && !matches!(schema.owner.as_str(), "postgres" | "pg_database_owner")
    {
        statement = format!("-- Owner {} is not scripted.\n{statement}", schema.owner);
    }
    Ok(statement)
}

pub fn enum_statement(
    item: &EnumTypeDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if item.schema.trim().is_empty() || item.name.trim().is_empty() {
        return Err("Imported enum type name is missing.".into());
    }
    Ok(format!(
        "{}CREATE TYPE {} AS ENUM ({});",
        schema_prefix(&item.schema, quoting),
        two_part(&item.schema, &item.name, quoting),
        item.labels
            .iter()
            .map(|label| literal(label))
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

pub fn domain_statement(
    item: &DomainDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if item.schema.trim().is_empty()
        || item.name.trim().is_empty()
        || item.base_type.trim().is_empty()
    {
        return Err("Imported domain metadata is incomplete.".into());
    }
    if !item.unsupported.is_empty() {
        return Err(format!(
            "Cannot faithfully script domain '{}.{}': {}.",
            item.schema,
            item.name,
            item.unsupported.join("; ")
        ));
    }
    let name = two_part(&item.schema, &item.name, quoting);
    let mut statement = format!(
        "{}CREATE DOMAIN {name} AS {}",
        schema_prefix(&item.schema, quoting),
        item.base_type
    );
    if let Some(collation) = &item.collation {
        statement.push_str(&format!(" COLLATE {collation}"));
    }
    if let Some(default) = &item.default {
        statement.push_str(&format!(" DEFAULT {default}"));
    }
    if item.not_null {
        statement.push_str(" NOT NULL");
    }
    let mut later = Vec::new();
    for (constraint, definition) in &item.checks {
        let clause = format!(
            "CONSTRAINT {} {definition}",
            quoting.quote(constraint, POSTGRES)
        );
        // NOT VALID is only accepted by ALTER DOMAIN.
        if definition.ends_with(" NOT VALID") {
            later.push(format!("ALTER DOMAIN {name} ADD {clause};"));
        } else {
            statement.push_str(&format!(" {clause}"));
        }
    }
    statement.push(';');
    for alter in later {
        statement.push_str(&format!("\n{alter}"));
    }
    Ok(statement)
}

pub fn composite_statement(
    item: &CompositeTypeDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if item.schema.trim().is_empty() || item.name.trim().is_empty() {
        return Err("Imported composite type name is missing.".into());
    }
    Ok(format!(
        "{}CREATE TYPE {} AS ({});",
        schema_prefix(&item.schema, quoting),
        two_part(&item.schema, &item.name, quoting),
        item.attributes
            .iter()
            .map(|(name, data_type)| format!("{} {data_type}", quoting.quote(name, POSTGRES)))
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

pub fn extension_statement(
    item: &ExtensionDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if item.name.trim().is_empty() {
        return Err("Imported extension name is missing.".into());
    }
    let mut statement = format!(
        "CREATE EXTENSION IF NOT EXISTS {}",
        quoting.quote(&item.name, POSTGRES)
    );
    if !item.schema.is_empty() {
        statement.push_str(&format!(
            " WITH SCHEMA {}",
            quoting.quote(&item.schema, POSTGRES)
        ));
    }
    if !item.version.is_empty() {
        statement.push_str(&format!(" VERSION {}", literal(&item.version)));
    }
    statement.push(';');
    Ok(statement)
}

/// Wraps a type creation so that table scripts succeed when the type already exists.
pub fn guarded_type(statement: &str, schema: &str, quoting: IdentifierQuoting) -> String {
    let body = statement
        .strip_prefix(&schema_prefix(schema, quoting))
        .unwrap_or(statement);
    format!(
        "{}DO $do$ BEGIN\n{body}\nEXCEPTION WHEN duplicate_object THEN NULL;\nEND $do$;",
        schema_prefix(schema, quoting)
    )
}
