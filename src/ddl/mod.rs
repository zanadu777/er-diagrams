//! Creation DDL for a physical schema. No database connection is used.
//!
pub mod identifier_quoting;
pub mod metadata;
pub mod object_script;
pub mod view_sql;

use std::collections::{HashMap, HashSet};

use crate::dbms::{DatabaseSystem, Dialect};
use crate::diagram::models::Schema;
use crate::diagram::{Column, Relationship, Table};
use identifier_quoting::IdentifierQuoting;

pub fn generate(
    schema: &Schema,
    system: &dyn DatabaseSystem,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    check_lookup_values_support(schema, system, None)?;
    check_identity_support(schema, system, None)?;
    let validated = Validated::new(schema, system)?;
    system.create_script(&validated, quoting)
}

pub fn script_tables(
    schema: &Schema,
    system: &dyn DatabaseSystem,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    check_lookup_values_support(schema, system, None)?;
    check_identity_support(schema, system, None)?;
    check_row_version_support(schema, system, None)?;
    system.script_tables(schema, None, quoting)
}

pub(crate) fn check_row_version_support(
    schema: &Schema,
    dialect: &dyn Dialect,
    selected: Option<u64>,
) -> Result<(), String> {
    for table in schema.tables.iter().filter(|table| selected.is_none_or(|id| id == table.id)) {
        if !table.row_version_columns.is_empty()
            && !matches!(dialect.dbms(), crate::diagram::models::Dbms::PostgreSql
                | crate::diagram::models::Dbms::MySql | crate::diagram::models::Dbms::MariaDb)
        {
            return Err(format!("Automatic row versioning for table '{}' is not supported by {}.", table.name, dialect.label()));
        }
        for id in &table.row_version_columns {
            let column = table.columns.iter().find(|column| column.id == *id)
                .ok_or_else(|| format!("Table '{}' has a missing row version column.", table.name))?;
            if !column.data_type.trim().eq_ignore_ascii_case("bigint") || column.nullable
                || column.primary_key || column.length.is_some() || table.column_is_identity(column)
                || table.imported_column_metadata(column).is_some_and(|metadata| metadata.default.is_some() || metadata.computed.is_some())
            {
                return Err(format!("Row version column '{}.{}' must be a non-nullable BIGINT without a key, identity, default or computed expression.", table.name, column.name));
            }
        }
    }
    Ok(())
}

pub(crate) fn check_identity_support(
    schema: &Schema,
    dialect: &dyn Dialect,
    selected: Option<u64>,
) -> Result<(), String> {
    if dialect.dbms() != crate::diagram::models::Dbms::PostgreSql
        && schema.tables.iter().any(|table| {
            selected.is_none_or(|id| id == table.id) && !table.identity_overrides.is_empty()
        })
    {
        return Err("Scripting modeled identity columns is currently supported only for PostgreSQL.".into());
    }
    Ok(())
}

pub(crate) fn check_lookup_values_support(
    schema: &Schema,
    dialect: &dyn Dialect,
    selected: Option<u64>,
) -> Result<(), String> {
    if dialect.dbms() != crate::diagram::models::Dbms::PostgreSql
        && schema.tables.iter().any(|table| {
            selected.is_none_or(|id| id == table.id)
                && table.specified_values && !table.lookup_rows.is_empty()
        })
    {
        return Err("Scripting specified lookup values is currently supported only for PostgreSQL.".into());
    }
    Ok(())
}

pub fn needs_foreign_key_metadata(schema: &Schema) -> bool {
    schema.relationships.iter().any(|link| {
        if link.foreign_key.is_some() {
            return false;
        }
        let Some(table) = schema.tables.iter().find(|table| table.id == link.to_table) else {
            return false;
        };
        let mut keys = table.columns.iter().filter(|column| column.primary_key);
        !matches!((keys.next(), keys.next()), (Some(key), None) if key.id == link.to_column)
    })
}

pub fn column_type_error(column: &Column, dialect: &dyn Dialect) -> Option<String> {
    type_declaration(column, dialect)
        .and_then(|_| {
            if column.primary_key {
                dialect.validate_key_type(column)
            } else {
                Ok(())
            }
        })
        .err()
}

