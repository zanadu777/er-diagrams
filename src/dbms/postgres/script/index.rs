use super::{columns_unchanged, metadata, primary_ids};
use crate::dbms::postgres::POSTGRES;
use crate::dbms::postgres::dialect::{format_table_identity, table_name};
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::metadata::{IndexDefinition, current_column};
use crate::diagram::Table;

/// Rebuilds an index or key definition from its structured metadata. Returns `None` when the
/// definition contains elements that cannot be represented (expressions, exclusion constraints).
pub fn rebuild_index(
    index: &IndexDefinition,
    target: &str,
    names: &dyn Fn(&str) -> Option<String>,
    quoting: IdentifierQuoting,
) -> Option<String> {
    if index.constraint && !index.primary && !index.unique {
        return None;
    }
    let mut columns = Vec::new();
    for (name, descending) in &index.columns {
        if name.is_empty() {
            return None;
        }
        columns.push(format!(
            "{}{}",
            quoting.quote(&names(name)?, POSTGRES),
            if *descending { " DESC" } else { "" }
        ));
    }
    if columns.is_empty() {
        return None;
    }
    let included = index
        .included
        .iter()
        .map(|name| names(name).map(|name| quoting.quote(&name, POSTGRES)))
        .collect::<Option<Vec<_>>>()?;
    let include = if included.is_empty() {
        String::new()
    } else {
        format!(" INCLUDE ({})", included.join(", "))
    };
    Some(if index.primary || index.constraint {
        format!(
            "{} ({}){include}",
            if index.primary {
                "PRIMARY KEY"
            } else {
                "UNIQUE"
            },
            columns.join(", ")
        )
    } else {
        format!(
            "CREATE {}INDEX {} ON {target} USING {} ({}){include}{}",
            if index.unique { "UNIQUE " } else { "" },
            quoting.quote(&index.name, POSTGRES),
            index.kind,
            columns.join(", "),
            index
                .filter
                .as_ref()
                .map_or(String::new(), |filter| format!(" WHERE {filter}"))
        )
    })
}

/// Whether the stored definition can be regenerated from the structured fields.
pub fn is_custom(index: &IndexDefinition, schema: Option<&str>, original_table: &str) -> bool {
    let Some(definition) = &index.definition else {
        return true;
    };
    let Ok(target) = format_table_identity(schema, original_table, IdentifierQuoting::WhenNeeded) else {
        return true;
    };
    rebuild_index(
        index,
        &target,
        &|name| Some(name.to_owned()),
        IdentifierQuoting::WhenNeeded,
    )
    .as_deref()
        != Some(definition.as_str())
}

fn current_names(table: &Table) -> impl Fn(&str) -> Option<String> + '_ {
    move |name| {
        current_column(table, name)
            .ok()
            .map(|column| column.name.clone())
    }
}

pub fn key_body(
    table: &Table,
    index: &IndexDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let metadata = metadata(table)?;
    if columns_unchanged(table, metadata) {
        if let Some(definition) = &index.definition {
            return Ok(definition.clone());
        }
    }
    let label = if index.primary {
        "primary key"
    } else if index.unique {
        "unique constraint"
    } else {
        "exclusion constraint"
    };
    if index.custom {
        return Err(format!(
            "The {label} '{}' on '{}' uses options or expressions that cannot be rewritten after renaming or deleting columns.",
            index.name, table.name
        ));
    }
    for (name, _) in &index.columns {
        current_column(table, name)?;
    }
    for name in &index.included {
        current_column(table, name)?;
    }
    rebuild_index(index, "", &current_names(table), quoting).ok_or_else(|| {
        format!(
            "The {label} '{}' on '{}' cannot be rebuilt from the edited model.",
            index.name, table.name
        )
    })
}

pub fn key_statement(
    table: &Table,
    index: &IndexDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let metadata = metadata(table)?;
    let target = table_name(table, quoting)?;
    let name = quoting.quote(&index.name, POSTGRES);
    let (primary, saved) = primary_ids(table, Some(metadata));
    if index.primary && primary != saved {
        if primary.is_empty() {
            return Err(format!("'{}' no longer has a primary key.", table.name));
        }
        let columns = table
            .columns
            .iter()
            .filter(|column| column.primary_key)
            .map(|column| quoting.quote(&column.name, POSTGRES))
            .collect::<Vec<_>>();
        return Ok(format!(
            "ALTER TABLE {target} ADD CONSTRAINT {name} PRIMARY KEY ({});",
            columns.join(", ")
        ));
    }
    Ok(format!(
        "ALTER TABLE {target} ADD CONSTRAINT {name} {};",
        key_body(table, index, quoting)?
    ))
}

pub fn index_statement(
    table: &Table,
    index: &IndexDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if index.primary || index.constraint {
        return key_statement(table, index, quoting);
    }
    let metadata = metadata(table)?;
    let target = table_name(table, quoting)?;
    let unchanged = columns_unchanged(table, metadata);
    if unchanged {
        if let Some(definition) = &index.definition {
            if metadata.original_name == table.name && metadata.original_schema == table.schema_name {
                return Ok(format!("{definition};"));
            }
            let original = format_table_identity(metadata.original_schema.as_deref(), &metadata.original_name, IdentifierQuoting::WhenNeeded)?;
            let pattern = format!(" ON {original} USING ");
            if definition.matches(&pattern).count() == 1 {
                return Ok(format!(
                    "{};",
                    definition.replacen(&pattern, &format!(" ON {target} USING "), 1)
                ));
            }
        }
    }
    if index.custom {
        return Err(format!(
            "Index '{}' on '{}' uses expressions, operator classes or options that cannot be rewritten after renaming the table or its columns.",
            index.name, table.name
        ));
    }
    if index.filter.is_some() && !unchanged {
        return Err(format!(
            "Filtered index '{}' references renamed/deleted columns of '{}'; update its predicate before scripting.",
            index.name, table.name
        ));
    }
    for (name, _) in &index.columns {
        current_column(table, name)?;
    }
    for name in &index.included {
        current_column(table, name)?;
    }
    rebuild_index(index, &target, &current_names(table), quoting)
        .map(|sql| format!("{sql};"))
        .ok_or_else(|| {
            format!(
                "Index '{}' on '{}' cannot be rebuilt from the edited model.",
                index.name, table.name
            )
        })
}
