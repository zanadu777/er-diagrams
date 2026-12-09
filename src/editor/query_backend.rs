use super::query_session::QueryResult;

/// A database-query backend owned by a worker thread.
/// Successful results must report transaction state, or leave it unknown.
/// Closing must release the connection and any open transaction.
pub trait QueryBackend: Send {
    fn connect(&mut self) -> Result<(), String>;
    fn execute(&mut self, sql: &str) -> QueryResult;
    fn close(&mut self);
}
