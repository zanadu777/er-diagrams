use crate::dbms::query::{QueryBackend, QueryResult};
use std::path::PathBuf;

pub struct Backend {
    path: PathBuf,
    profile: Option<crate::vault::Profile>,
    #[cfg(windows)]
    connection: Option<odbc_api::Connection<'static>>,
}

impl Backend {
    pub fn new(path: PathBuf, profile: Option<crate::vault::Profile>) -> Self {
        Self {
            path,
            profile,
            #[cfg(windows)]
            connection: None,
        }
    }

    fn password(&self) -> Option<&str> {
        self.profile
            .as_ref()
            .map(|profile| profile.password.as_str())
            .filter(|password| !password.is_empty())
    }
}

#[cfg(windows)]
impl QueryBackend for Backend {
    fn connect(&mut self) -> Result<(), String> {
        if !self.path.is_file() {
            return Err(format!(
                "Access database '{}' does not exist.",
                self.path.display()
            ));
        }
        jetdb::PageReader::open_with_password(&self.path, self.password())
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    fn execute(&mut self, sql: &str) -> QueryResult {
        use crate::dbms::query::{
            MAX_CELL_BYTES, MAX_COLUMNS, ResultBudget, ResultSet, header_size, row_size,
            truncate_cell,
        };
        use odbc_api::{Cursor, ResultSetMetadata};
        use odbc_api::{buffers::Indicator, parameter::VarWCharBox};
        if self.connection.is_none() {
            if let Some((projection, table)) = super::native::simple_read(sql) {
                match super::native::read(&self.path, self.password(), &table, &projection) {
                    Ok(result) => return result,
                    Err(error) if error == super::native::LINKED_TABLE_REQUIRES_ODBC => {}
                    Err(error) => {
                        return QueryResult {
                            failed: true,
                            message: format!("Access read failed: {error}"),
                            ..Default::default()
                        };
                    }
                }
            }
            if let Err(error) = self.connect_driver() {
                return QueryResult {
                    failed: true,
                    message: error,
                    ..Default::default()
                };
            }
        }
        let Some(connection) = &self.connection else {
            return QueryResult {
                failed: true,
                message: "Not connected to Access.".into(),
                ..Default::default()
            };
        };
        let outcome = (|| -> Result<QueryResult, String> {
            let mut statement = connection.preallocate().map_err(|e| e.to_string())?;
            if let Some(mut cursor) = statement.execute(sql, ()).map_err(|e| e.to_string())? {
                let columns = cursor
                    .column_names()
                    .map_err(|e| e.to_string())?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| e.to_string())?;
                if columns.len() > MAX_COLUMNS {
                    return Err("The result has too many columns.".into());
                }
                let mut budget = ResultBudget::default();
                if !budget.reserve(header_size(columns.iter().map(String::as_str)), false) {
                    return Err("Result headers exceed the size limit.".into());
                }
                let mut set = ResultSet {
                    columns,
                    ..Default::default()
                };
                while let Some(mut row) = cursor.next_row().map_err(|e| e.to_string())? {
                    let mut values = Vec::new();
                    for index in 1..=set.columns.len() {
                        let mut text = VarWCharBox::from_buffer(
                            vec![0u16; MAX_CELL_BYTES + 1].into_boxed_slice(),
                            Indicator::Null,
                        );
                        row.get_data(index as u16, &mut text)
                            .map_err(|e| e.to_string())?;
                        values.push(match text.as_slice() {
                            None => "NULL".into(),
                            Some(value) => {
                                let mut value = String::from_utf16_lossy(value);
                                if !text.is_complete() {
                                    value.push_str(" [truncated]");
                                }
                                truncate_cell(&value)
                            }
                        });
                    }
                    if !budget.reserve(row_size(&values), true) {
                        set.truncated = true;
                        break;
                    }
                    set.rows.push(values);
                }
                let truncated = set.truncated;
                let message = format!(
                    "({} rows returned{})",
                    set.rows.len(),
                    if truncated { ", truncated" } else { "" }
                );
                Ok(QueryResult {
                    sets: vec![set],
                    truncated,
                    message,
                    ..Default::default()
                })
            } else {
                Ok(QueryResult {
                    message: "Statement completed.".into(),
                    ..Default::default()
                })
            }
        })();
        match outcome {
            Ok(result) => result,
            Err(error) => {
                self.close();
                QueryResult {
                    failed: true,
                    message: format!("Access query failed: {error}"),
                    ..Default::default()
                }
            }
        }
    }

    fn close(&mut self) {
        drop(self.connection.take());
    }
}

#[cfg(windows)]
impl Backend {
    fn connect_driver(&mut self) -> Result<(), String> {
        let path = self
            .path
            .to_str()
            .ok_or("The Access database path is not valid Unicode.")?;
        if path.contains('\0') {
            return Err("The Access database path contains a NUL character.".into());
        }
        let connection_string = zeroize::Zeroizing::new(format!(
            "Driver={{Microsoft Access Driver (*.mdb, *.accdb)}};DBQ={};{}",
            odbc_api::escape_attribute_value(path),
            self.password()
                .map(|password| format!("PWD={};", odbc_api::escape_attribute_value(password)))
                .unwrap_or_default()
        ));
        let environment = odbc_api::environment().map_err(|error| error.to_string())?;
        let connection = environment.connect_with_connection_string(&connection_string, Default::default())
            .map_err(|error| {
                let error = error.to_string();
                let error = self
                    .password()
                    .map(|password| error.replace(password, "[redacted]"))
                    .unwrap_or(error);
                format!("Could not connect to Access. Install the matching 64-bit Microsoft Access ODBC driver if necessary: {error}")
            })?;
        self.connection = Some(connection);
        Ok(())
    }
}

#[cfg(not(windows))]
impl QueryBackend for Backend {
    fn connect(&mut self) -> Result<(), String> {
        jetdb::PageReader::open_with_password(&self.path, self.password())
            .map_err(|error| error.to_string())?;
        Ok(())
    }
    fn execute(&mut self, sql: &str) -> QueryResult {
        match super::native::simple_read(sql) {
            Some((projection, table)) => {
                super::native::read(&self.path, self.password(), &table, &projection)
                    .unwrap_or_else(|error| QueryResult {
                        failed: true,
                        message: error,
                        ..Default::default()
                    })
            }
            None => QueryResult {
                failed: true,
                message: "This Access SQL requires the Microsoft Access ODBC driver on Windows."
                    .into(),
                ..Default::default()
            },
        }
    }
    fn close(&mut self) {}
}