pub struct Validated<'a> {
    pub schema: &'a Schema,
    pub tables: HashMap<u64, &'a Table>,
    pub foreign_keys: Vec<Vec<&'a Relationship>>,
    pub unique_keys: HashMap<u64, Vec<Vec<u64>>>,
}

impl<'a> Validated<'a> {
    pub fn new(schema: &'a Schema, dialect: &dyn Dialect) -> Result<Self, String> {
        check_row_version_support(schema, dialect, None)?;
        if !matches!(
            dialect.dbms(),
            crate::diagram::models::Dbms::DuckDb | crate::diagram::models::Dbms::SqlServer | crate::diagram::models::Dbms::PostgreSql
        ) {
            schema.require_legacy_view_names()?;
        }
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        let mut tables = HashMap::new();
        for table in &schema.tables {
            if dialect.dbms() == crate::diagram::models::Dbms::SqlServer
                && table.columns.iter().filter(|column|
                    matches!(column.data_type.trim().to_ascii_lowercase().as_str(), "rowversion" | "timestamp")
                ).count() > 1
            {
                return Err(format!("SQL Server table '{}' cannot contain more than one rowversion column.", table.name));
            }
            if table.schema_name.is_some()
                && !matches!(
                    dialect.dbms(),
                    crate::diagram::models::Dbms::SqlServer
                        | crate::diagram::models::Dbms::DuckDb
                        | crate::diagram::models::Dbms::PostgreSql
                        | crate::diagram::models::Dbms::MySql
                        | crate::diagram::models::Dbms::MariaDb
                )
            {
                return Err(format!(
                    "Separate schema names for table '{}' are not yet supported for scripting.",
                    table.name
                ));
            }
            let parts = table_parts(table, dialect)?;
            let mut normalized: Vec<_> = parts.iter().map(|name| {
                if dialect.dbms() == crate::diagram::models::Dbms::PostgreSql {
                    (*name).to_owned()
                } else {
                    name.to_lowercase()
                }
            }).collect();
            if dialect.dbms() == crate::diagram::models::Dbms::DuckDb && normalized.len() == 1 {
                normalized.insert(0, "main".into());
            }
            if !names.insert(normalized) {
                return Err(format!("Duplicate table name '{}'.", table.name));
            }
            dialect.check_table_name(&table.name)?;
            if !ids.insert(table.id) {
                return Err(format!("Duplicate ID for table '{}'.", table.name));
            }
            tables.insert(table.id, table);
            if table.columns.is_empty()
                && dialect.dbms() != crate::diagram::models::Dbms::SurrealDb
            {
                return Err(format!("Table '{}' has no columns.", table.name));
            }
            let mut column_names = HashSet::new();
            for column in &table.columns {
                identifier(&column.name, dialect)?;
                let column_key = if dialect.dbms() == crate::diagram::models::Dbms::PostgreSql {
                    column.name.clone()
                } else {
                    column.name.to_lowercase()
                };
                if !column_names.insert(column_key) {
                    return Err(format!(
                        "Duplicate column name '{}.{}'.",
                        table.name, column.name
                    ));
                }
                if !ids.insert(column.id) {
                    return Err(format!(
                        "Duplicate ID for column '{}.{}'.",
                        table.name, column.name
                    ));
                }
                if column.primary_key && column.nullable {
                    return Err(format!(
                        "Primary-key column '{}.{}' is nullable.",
                        table.name, column.name
                    ));
                }
                type_declaration(column, dialect).map_err(|error| {
                    format!("Invalid type for '{}.{}': {error}", table.name, column.name)
                })?;
                if column.primary_key {
                    dialect.validate_key_type(column).map_err(|error| {
                        format!(
                            "Invalid primary key '{}.{}': {error}",
                            table.name, column.name
                        )
                    })?;
                }
            }
        }
        let mut edges = HashSet::new();
        let mut foreign_keys: Vec<Vec<&Relationship>> = Vec::new();
        let mut group_indices = HashMap::new();
        for link in &schema.relationships {
            if !ids.insert(link.id) {
                return Err(format!("Duplicate relationship ID {}.", link.id));
            }
            if !edges.insert((
                link.from_table,
                link.from_column,
                link.to_table,
                link.to_column,
                link.foreign_key.as_ref().map(|part| part.group.as_str()),
            )) {
                return Err(format!("Duplicate relationship {}.", link.id));
            }
            let (source_table, source, target_table, target) = resolve(&tables, link)?;
            if !dialect.compatible_key_types(source, target)? {
                return Err(format!(
                    "Relationship {} has incompatible {} types for '{}.{}' and '{}.{}'.",
                    link.id,
                    dialect.label(),
                    source_table.name,
                    source.name,
                    target_table.name,
                    target.name
                ));
            }
            dialect.validate_key_type(source).map_err(|error| {
                format!(
                    "Invalid foreign key '{}.{}': {error}",
                    source_table.name, source.name
                )
            })?;
            dialect.validate_key_type(target).map_err(|error| {
                format!(
                    "Invalid referenced key '{}.{}': {error}",
                    target_table.name, target.name
                )
            })?;
            if let Some(part) = &link.foreign_key {
                if part.count == 0
                    || part.ordinal >= part.count
                    || (
                        part.from_table,
                        part.from_column,
                        part.to_table,
                        part.to_column,
                    ) != (
                        link.from_table,
                        link.from_column,
                        link.to_table,
                        link.to_column,
                    )
                {
                    return Err(format!(
                        "Imported foreign key for relationship {} has been changed or is invalid.",
                        link.id
                    ));
                }
                let key = (link.from_table, part.group.as_str());
                let index = *group_indices.entry(key).or_insert_with(|| {
                    foreign_keys.push(Vec::new());
                    foreign_keys.len() - 1
                });
                foreign_keys[index].push(link);
                    } else {
                let keys: Vec<_> = target_table
                    .columns
                    .iter()
                    .filter(|column| column.primary_key)
                    .collect();
                if keys.len() != 1 || keys[0].id != target.id {
                    return Err(format!(
                        "Relationship {} from '{}.{}' targets '{}.{}', which is not the sole primary key; unique and composite keys cannot be represented by individual edges. Reimport the database to recover foreign-key metadata.",
                        link.id, source_table.name, source.name, target_table.name, target.name
                    ));
                }
                foreign_keys.push(vec![link]);
            }
        }
        let mut unique_keys: HashMap<u64, Vec<Vec<u64>>> = HashMap::new();
        for group in &mut foreign_keys {
            if let Some(part) = group[0].foreign_key.clone() {
                group.sort_by_key(|link| link.foreign_key.as_ref().expect("grouped link").ordinal);
                if group.len() != part.count
                    || group.iter().enumerate().any(|(ordinal, link)| {
                        let metadata = link.foreign_key.as_ref().expect("grouped link");
                        metadata.count != part.count
                            || metadata.ordinal != ordinal
                            || link.to_table != group[0].to_table
                    })
                {
                    return Err(format!(
                        "Imported foreign key '{}' is incomplete or inconsistent.",
                        part.group
                    ));
                }
                let target = tables[&group[0].to_table];
                let columns: Vec<_> = group.iter().map(|link| link.to_column).collect();
                let mut target_set = columns.clone();
                target_set.sort_unstable();
                target_set.dedup();
                let mut source_set: Vec<_> = group.iter().map(|link| link.from_column).collect();
                source_set.sort_unstable();
                source_set.dedup();
                let mut primary: Vec<_> = target
                    .columns
                    .iter()
                    .filter(|column| column.primary_key)
                    .map(|column| column.id)
                    .collect();
                primary.sort_unstable();
                if target_set.len() != columns.len() || source_set.len() != columns.len() {
                    return Err(format!(
                        "Imported foreign key '{}' repeats a column.",
                        part.group
                    ));
                }
                if target_set != primary {
                    let keys = unique_keys.entry(target.id).or_default();
                    if !keys.iter().any(|key| {
                        let mut key = key.clone();
                        key.sort_unstable();
                        key == target_set
                    }) {
                        keys.push(columns);
                    }
                }
            }
        }
        Ok(Self {
            schema,
            tables,
            foreign_keys,
            unique_keys,
        })
    }

