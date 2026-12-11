use crate::diagram::models::DatabaseSource;
use rusqlite::{Connection, params};
use std::path::{Path, PathBuf};

pub const PAGE_SIZE: usize = 50;

#[derive(Clone, Debug)]
pub struct Entry {
    pub id: i64,
    pub sql: String,
    pub first_run: String,
    pub last_run: String,
    pub run_count: i64,
}

pub fn database_path(settings: &Path) -> Result<PathBuf, String> {
    let parent = settings
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or("Invalid settings directory.")?;
    Ok(parent.join("query-history.sqlite3"))
}

pub fn open(settings: &Path) -> Result<Connection, String> {
    let path = database_path(settings)?;
    let parent = path.parent().ok_or("Invalid query history directory.")?;
    std::fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    let connection =
        Connection::open(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    connection
        .busy_timeout(std::time::Duration::from_secs(2))
        .map_err(|error| error.to_string())?;
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS query_history (
            id INTEGER PRIMARY KEY,
            host TEXT NOT NULL COLLATE NOCASE,
            port INTEGER NOT NULL,
            database_name TEXT NOT NULL COLLATE NOCASE,
            sql_text TEXT NOT NULL,
            first_run TEXT NOT NULL,
            last_run TEXT NOT NULL,
            run_count INTEGER NOT NULL,
            UNIQUE(host, port, database_name, sql_text)
        );",
        )
        .map_err(|error| format!("Could not initialize {}: {error}", path.display()))?;
    Ok(connection)
}

/// History host recorded for database files; kept as "sqlite" for existing history.
pub const FILE_HISTORY_HOST: &str = "sqlite";

pub fn identity(source: &DatabaseSource) -> Result<(&str, u16, &str), String> {
    let label = source.dbms().label();
    match (source.server_address(), source.file_path()) {
        (Some((host, port, database)), _) => {
            let port = port
                .trim()
                .parse::<u16>()
                .map_err(|_| format!("Invalid {label} port."))?;
            if host.trim().is_empty() || database.trim().is_empty() || port == 0 {
                return Err(format!("Invalid {label} connection for query history."));
            }
            Ok((host.trim(), port, database.trim()))
        }
        // Port 0 is invalid for servers, so file entries cannot collide with them.
        (None, Some(path)) => {
            let path = path.to_str().ok_or_else(|| format!("The {label} file path is not valid Unicode."))?;
            if path.trim().is_empty() {
                return Err(format!("Invalid {label} file for query history."));
            }
            Ok((FILE_HISTORY_HOST, 0, path))
        }
        (None, None) => Err(format!("Invalid {label} source for query history.")),
    }
}

pub fn record(settings: &Path, source: &DatabaseSource, sql: &str) -> Result<(), String> {
    let (host, port, database) = identity(source)?;
    let connection = open(settings)?;
    connection.execute(
        "INSERT INTO query_history (host, port, database_name, sql_text, first_run, last_run, run_count)
         VALUES (?1, ?2, ?3, ?4, strftime('%Y-%m-%d %H:%M:%f', 'now'), strftime('%Y-%m-%d %H:%M:%f', 'now'), 1)
         ON CONFLICT(host, port, database_name, sql_text) DO UPDATE SET
           last_run = MAX(query_history.last_run, excluded.last_run),
           run_count = query_history.run_count + 1",
        params![host, port, database, sql],
    ).map_err(|error| format!("Could not save query history: {error}"))?;
    Ok(())
}

pub fn search(
    settings: &Path,
    source: &DatabaseSource,
    text: &str,
    page: usize,
) -> Result<(Vec<Entry>, bool), String> {
    let (host, port, database) = identity(source)?;
    let offset = page
        .checked_mul(PAGE_SIZE)
        .and_then(|value| i64::try_from(value).ok())
        .ok_or("Query history page is out of range.")?;
    let connection = open(settings)?;
    let mut statement = connection.prepare(
        "SELECT id, sql_text, first_run, last_run, run_count FROM query_history
         WHERE host = ?1 AND port = ?2 AND database_name = ?3 AND instr(lower(sql_text), lower(?4)) > 0
         ORDER BY last_run DESC, id DESC LIMIT ?5 OFFSET ?6"
    ).map_err(|error| format!("Could not search query history: {error}"))?;
    let mut entries = statement
        .query_map(
            params![host, port, database, text, (PAGE_SIZE + 1) as i64, offset],
            |row| {
                Ok(Entry {
                    id: row.get(0)?,
                    sql: row.get(1)?,
                    first_run: row.get(2)?,
                    last_run: row.get(3)?,
                    run_count: row.get(4)?,
                })
            },
        )
        .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
        .map_err(|error| format!("Could not read query history: {error}"))?;
    let more = entries.len() > PAGE_SIZE;
    entries.truncate(PAGE_SIZE);
    Ok((entries, more))
}
