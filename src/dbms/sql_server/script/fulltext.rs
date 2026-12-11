use crate::dbms::sql_server::SQL_SERVER;
use crate::dbms::sql_server::dialect as sql_server;
use crate::ddl::{identifier_quoting::IdentifierQuoting, metadata::current_column};
use crate::diagram::Table;

pub fn statements(table: &Table, quoting: IdentifierQuoting) -> Result<Vec<String>, String> {
    let metadata = table
        .native
        .as_ref()
        .ok_or("Missing native table metadata.")?;
    let fulltext = metadata
        .fulltext
        .as_ref()
        .ok_or("Full-text index is missing.")?;
    if let Some(warning) = metadata
        .unsupported
        .iter()
        .find(|warning| warning.contains("full-text"))
    {
        return Err(format!(
            "Cannot faithfully script full-text index: {warning}."
        ));
    }
    let quote = |name: &str| quoting.quote(name, SQL_SERVER);
    let target = sql_server::table_name(&table.name, quoting)?;
    let key = metadata
        .indexes
        .iter()
        .find(|index| index.name == fulltext.key && index.unique)
        .ok_or("Full-text key index is missing or no longer unique.")?;
    let keys = if key.primary {
        table
            .columns
            .iter()
            .filter(|column| column.primary_key)
            .collect::<Vec<_>>()
    } else {
        key.columns
            .iter()
            .map(|(name, _)| current_column(table, name))
            .collect::<Result<Vec<_>, _>>()?
    };
    if keys.len() != 1 || keys[0].nullable {
        return Err(format!(
            "Full-text index on '{}' requires a single-column, non-nullable unique key.",
            table.name
        ));
    }
    let columns = fulltext
        .columns
        .iter()
        .map(|(name, type_column, language, semantics)| {
            let type_clause = match type_column {
                Some(name) => format!(" TYPE COLUMN {}", quote(&current_column(table, name)?.name)),
                None => String::new(),
            };
            Ok(format!(
                "{}{type_clause} LANGUAGE {language}{}",
                quote(&current_column(table, name)?.name),
                if *semantics {
                    " STATISTICAL_SEMANTICS"
                } else {
                    ""
                }
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    if columns.is_empty() {
        return Err("Full-text index has no columns.".into());
    }
    if !matches!(fulltext.tracking.as_str(), "AUTO" | "MANUAL" | "OFF") {
        return Err("Invalid full-text change tracking metadata.".into());
    }
    let mut statements = vec![format!(
        "CREATE FULLTEXT INDEX ON {target} ({}) KEY INDEX {} ON {} WITH (CHANGE_TRACKING = {}, STOPLIST = {});",
        columns.join(", "),
        quote(&fulltext.key),
        quote(&fulltext.catalog),
        fulltext.tracking,
        if fulltext.system_stoplist {
            "SYSTEM"
        } else {
            "OFF"
        }
    )];
    if !fulltext.enabled {
        statements.push(format!("ALTER FULLTEXT INDEX ON {target} DISABLE;"));
    }
    Ok(statements)
}
