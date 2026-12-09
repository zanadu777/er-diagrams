use super::{
    csv::{InferredColumn, InferredTable},
    json::JsonColumn,
    layout::Layout,
    plan::{ImportPlan, InferredLink},
};
use rusqlite::{Connection, OpenFlags};
use std::{collections::HashSet, path::Path};

pub struct SqlitePreview {
    pub views: Vec<crate::diagram::models::DatabaseView>,
    pub table_definitions: Vec<crate::ddl::table_script::TableDefinition>,
    pub native_types: Vec<Vec<String>>,
    pub tables: Vec<InferredTable>,
    pub selected: Vec<bool>,
    pub links: Vec<InferredLink>,
    pub layout: Layout,
}

impl SqlitePreview {
    pub fn plan(&self) -> Result<ImportPlan, String> {
        let mut tables = Vec::new();
        let mut indices = vec![None; self.tables.len()];
        let mut names = HashSet::new();
        for (index, table) in self.tables.iter().enumerate() {
            if !self.selected[index] {
                continue;
            }
            table
                .validate()
                .map_err(|error| format!("{}: {error}", table.name))?;
            if !names.insert(table.name.trim().to_lowercase()) {
                return Err(format!("Table name '{}' is duplicated.", table.name));
            }
            indices[index] = Some(tables.len());
            tables.push(table.clone());
        }
        if tables.is_empty() {
            return Err("Select at least one table to import.".into());
        }
        let links = self
            .links
            .iter()
            .filter_map(|link| {
                Some(InferredLink {
                    child: indices[link.child]?,
                    parent: indices[link.parent]?,
                    foreign_key: link.foreign_key,
                    primary_key: link.primary_key,
                    foreign_key_group: link.foreign_key_group.clone(),
                })
            })
            .collect();
        Ok(ImportPlan { tables, links })
    }
}

pub fn infer_file(path: &Path) -> Result<SqlitePreview, String> {
    read_schema(path).map_err(|error| format!("{}: {error}", path.display()))
}