    pub fn resolve(&self, link: &Relationship) -> (&'a Table, &'a Column, &'a Table, &'a Column) {
        // All edges were resolved during validation.
        resolve(&self.tables, link).expect("validated relationship")
    }
}

pub fn resolve<'a>(
    tables: &HashMap<u64, &'a Table>,
    link: &Relationship,
) -> Result<(&'a Table, &'a Column, &'a Table, &'a Column), String> {
    let source_table = tables
        .get(&link.from_table)
        .copied()
        .ok_or_else(|| format!("Relationship {} has a missing source table.", link.id))?;
    let target_table = tables
        .get(&link.to_table)
        .copied()
        .ok_or_else(|| format!("Relationship {} has a missing target table.", link.id))?;
    let source = source_table
        .columns
        .iter()
        .find(|column| column.id == link.from_column)
        .ok_or_else(|| format!("Relationship {} has a missing source column.", link.id))?;
    let target = target_table
        .columns
        .iter()
        .find(|column| column.id == link.to_column)
        .ok_or_else(|| format!("Relationship {} has a missing target column.", link.id))?;
    Ok((source_table, source, target_table, target))
}

pub fn identifier(name: &str, dialect: &dyn Dialect) -> Result<(), String> {
    if name.trim().is_empty() || name.contains('\0') {
        return Err("Identifier is empty or contains NUL.".into());
    }
    dialect.check_identifier(name)
}

