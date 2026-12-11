use crate::dbms::sql_server::SQL_SERVER;
use super::table::index_columns;
use crate::dbms::sql_server::dialect as sql_server;
use crate::ddl::{identifier_quoting::IdentifierQuoting, metadata::{IndexDefinition, current_column}};
use crate::diagram::Table;

pub fn statement(
    table: &Table,
    index: &IndexDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let quote = |name: &str| quoting.quote(name, SQL_SERVER);
    let target = sql_server::table_name(&table.name, quoting)?;
    if let Some(warning) = table.native.as_ref().and_then(|metadata| {
        metadata.unsupported.iter().find(|warning| {
            warning.contains(&format!("index '{}'", index.name))
                || warning.contains("compressed table storage")
        })
    }) {
        return Err(format!(
            "Cannot faithfully script index '{}': {warning}.",
            index.name
        ));
    }
    if index.columns.is_empty() {
        return Err(format!("Index '{}' has no key columns.", index.name));
    }
    if index.primary || index.constraint {
        if !matches!(index.kind.as_str(), "CLUSTERED" | "NONCLUSTERED") {
            return Err(format!("Unsupported key index kind '{}'.", index.kind));
        }
        if index.primary {
            for column in table.columns.iter().filter(|column| column.primary_key) {
                if column.nullable {
                    return Err(format!(
                        "Primary-key column '{}.{}' is nullable.",
                        table.name, column.name
                    ));
                }
            }
        }
        let changed_primary = index.primary
            && table.native.as_ref().is_some_and(|metadata| {
                metadata
                    .original_columns
                    .iter()
                    .filter(|column| column.primary_key)
                    .map(|column| column.id)
                    .collect::<Vec<_>>()
                    != table
                        .columns
                        .iter()
                        .filter(|column| column.primary_key)
                        .map(|column| column.id)
                        .collect::<Vec<_>>()
            });
        let columns = if changed_primary {
            let keys = table
                .columns
                .iter()
                .filter(|column| column.primary_key)
                .collect::<Vec<_>>();
            if keys.is_empty() {
                return Err(format!(
                    "Primary key '{}' has been removed from the physical table.",
                    index.name
                ));
            }
            for column in &keys {
                sql_server::validate_key_type(column)?;
            }
            keys.iter()
                .map(|column| quote(&column.name))
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            index_columns(table, index, quoting)?
        };
        return Ok(format!(
            "ALTER TABLE {target} ADD CONSTRAINT {} {} {} ({}){}{};",
            quote(&index.name),
            if index.primary {
                "PRIMARY KEY"
            } else {
                "UNIQUE"
            },
            index.kind,
            columns,
            index.options,
            index.storage
        ));
    }
    if index.kind == "XML" {
        if index.xml_parent.is_some()
            && !matches!(index.options.as_str(), "PATH" | "VALUE" | "PROPERTY")
        {
            return Err(format!(
                "XML index '{}' has incomplete secondary-index metadata.",
                index.name
            ));
        }
        let column = index.columns.first().ok_or("XML index has no column.")?;
        if !current_column(table, &column.0)?
            .data_type
            .eq_ignore_ascii_case("xml")
        {
            return Err(format!(
                "XML index '{}' requires an XML column.",
                index.name
            ));
        }
        let using = index.xml_parent.as_ref().map_or(String::new(), |parent| {
            format!(" USING XML INDEX {} FOR {}", quote(parent), index.options)
        });
        return Ok(format!(
            "CREATE {}XML INDEX {} ON {target} ({}){using};",
            if index.xml_parent.is_none() {
                "PRIMARY "
            } else {
                ""
            },
            quote(&index.name),
            quote(&current_column(table, &column.0)?.name)
        ));
    }
    if index.kind == "SPATIAL" {
        let column = index
            .columns
            .first()
            .ok_or("Spatial index has no column.")?;
        if !index.options.starts_with(" USING ") {
            return Err(format!(
                "Spatial index '{}' has no tessellation metadata.",
                index.name
            ));
        }
        if !matches!(
            current_column(table, &column.0)?
                .data_type
                .to_ascii_lowercase()
                .as_str(),
            "geography" | "geometry"
        ) {
            return Err(format!(
                "Spatial index '{}' requires a geography/geometry column.",
                index.name
            ));
        }
        return Ok(format!(
            "CREATE SPATIAL INDEX {} ON {target} ({}){}{};",
            quote(&index.name),
            quote(&current_column(table, &column.0)?.name),
            index.options,
            index.storage
        ));
    }
    if !matches!(index.kind.as_str(), "CLUSTERED" | "NONCLUSTERED") {
        return Err(format!(
            "Index '{}' of kind '{}' cannot be scripted yet.",
            index.name, index.kind
        ));
    }
    if index.filter.is_some()
        && table.native.as_ref().is_some_and(|metadata| {
            metadata.original_columns.iter().any(|saved| {
                !table
                    .columns
                    .iter()
                    .any(|column| column.id == saved.id && column.name == saved.name)
            })
        })
    {
        return Err(format!(
            "Index '{}' has a filter and renamed/deleted columns; update its expression before scripting.",
            index.name
        ));
    }
    let include = if index.included.is_empty() {
        String::new()
    } else {
        format!(
            " INCLUDE ({})",
            index
                .included
                .iter()
                .map(|name| current_column(table, name).map(|column| quote(&column.name)))
                .collect::<Result<Vec<_>, _>>()?
                .join(", ")
        )
    };
    let filter = index
        .filter
        .as_ref()
        .map_or(String::new(), |filter| format!(" WHERE {filter}"));
    Ok(format!(
        "CREATE {}{} INDEX {} ON {target} ({}){include}{filter}{}{};",
        if index.unique { "UNIQUE " } else { "" },
        index.kind,
        quote(&index.name),
        index_columns(table, index, quoting)?,
        index.options,
        index.storage
    ))
}

pub fn disable(
    table: &Table,
    index: &IndexDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    Ok(format!(
        "ALTER INDEX {} ON {} DISABLE;",
        quoting.quote(&index.name, SQL_SERVER),
        sql_server::table_name(&table.name, quoting)?
    ))
}
