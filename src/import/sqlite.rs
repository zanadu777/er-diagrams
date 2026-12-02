use super::{
    csv::{InferredColumn, InferredTable},
    json::JsonColumn,
    layout::Layout,
    plan::{ImportPlan, InferredLink},
};
use rusqlite::{Connection, OpenFlags};
use std::{collections::HashSet, path::Path};

pub(crate) struct SqlitePreview {
    pub(crate) native_types: Vec<Vec<String>>,
    pub(crate) tables: Vec<InferredTable>,
    pub(crate) selected: Vec<bool>,
    pub(crate) links: Vec<InferredLink>,
    pub(crate) layout: Layout,
}

impl SqlitePreview {
    pub(crate) fn plan(&self) -> Result<ImportPlan, String> {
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
                })
            })
            .collect();
        Ok(ImportPlan { tables, links })
    }
}

pub(crate) fn infer_file(path: &Path) -> Result<SqlitePreview, String> {
    read_schema(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn read_schema(path: &Path) -> Result<SqlitePreview, String> {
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
        let mut columns: Vec<_> = columns
            .into_iter()
            .map(|(name, data_type, not_null, pk)| InferredColumn {
                name,
                data_type: if data_type.trim().is_empty() {
                    "BINARY".into()
                } else {
                    data_type
                },
                length: None,
                nullable: !not_null && pk == 0,
                primary_key: pk > 0,
                json: JsonColumn::default(),
            })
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
            });
        }
    }
    let selected = vec![true; tables.len()];
    Ok(SqlitePreview {
        native_types,
        tables,
        selected,
        links,
        layout: Layout::default(),
    })
}

fn suggest_text_lengths(
    connection: &Connection,
    table: &str,
    columns: &mut [InferredColumn],
) -> Result<(), String> {
    let text_columns: Vec<_> = columns
        .iter()
        .enumerate()
        .filter(|(_, column)| column.data_type.trim().eq_ignore_ascii_case("TEXT"))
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

fn quote_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database(sql: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("schema.db");
        let connection = Connection::open(&path).unwrap();
        connection.execute_batch(sql).unwrap();
        drop(connection);
        (dir, path)
    }

    #[test]
    fn suggests_longest_observed_text_lengths_without_changing_database() {
        let (_dir, path) = database(
            r#"
            CREATE TABLE "odd""name" ("quoted""column" TEXT, empty TEXT, mixed TEXT, custom VARCHAR(50));
            INSERT INTO "odd""name" VALUES ('é', NULL, x'11223344', 'first');
            INSERT INTO "odd""name" VALUES ('  界界  ', '', 'a' || char(0) || 'bc', 'second');
            "#,
        );
        let preview = infer_file(&path).unwrap();
        let columns = &preview.tables[0].columns;
        assert_eq!(columns[0].length, Some(6));
        assert_eq!(columns[1].length, None);
        assert_eq!(columns[2].length, Some(4));
        assert_eq!(columns[3].data_type, "VARCHAR(50)");
        assert_eq!(columns[3].length, None);
        assert_eq!(preview.plan().unwrap().tables[0].columns[0].length, Some(6));
        let connection =
            Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(
            connection
                .query_row("SELECT count(*) FROM \"odd\"\"name\"", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            2
        );
    }

    #[test]
    fn imports_declared_columns_and_explicit_implicit_and_composite_relationships() {
        let (_dir, path) = database(
            r#"
            CREATE TABLE "parent's table" ("part a" TEXT NOT NULL, b INTEGER NOT NULL,
                label VARCHAR(50), PRIMARY KEY ("part a", b)) WITHOUT ROWID;
            CREATE TABLE child (a TEXT, b INTEGER, raw, computed INTEGER GENERATED ALWAYS AS (b + 1) VIRTUAL,
                FOREIGN KEY (a, b) REFERENCES "parent's table");
            CREATE TABLE self_ref (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES self_ref(id));
            CREATE VIEW ignored AS SELECT * FROM child;
            "#,
        );
        let preview = infer_file(&path).unwrap();
        assert_eq!(preview.tables.len(), 3);
        let table_index = |name| preview.tables.iter().position(|t| t.name == name).unwrap();
        let parent = table_index("parent's table");
        let child = table_index("child");
        let self_ref = table_index("self_ref");
        let parent_columns = &preview.tables[parent].columns;
        assert!(parent_columns[0].primary_key);
        assert!(parent_columns[1].primary_key);
        assert_eq!(parent_columns[2].data_type, "VARCHAR(50)");
        assert!(parent_columns[2].nullable);
        assert_eq!(preview.tables[child].columns[2].data_type, "BINARY");
        assert_eq!(preview.tables[child].columns[3].name, "computed");
        let links: Vec<_> = preview.links.iter().filter(|l| l.child == child).collect();
        assert_eq!(links.len(), 2);
        assert_eq!(
            (links[0].foreign_key, links[0].parent, links[0].primary_key),
            (0, parent, 0)
        );
        assert_eq!(
            (links[1].foreign_key, links[1].parent, links[1].primary_key),
            (1, parent, 1)
        );
        assert!(
            preview
                .links
                .iter()
                .any(|l| l.child == self_ref && l.parent == self_ref)
        );
        assert_eq!(preview.plan().unwrap().links.len(), 3);
    }

    #[test]
    fn selection_and_edits_preserve_links_and_validate_names() {
        let (_dir, path) = database(
            "CREATE TABLE parent (id INTEGER PRIMARY KEY); \
             CREATE TABLE child (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES parent(id));",
        );
        let mut preview = infer_file(&path).unwrap();
        let parent = preview
            .tables
            .iter()
            .position(|t| t.name == "parent")
            .unwrap();
        let child = preview
            .tables
            .iter()
            .position(|t| t.name == "child")
            .unwrap();
        preview.tables[parent].name = "renamed".into();
        preview.tables[child].columns[1].name = "reference".into();
        let plan = preview.plan().unwrap();
        let link = &plan.links[0];
        assert_eq!(plan.tables[link.parent].name, "renamed");
        assert_eq!(
            plan.tables[link.child].columns[link.foreign_key].name,
            "reference"
        );
        preview.selected[parent] = false;
        let plan = preview.plan().unwrap();
        assert_eq!(plan.tables.len(), 1);
        assert!(plan.links.is_empty());
        preview.selected[child] = false;
        assert!(preview.plan().is_err());
        preview.selected.fill(true);
        preview.tables[parent].name = "CHILD".into();
        assert!(preview.plan().is_err());
    }

    #[test]
    fn reports_bad_files_empty_databases_and_dangling_foreign_keys() {
        let (dir, path) = database("CREATE TABLE child (id INTEGER REFERENCES missing(id));");
        assert!(infer_file(&path).err().unwrap().contains("missing table"));
        let empty = dir.path().join("empty.db");
        drop(Connection::open(&empty).unwrap());
        assert!(infer_file(&empty).err().unwrap().contains("no user tables"));
        let missing = dir.path().join("missing.db");
        assert!(infer_file(&missing).is_err());
        assert!(!missing.exists());
        let invalid = dir.path().join("invalid.db");
        std::fs::write(&invalid, "not a database").unwrap();
        assert!(infer_file(&invalid).is_err());
        let (_dir, mismatch) = database(
            "CREATE TABLE parent (a INTEGER, b INTEGER, PRIMARY KEY (a, b)); \
             CREATE TABLE child (a INTEGER REFERENCES parent);",
        );
        assert!(
            infer_file(&mismatch)
                .err()
                .unwrap()
                .contains("does not match")
        );
    }
}
