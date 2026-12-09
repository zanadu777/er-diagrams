//! Creation DDL for a physical schema. No database connection is used.
//!
//! SQL Server's imported table names use `schema.table`; the first dot
//! separates the schema from the table. The snapshot cannot disambiguate a
//! dot in the schema name.

pub mod identifier_quoting;
pub mod index_script;
pub mod fulltext_script;
pub mod object_script;
pub mod sql_server;
pub mod sqlite;
pub mod table_script;

use std::collections::{HashMap, HashSet};

use crate::diagram::models::{Dbms, Schema};
use crate::diagram::{Column, Relationship, Table};
use identifier_quoting::IdentifierQuoting;

pub fn generate(schema: &Schema, dbms: Dbms, quoting: IdentifierQuoting) -> Result<String, String> {
    let validated = Validated::new(schema, dbms)?;
    match dbms {
        Dbms::Sqlite => sqlite::generate(&validated, quoting),
        Dbms::SqlServer => sql_server::generate(&validated, quoting),
    }
}

pub fn script_tables(schema: &Schema, dbms: Dbms, quoting: IdentifierQuoting) -> Result<String, String> {
    match dbms {
        Dbms::Sqlite => generate(schema, dbms, quoting),
        Dbms::SqlServer => table_script::generate(schema, quoting),
    }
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

pub fn column_type_error(column: &Column, dbms: Dbms) -> Option<String> {
    type_declaration(column, dbms)
        .and_then(|_| {
            if dbms == Dbms::SqlServer && column.primary_key {
                sql_server::validate_key_type(column)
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
    pub fn new(schema: &'a Schema, dbms: Dbms) -> Result<Self, String> {
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        let mut tables = HashMap::new();
        for table in &schema.tables {
            let parts = table_name_parts(&table.name, dbms)?;
            let normalized: Vec<_> = parts.iter().map(|name| name.to_lowercase()).collect();
            if !names.insert(normalized) {
                return Err(format!("Duplicate table name '{}'.", table.name));
            }
            if dbms == Dbms::Sqlite && table.name.to_ascii_lowercase().starts_with("sqlite_") {
                return Err(format!(
                    "Table name '{}' is reserved by SQLite.",
                    table.name
                ));
            }
            if !ids.insert(table.id) {
                return Err(format!("Duplicate ID for table '{}'.", table.name));
            }
            tables.insert(table.id, table);
            if table.columns.is_empty() {
                return Err(format!("Table '{}' has no columns.", table.name));
            }
            let mut column_names = HashSet::new();
            for column in &table.columns {
                identifier(&column.name, dbms)?;
                if !column_names.insert(column.name.to_lowercase()) {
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
                type_declaration(column, dbms).map_err(|error| {
                    format!("Invalid type for '{}.{}': {error}", table.name, column.name)
                })?;
                if dbms == Dbms::SqlServer && column.primary_key {
                    sql_server::validate_key_type(column).map_err(|error| {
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
            if dbms == Dbms::SqlServer && !sql_server::compatible_types(source, target)? {
                return Err(format!(
                    "Relationship {} has incompatible SQL Server types for '{}.{}' and '{}.{}'.",
                    link.id, source_table.name, source.name, target_table.name, target.name
                ));
            }
            if dbms == Dbms::SqlServer {
                sql_server::validate_key_type(source).map_err(|error| {
                    format!(
                        "Invalid foreign key '{}.{}': {error}",
                        source_table.name, source.name
                    )
                })?;
                sql_server::validate_key_type(target).map_err(|error| {
                    format!("Invalid referenced key '{}.{}': {error}", target_table.name, target.name)
                })?;
            }
            if let Some(part) = &link.foreign_key {
                if part.count == 0 || part.ordinal >= part.count
                    || (part.from_table, part.from_column, part.to_table, part.to_column)
                        != (link.from_table, link.from_column, link.to_table, link.to_column)
                {
                    return Err(format!("Imported foreign key for relationship {} has been changed or is invalid.", link.id));
                }
                let key = (link.from_table, part.group.as_str());
                let index = *group_indices.entry(key).or_insert_with(|| {
                    foreign_keys.push(Vec::new());
                    foreign_keys.len() - 1
                });
                foreign_keys[index].push(link);
            } else {
                let keys: Vec<_> = target_table.columns.iter().filter(|column| column.primary_key).collect();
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
                if group.len() != part.count || group.iter().enumerate().any(|(ordinal, link)| {
                    let metadata = link.foreign_key.as_ref().expect("grouped link");
                    metadata.count != part.count || metadata.ordinal != ordinal
                        || link.to_table != group[0].to_table
                }) {
                    return Err(format!("Imported foreign key '{}' is incomplete or inconsistent.", part.group));
                }
                let target = tables[&group[0].to_table];
                let columns: Vec<_> = group.iter().map(|link| link.to_column).collect();
                let mut target_set = columns.clone();
                target_set.sort_unstable();
                target_set.dedup();
                let mut source_set: Vec<_> = group.iter().map(|link| link.from_column).collect();
                source_set.sort_unstable();
                source_set.dedup();
                let mut primary: Vec<_> = target.columns.iter().filter(|column| column.primary_key).map(|column| column.id).collect();
                primary.sort_unstable();
                if target_set.len() != columns.len() || source_set.len() != columns.len() {
                    return Err(format!("Imported foreign key '{}' repeats a column.", part.group));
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
        Ok(Self { schema, tables, foreign_keys, unique_keys })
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

pub fn identifier(name: &str, dbms: Dbms) -> Result<(), String> {
    if name.trim().is_empty() || name.contains('\0') {
        return Err("Identifier is empty or contains NUL.".into());
    }
    if dbms == Dbms::SqlServer && name.encode_utf16().count() > 128 {
        return Err(format!(
            "SQL Server identifier '{}' exceeds 128 characters.",
            name
        ));
    }
    Ok(())
}

pub fn table_name_parts(name: &str, dbms: Dbms) -> Result<Vec<&str>, String> {
    let parts: Vec<_> = if dbms == Dbms::SqlServer {
        match name.split_once('.') {
            Some((schema, table)) => vec![schema, table],
            None => vec![name],
        }
    } else {
        vec![name]
    };
    for part in &parts {
        identifier(part, dbms)?;
    }
    Ok(parts)
}

// Accept type names and at most one simple parameter list, never SQL clauses.
// SQLite permits multiword type names; SQL Server also permits bracketed UDTs.
pub fn type_declaration(column: &Column, dbms: Dbms) -> Result<String, String> {
    let raw = column.data_type.trim();
    if raw.is_empty() || raw.contains('\0') {
        return Err("Type is empty or contains NUL.".into());
    }
    let mut words = Vec::new();
    let mut chars = raw.char_indices().peekable();
    let mut parameter_start = None;
    while let Some((index, c)) = chars.next() {
        if c.is_whitespace() || (c == '.' && dbms == Dbms::SqlServer) {
            continue;
        }
        if c == '(' {
            parameter_start = Some(index);
            break;
        }
        if c == '[' && dbms == Dbms::SqlServer {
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
            identifier(&contents, dbms)?;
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
                if dbms == Dbms::SqlServer && part.eq_ignore_ascii_case("max") {
                    return false;
                }
                if dbms == Dbms::SqlServer {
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
    if dbms == Dbms::SqlServer {
        sql_server::validate_type(raw, &words, params.as_deref(), column.length)?;
    }
    Ok(match column.length {
        Some(length) => format!("{raw}({length})"),
        None => raw.to_owned(),
    })
}
