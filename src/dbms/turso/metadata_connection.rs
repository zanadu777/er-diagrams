use std::future::Future;

pub(crate) trait Connection {
    type Rows: Rows;

    fn query(&self, sql: &str) -> impl Future<Output = Result<Self::Rows, String>>;
    fn execute(&self, sql: &str) -> impl Future<Output = Result<(), String>>;
}

pub(crate) trait Rows {
    type Row: Row;

    fn next(&mut self) -> impl Future<Output = Result<Option<Self::Row>, String>>;
}

pub(crate) trait Row {
    fn value(&self, index: usize) -> Result<::turso::Value, String>;

    fn get<T: MetadataValue>(&self, index: usize) -> Result<T, String> {
        T::from_value(self.value(index)?)
    }
}

pub(crate) trait MetadataValue: Sized {
    fn from_value(value: ::turso::Value) -> Result<Self, String>;
}

impl MetadataValue for i64 {
    fn from_value(value: ::turso::Value) -> Result<Self, String> {
        match value {
            ::turso::Value::Integer(value) => Ok(value),
            _ => Err("Expected an integer in database metadata.".into()),
        }
    }
}

impl MetadataValue for String {
    fn from_value(value: ::turso::Value) -> Result<Self, String> {
        match value {
            ::turso::Value::Text(value) => Ok(value),
            _ => Err("Expected text in database metadata.".into()),
        }
    }
}

impl MetadataValue for Option<String> {
    fn from_value(value: ::turso::Value) -> Result<Self, String> {
        match value {
            ::turso::Value::Null => Ok(None),
            ::turso::Value::Text(value) => Ok(Some(value)),
            _ => Err("Expected text or NULL in database metadata.".into()),
        }
    }
}

impl Connection for ::turso::Connection {
    type Rows = ::turso::Rows;

    async fn query(&self, sql: &str) -> Result<Self::Rows, String> {
        ::turso::Connection::query(self, sql, ())
            .await
            .map_err(|error| error.to_string())
    }

    async fn execute(&self, sql: &str) -> Result<(), String> {
        ::turso::Connection::execute(self, sql, ())
            .await
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

impl Rows for ::turso::Rows {
    type Row = ::turso::Row;

    async fn next(&mut self) -> Result<Option<Self::Row>, String> {
        ::turso::Rows::next(self)
            .await
            .map_err(|error| error.to_string())
    }
}

impl Row for ::turso::Row {
    fn value(&self, index: usize) -> Result<::turso::Value, String> {
        self.get_value(index).map_err(|error| error.to_string())
    }
}