pub fn read_schema(path: &Path) -> Result<SqlitePreview, String> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("Could not open database: {e}"))?;
    connection
        .execute_batch("BEGIN")
        .map_err(|e| e.to_string())?;
    let names = connection
        .prepare("SELECT name FROM pragma_table_list WHERE schema = 'main' AND type IN ('table', 'virtual') AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' ORDER BY name")
        .and_then(|mut statement| statement.query_map([], |row| row.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>())
        .map_err(|e| format!("Could not read tables: {e}"))?;
    if names.is_empty() {
        return Err("The database contains no user tables.".into());
    }
    let mut tables = Vec::new();
    let mut primary_keys = Vec::new();
    let mut unique_keys = Vec::new();
    let mut native_types = Vec::new();
    for name in &names {
        let columns = connection.prepare(
            "SELECT name, type, \"notnull\", pk FROM pragma_table_xinfo(?1) WHERE hidden != 1 ORDER BY cid"
        ).and_then(|mut statement| statement.query_map([name], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, bool>(2)?, row.get::<_, usize>(3)?))
        })?.collect::<rusqlite::Result<Vec<_>>>())
            .map_err(|e| format!("Could not read columns of '{name}': {e}"))?;
        let mut keys: Vec<_> = columns
            .iter()
            .enumerate()
            .filter_map(|(index, column)| (column.3 > 0).then_some((column.3, index)))
            .collect();
        keys.sort_unstable();
        native_types.push(columns.iter().map(|column| {
            if column.1.trim().is_empty() { "BINARY".to_owned() } else { column.1.clone() }
        }).collect());
        primary_keys.push(keys.into_iter().map(|(_, index)| index).collect::<Vec<_>>());
        let indexes = connection.prepare(
            "SELECT name FROM pragma_index_list(?1) WHERE \"unique\" = 1 AND partial = 0"
        ).and_then(|mut statement| statement.query_map([name], |row| row.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>())
            .map_err(|e| format!("Could not read unique indexes of '{name}': {e}"))?;
        let mut table_keys = Vec::new();
        for index in indexes {
            let key = connection.prepare("SELECT name FROM pragma_index_info(?1) ORDER BY seqno")
                .and_then(|mut statement| statement.query_map([&index], |row| row.get::<_, Option<String>>(0))?.collect::<rusqlite::Result<Vec<_>>>())
                .map_err(|e| format!("Could not read unique index '{index}': {e}"))?;
            if let Some(key) = key.into_iter().map(|name| {
                let name = name?;
                columns.iter().position(|column| column.0.eq_ignore_ascii_case(&name))
            }).collect::<Option<Vec<_>>>() {
                table_keys.push(key);
            }
        }
        unique_keys.push(table_keys);
        let mut columns: Vec<_> = columns
            .into_iter()
            .map(|(name, data_type, not_null, pk)| {
                let (data_type, length) = logical_type(&data_type);
                InferredColumn {
                name,
                data_type,
                length,
                nullable: !not_null && pk == 0,
                primary_key: pk > 0,
                json: JsonColumn::default(),
            }})
            .collect();
        suggest_text_lengths(&connection, name, &mut columns)?;
        tables.push(InferredTable {
            layout: Layout::default(),
            name: name.clone(),
            json_table_prefix: None,
            columns,
            rows: 0,
        });
    }
    let mut links = Vec::new();
    for (child, name) in names.iter().enumerate() {
        let foreign_keys = connection.prepare("SELECT id, seq, \"table\", \"from\", \"to\" FROM pragma_foreign_key_list(?1) ORDER BY id, seq")
            .and_then(|mut statement| statement.query_map([name], |row| {
                Ok((row.get::<_, usize>(0)?, row.get::<_, usize>(1)?, row.get::<_, String>(2)?, row.get::<_, String>(3)?, row.get::<_, Option<String>>(4)?))
            })?.collect::<rusqlite::Result<Vec<_>>>())
            .map_err(|e| format!("Could not read foreign keys of '{name}': {e}"))?;
        for (id, seq, parent_name, from, to) in &foreign_keys {
            let parent = names
                .iter()
                .position(|n| n.eq_ignore_ascii_case(&parent_name))
                .ok_or_else(|| {
                    format!("Table '{name}' references missing table '{parent_name}'.")
                })?;
            let foreign_key = tables[child]
                .columns
                .iter()
                .position(|c| c.name.eq_ignore_ascii_case(&from))
                .ok_or_else(|| {
                    format!("Table '{name}' references missing foreign-key column '{from}'.")
                })?;
            if to.is_none()
                && foreign_keys.iter().filter(|key| key.0 == *id).count()
                    != primary_keys[parent].len()
            {
                return Err(format!(
                    "Foreign key '{name}.{from}' does not match the primary key of '{parent_name}'."
                ));
            }
            let primary_key = match to {
                Some(target) => tables[parent]
                    .columns
                    .iter()
                    .position(|c| c.name.eq_ignore_ascii_case(target)),
                None => primary_keys[parent].get(*seq).copied(),
            }
            .ok_or_else(|| {
                format!("Cannot resolve foreign key '{name}.{from}' targeting '{parent_name}'.")
            })?;
            links.push(InferredLink {
                child,
                foreign_key,
                parent,
                primary_key,
                foreign_key_group: Some(super::plan::InferredForeignKeyPart {
                    group: format!("{child}:{id}"),
                    ordinal: *seq,
                    count: foreign_keys.iter().filter(|key| key.0 == *id).count(),
                }),
            });
        }
        for link in &mut links {
            if link.child != child { continue; }
            let Some(group) = &link.foreign_key_group else { continue };
            let mut targets: Vec<_> = foreign_keys.iter().filter(|key| format!("{child}:{}", key.0) == group.group)
                .map(|(_, seq, _, _, to)| match to {
                    Some(target) => tables[link.parent].columns.iter().position(|column| column.name.eq_ignore_ascii_case(target)),
                    None => primary_keys[link.parent].get(*seq).copied(),
                }).collect::<Option<Vec<_>>>().unwrap_or_default();
            targets.sort_unstable();
            let matches = |key: &Vec<usize>| {
                let mut key = key.clone();
                key.sort_unstable();
                !key.is_empty() && key == targets
            };
            if !matches(&primary_keys[link.parent]) && !unique_keys[link.parent].iter().any(matches) {
                link.foreign_key_group = None;
            }
        }
    }
    let selected = vec![true; tables.len()];
    Ok(SqlitePreview {
        views: connection.prepare("SELECT name, sql FROM sqlite_schema WHERE type = 'view' ORDER BY name")
            .and_then(|mut statement| statement.query_map([], |row| Ok(crate::diagram::models::DatabaseView {
                name: row.get(0)?, definition: row.get(1)?,
            }))?.collect::<rusqlite::Result<Vec<_>>>())
            .map_err(|error| format!("Could not read views: {error}"))?,
        table_definitions: Vec::new(),
        native_types,
        tables,
        selected,
        links,
        layout: Layout::default(),
    })
}