pub fn table_name_parts<'n>(name: &'n str, dialect: &dyn Dialect) -> Result<Vec<&'n str>, String> {
    let parts: Vec<_> = if dialect.schema_qualified_tables() {
        match name.split_once('.') {
            Some((schema, table)) => vec![schema, table],
            None => vec![name],
        }
    } else {
        vec![name]
    };
    for part in &parts {
        identifier(part, dialect)?;
    }
    Ok(parts)
}

pub fn table_parts<'a>(table: &'a Table, dialect: &dyn Dialect) -> Result<Vec<&'a str>, String> {
    table_identity_parts(table.schema_name.as_deref(), &table.name, dialect)
}

pub fn table_identity_parts<'a>(
    schema: Option<&'a str>,
    name: &'a str,
    dialect: &dyn Dialect,
) -> Result<Vec<&'a str>, String> {
    if let Some(schema) = schema {
        identifier(schema, dialect)?;
        identifier(name, dialect)?;
        Ok(vec![schema, name])
    } else if matches!(
        dialect.dbms(),
        crate::diagram::models::Dbms::DuckDb
            | crate::diagram::models::Dbms::SqlServer
            | crate::diagram::models::Dbms::PostgreSql
            | crate::diagram::models::Dbms::MySql
            | crate::diagram::models::Dbms::MariaDb
    ) {
        identifier(name, dialect)?;
        Ok(vec![name])
    } else {
        table_name_parts(name, dialect)
    }
}

/// Validates a native column type and returns it with any separate length applied.
pub fn type_declaration(column: &Column, dialect: &dyn Dialect) -> Result<String, String> {
    let raw = column.data_type.trim();
    if raw.is_empty() || raw.contains('\0') {
        return Err("Type is empty or contains NUL.".into());
    }
    dialect.type_declaration(column)
}

pub fn with_length(raw: &str, length: Option<u32>) -> String {
    match length {
        Some(length) => format!("{raw}({length})"),
        None => raw.to_owned(),
    }
}

/// Token rules for dialects that use the shared type-name parser.
#[derive(Clone, Copy, Debug, Default)]
pub struct TypeSyntax {
    /// `[name]` and `schema.name` type references.
    pub bracketed_names: bool,
    /// `"name"` quoted type references.
    pub quoted_names: bool,
    /// Parameters must be unsigned integers or `max`.
    pub integer_parameters: bool,
}

pub struct ParsedType<'a> {
    pub raw: &'a str,
    pub words: Vec<String>,
    pub params: Option<Vec<&'a str>>,
}

