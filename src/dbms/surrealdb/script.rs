use crate::{
    ddl::{Validated, identifier_quoting::IdentifierQuoting},
    diagram::{Table, models::Schema},
};

pub(super) fn generate(
    model: &Validated<'_>,
    _quoting: IdentifierQuoting,
    selected: Option<u64>,
) -> Result<String, String> {
    if selected.is_some_and(|id| !model.schema.tables.iter().any(|table| table.id == id)) {
        return Err("The selected SurrealDB table no longer exists.".into());
    }
    let mut statements = Vec::new();
    if let Some(level) = model.schema.catalog.surrealdb_compatibility {
        if !matches!(level, 3 | 4) {
            return Err("The SurrealDB database compatibility level is invalid.".into());
        }
        statements.push(format!(
            "-- Requires SurrealDB database compatibility level {level}; configure it before executing."
        ));
    }
    if model.schema.tables.iter().any(|table| {
        selected.is_none_or(|id| id == table.id)
            && table
                .native
                .as_ref()
                .filter(|native| native.dialect == "surrealdb")
                .is_some_and(|native| native.surrealdb_relation.is_some())
    }) {
        statements.push("-- Relation endpoint tables must already exist.".into());
    }
    for table in model
        .schema
        .tables
        .iter()
        .filter(|table| selected.is_none_or(|id| table.id == id))
    {
        validate_imported_table(model.schema, table)?;
        if table.columns.iter().any(|column| column.primary_key) {
            return Err(format!(
                "SurrealDB table '{}' has a modeled primary key that cannot be scripted as a relational constraint.",
                table.name
            ));
        }
        if model
            .schema
            .relationships
            .iter()
            .any(|relationship| relationship.from_table == table.id)
        {
            return Err(format!(
                "SurrealDB table '{}' has modeled relationships that cannot be scripted as graph definitions.",
                table.name
            ));
        }
        let name = super::table_identifier(&table.name)
            .ok_or_else(|| format!("SurrealDB table '{}' cannot be safely quoted.", table.name))?;
        let mode = table
            .native
            .as_ref()
            .filter(|native| native.dialect == "surrealdb")
            .map(|native| native.storage.as_str())
            .unwrap_or("SCHEMAFULL");
        if !matches!(mode, "SCHEMAFULL" | "SCHEMALESS") {
            return Err(format!(
                "SurrealDB schema mode for table '{}' is unavailable.",
                table.name
            ));
        }
        if mode == "SCHEMALESS" {
            statements.push("-- Data and any undeclared fields are not included.".into());
        }
        let relation = table
            .native
            .as_ref()
            .filter(|native| native.dialect == "surrealdb")
            .and_then(|native| native.surrealdb_relation.as_ref());
        if let Some(relation) = relation {
            if relation.lightweight
                && (mode != "SCHEMALESS" || !relation.enforced || table.columns.len() != 2)
            {
                return Err(format!(
                    "SurrealDB lightweight graph table '{}' has incompatible metadata.",
                    table.name
                ));
            }
            let endpoint_list = |field: &str, endpoints: &[String]| -> Result<String, String> {
                let mut unique = std::collections::HashSet::new();
                if endpoints.is_empty()
                    || endpoints.len() > super::MAX_TABLES
                    || endpoints.iter().any(|name| {
                        name.len() > super::MAX_NAME
                            || !super::simple_relation_identifier(name)
                            || !unique.insert(name)
                    })
                {
                    return Err(format!(
                        "SurrealDB graph table '{}' has invalid '{field}' endpoints.",
                        table.name
                    ));
                }
                let columns = table
                    .columns
                    .iter()
                    .filter(|column| column.name == field)
                    .collect::<Vec<_>>();
                if columns.len() != 1
                    || !super::relation_field_matches(&columns[0].data_type, endpoints)
                {
                    return Err(format!(
                        "SurrealDB graph table '{}' has missing or inconsistent '{field}' field metadata.",
                        table.name
                    ));
                }
                endpoints
                    .iter()
                    .map(|endpoint| {
                        super::table_identifier(endpoint).ok_or_else(|| {
                            format!("SurrealDB graph endpoint '{endpoint}' cannot be safely quoted.")
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()
                    .map(|tables| tables.join(" | "))
            };
            let input = endpoint_list("in", &relation.in_tables)?;
            let output = endpoint_list("out", &relation.out_tables)?;
            let enforced = if relation.enforced { " ENFORCED" } else { "" };
            let lightweight = if relation.lightweight { " LIGHTWEIGHT" } else { "" };
            statements.push(format!(
                "DEFINE TABLE {name} TYPE RELATION IN {input} OUT {output}{enforced}{lightweight} {mode};"
            ));
        } else if mode == "SCHEMALESS" {
            statements.push(format!("DEFINE TABLE {name} TYPE ANY SCHEMALESS;"));
        } else {
            statements.push(format!("DEFINE TABLE {name} {mode};"));
        }
        for column in &table.columns {
            if relation.is_some() && matches!(column.name.as_str(), "in" | "out") {
                continue;
            }
            let field = super::table_identifier(&column.name).ok_or_else(|| {
                format!(
                    "SurrealDB field '{}.{}' cannot be safely quoted.",
                    table.name, column.name
                )
            })?;
            let kind = safe_type(&column.data_type).ok_or_else(|| {
                format!(
                    "SurrealDB field type for '{}.{}' cannot be safely scripted.",
                    table.name, column.name
                )
            })?;
            let kind = if table.native.is_none() && column.nullable && !kind.starts_with("option<")
            {
                format!("option<{kind}>")
            } else {
                kind.to_owned()
            };
            statements.push(format!("DEFINE FIELD {field} ON TABLE {name} TYPE {kind};"));
        }
    }
    Ok(statements.join("\n"))
}

fn validate_imported_table(schema: &Schema, table: &Table) -> Result<(), String> {
    let Some(native) = table
        .native
        .as_ref()
        .filter(|native| native.dialect == "surrealdb")
    else {
        return Ok(());
    };
    if schema.refresh_baseline.as_deref() != Some(schema.definition_key(true).as_str()) {
        return Err(format!(
            "Imported SurrealDB table '{}' has been edited; its stored definitions cannot be scripted safely.",
            table.name
        ));
    }
    if !native.unsupported.is_empty() {
        return Err(format!(
            "Cannot faithfully script imported SurrealDB table '{}': {}.",
            table.name,
            native.unsupported.join("; ")
        ));
    }
    Ok(())
}

fn safe_type(kind: &str) -> Option<&str> {
    let kind = kind.trim();
    let bytes = kind.as_bytes();
    let mut cursor = 0;
    if !parse_union(bytes, &mut cursor, 0) {
        return None;
    }
    skip_whitespace(bytes, &mut cursor);
    (cursor == bytes.len()).then_some(kind)
}

fn parse_union(bytes: &[u8], cursor: &mut usize, depth: usize) -> bool {
    if depth > 32 || !parse_atom(bytes, cursor, depth) {
        return false;
    }
    loop {
        skip_whitespace(bytes, cursor);
        if bytes.get(*cursor) != Some(&b'|') {
            return true;
        }
        *cursor += 1;
        if !parse_atom(bytes, cursor, depth) {
            return false;
        }
    }
}

fn parse_atom(bytes: &[u8], cursor: &mut usize, depth: usize) -> bool {
    skip_whitespace(bytes, cursor);
    let start = *cursor;
    while bytes
        .get(*cursor)
        .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
    {
        *cursor += 1;
    }
    if *cursor == start || !bytes[start].is_ascii_alphabetic() && bytes[start] != b'_' {
        return false;
    }
    skip_whitespace(bytes, cursor);
    if bytes.get(*cursor) != Some(&b'<') {
        return true;
    }
    *cursor += 1;
    loop {
        if !parse_union(bytes, cursor, depth + 1) {
            return false;
        }
        skip_whitespace(bytes, cursor);
        match bytes.get(*cursor) {
            Some(b',') => *cursor += 1,
            Some(b'>') => {
                *cursor += 1;
                return true;
            }
            _ => return false,
        }
    }
}

fn skip_whitespace(bytes: &[u8], cursor: &mut usize) {
    while bytes.get(*cursor).is_some_and(u8::is_ascii_whitespace) {
        *cursor += 1;
    }
}
