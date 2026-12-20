use crate::dbms::turso::metadata_connection::{Connection, Row, Rows};

impl Connection for ::libsql::Connection {
    type Rows = ::libsql::Rows;

    async fn query(&self, sql: &str) -> Result<Self::Rows, String> {
        ::libsql::Connection::query(self, sql, ())
            .await
            .map_err(|error| error.to_string())
    }

    async fn execute(&self, sql: &str) -> Result<(), String> {
        ::libsql::Connection::execute(self, sql, ())
            .await
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

impl Rows for ::libsql::Rows {
    type Row = ::libsql::Row;

    async fn next(&mut self) -> Result<Option<Self::Row>, String> {
        ::libsql::Rows::next(self)
            .await
            .map_err(|error| error.to_string())
    }
}

impl Row for ::libsql::Row {
    fn value(&self, index: usize) -> Result<::turso::Value, String> {
        let index = i32::try_from(index).map_err(|_| "Metadata column index is too large.")?;
        let value = self.get_value(index).map_err(|error| error.to_string())?;
        Ok(match value {
            ::libsql::Value::Null => ::turso::Value::Null,
            ::libsql::Value::Integer(value) => ::turso::Value::Integer(value),
            ::libsql::Value::Real(value) => ::turso::Value::Real(value),
            ::libsql::Value::Text(value) => ::turso::Value::Text(value),
            ::libsql::Value::Blob(value) => ::turso::Value::Blob(value),
        })
    }
}