// Accept type names and at most one simple parameter list, never SQL clauses.
// SQLite permits multiword type names; SQL Server also permits bracketed UDTs.
pub fn parse_type<'a>(
    column: &'a Column,
    syntax: TypeSyntax,
    dialect: &dyn Dialect,
) -> Result<ParsedType<'a>, String> {
    let raw = column.data_type.trim();
    let mut words = Vec::new();
    let mut chars = raw.char_indices().peekable();
    let mut parameter_start = None;
    while let Some((index, c)) = chars.next() {
        if c.is_whitespace() || (c == '.' && syntax.bracketed_names) {
            continue;
        }
        if c == '(' {
            parameter_start = Some(index);
            break;
        }
        if c == '[' && syntax.bracketed_names {
            let mut closed = false;
            let mut contents = String::new();
            while let Some((_, ch)) = chars.next() {
                if ch == ']' {
                    if chars.peek().is_some_and(|(_, next)| *next == ']') {
                        chars.next();
                        contents.push(']');
                    } else {
                        closed = true;
                        break;
                    }
                } else {
                    contents.push(ch);
                }
            }
            if !closed {
                return Err("Unclosed bracketed type name.".into());
            }
            identifier(&contents, dialect)?;
            words.push(contents);
        } else if c == '"' && syntax.quoted_names {
            let mut closed = false;
            let mut contents = String::new();
            while let Some((_, ch)) = chars.next() {
                if ch == '"' {
                    if chars.peek().is_some_and(|(_, next)| *next == '"') {
                        chars.next();
                        contents.push('"');
                    } else {
                        closed = true;
                        break;
                    }
                } else {
                    contents.push(ch);
                }
            }
            if !closed {
                return Err("Unclosed quoted type name.".into());
            }
            identifier(&contents, dialect)?;
            words.push(contents);
        } else if c.is_alphabetic() || c == '_' || c == '#' {
            let mut word = String::from(c);
            while chars
                .peek()
                .is_some_and(|(_, ch)| ch.is_alphanumeric() || matches!(ch, '_' | '$' | '#' | '@'))
            {
                word.push(chars.next().unwrap().1);
            }
            if [
                "null",
                "not",
                "primary",
                "key",
                "foreign",
                "references",
                "unique",
                "check",
                "default",
                "constraint",
                "collate",
                "generated",
                "as",
                "on",
                "autoincrement",
                "identity",
                "sparse",
                "rowguidcol",
                "masked",
                "encrypted",
                "persisted",
            ]
            .iter()
            .any(|reserved| word.eq_ignore_ascii_case(reserved))
            {
                return Err(format!("SQL clause '{word}' is not allowed in a type."));
            }
            words.push(word);
        } else {
            return Err(format!("Unexpected character '{c}' in type."));
        }
    }
    if words.is_empty() {
        return Err("Type name is missing.".into());
    }
    let params = if let Some(start) = parameter_start {
        let suffix = raw[start..].trim();
        let inner = suffix
            .strip_prefix('(')
            .and_then(|s| s.strip_suffix(')'))
            .ok_or("Malformed type parameters.")?;
        let parts: Vec<_> = inner.split(',').map(str::trim).collect();
        if parts.is_empty()
            || parts.len() > 2
            || parts.iter().any(|part| {
                if syntax.integer_parameters && part.eq_ignore_ascii_case("max") {
                    return false;
                }
                if syntax.integer_parameters {
                    part.is_empty() || !part.bytes().all(|c| c.is_ascii_digit())
                } else {
                    part.parse::<f64>().map_or(true, |n| !n.is_finite())
                        || part
                            .chars()
                            .any(|c| !c.is_ascii_digit() && !matches!(c, '.' | '+' | '-'))
                }
            })
        {
            return Err("Invalid type parameters.".into());
        }
        Some(parts)
    } else {
        None
    };
    if column.length == Some(0) {
        return Err("Length must be positive.".into());
    }
    if params.is_some() && column.length.is_some() {
        return Err("Type already has parameters and also specifies a length.".into());
    }
    Ok(ParsedType { raw, words, params })
}