pub fn logical_type(declaration: &str) -> (String, Option<u32>) {
    let trimmed = declaration.trim();
    let upper = trimmed.to_ascii_uppercase();
    let base = upper.split('(').next().unwrap_or("").trim();
    let length = || {
        upper.strip_prefix(base)?.trim().strip_prefix('(')?.strip_suffix(')')?
            .trim().parse::<u32>().ok().filter(|length| *length > 0)
    };
    match base {
        "" | "BLOB" | "BINARY" | "VARBINARY" => ("BINARY".into(), length()),
        "TEXT" | "CHAR" | "CHARACTER" | "VARCHAR" | "NCHAR" | "NVARCHAR"
        | "CLOB" => ("TEXT".into(), length()),
        "INT" | "INTEGER" | "TINYINT" | "SMALLINT" | "MEDIUMINT" | "BIGINT"
        | "UNSIGNED BIG INT" | "INT2" | "INT8" => ("INTEGER".into(), None),
        "REAL" | "DOUBLE" | "DOUBLE PRECISION" | "FLOAT" => ("REAL".into(), None),
        "BOOLEAN" | "BOOL" => ("BOOLEAN".into(), None),
        "DATE" => ("DATE".into(), None),
        "TIME" => ("TIME".into(), None),
        "DATETIME" => ("DATETIME".into(), None),
        "UUID" => ("UUID".into(), None),
        "DECIMAL" | "NUMERIC" => {
            let suffix = upper.strip_prefix(base).unwrap().trim();
            (format!("DECIMAL{suffix}"), None)
        }
        _ => (trimmed.to_owned(), None),
    }
}

pub fn suggest_text_lengths(
    connection: &Connection,
    table: &str,
    columns: &mut [InferredColumn],
) -> Result<(), String> {
    let text_columns: Vec<_> = columns
        .iter()
        .enumerate()
        .filter(|(_, column)| column.data_type.trim().eq_ignore_ascii_case("TEXT") && column.length.is_none())
        .map(|(index, column)| (index, quote_identifier(&column.name)))
        .collect();
    if text_columns.is_empty() {
        return Ok(());
    }

    let expressions = text_columns
        .iter()
        .map(|(_, name)| format!("CASE WHEN typeof({name}) = 'text' THEN {name} END"))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!("SELECT {expressions} FROM main.{}", quote_identifier(table));
    let context = |error| format!("Could not examine text values in '{table}': {error}");
    let mut statement = connection.prepare(&sql).map_err(context)?;
    let mut rows = statement.query([]).map_err(context)?;
    while let Some(row) = rows.next().map_err(context)? {
        for (result_index, (column_index, _)) in text_columns.iter().enumerate() {
            let value: Option<String> = row.get(result_index).map_err(context)?;
            if let Some(value) = value {
                let length = u32::try_from(value.chars().count()).map_err(|_| {
                    format!(
                        "A value in '{}.{}' is too long to measure.",
                        table, columns[*column_index].name
                    )
                })?;
                if length > 0 {
                    let column = &mut columns[*column_index];
                    column.length = Some(column.length.unwrap_or(0).max(length));
                }
            }
        }
    }
    Ok(())
}

pub fn quote_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}
