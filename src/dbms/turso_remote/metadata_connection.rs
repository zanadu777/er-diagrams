use crate::dbms::turso::metadata_connection::{Connection, Row, Rows};
use crate::dbms::turso::remote_protocol::CursorEvent;
use crate::dbms::turso::remote_transport;
use std::cell::RefCell;

pub struct MetadataConnection(pub RefCell<remote_transport::Connection>);
pub struct MetadataRows(std::vec::IntoIter<MetadataRow>);
pub struct MetadataRow(Vec<::turso::Value>);

impl Connection for MetadataConnection {
    type Rows = MetadataRows;

    async fn query(&self, sql: &str) -> Result<Self::Rows, String> {
        let mut rows = Vec::new();
        let mut bytes = 0usize;
        self.0
            .borrow_mut()
            .query(sql, |event| {
                if let CursorEvent::Row(values) = event {
                    let size = values
                        .iter()
                        .map(|value| {
                            match value {
                                ::turso::Value::Text(text) => text.len(),
                                ::turso::Value::Blob(blob) => blob.len(),
                                _ => 0,
                            }
                            .saturating_add(std::mem::size_of::<::turso::Value>())
                        })
                        .sum::<usize>();
                    bytes = bytes.saturating_add(size);
                    if rows.len() >= 10_000 || bytes > crate::dbms::query::MAX_RESULT_BYTES {
                        return Err("Turso metadata exceeds the import size limit.".into());
                    }
                    rows.push(MetadataRow(values));
                }
                Ok(())
            })
            .await?;
        Ok(MetadataRows(rows.into_iter()))
    }

    async fn execute(&self, sql: &str) -> Result<(), String> {
        self.0.borrow_mut().query(sql, |_| Ok(())).await
    }
}

impl Rows for MetadataRows {
    type Row = MetadataRow;
    async fn next(&mut self) -> Result<Option<Self::Row>, String> {
        Ok(self.0.next())
    }
}

impl Row for MetadataRow {
    fn value(&self, index: usize) -> Result<::turso::Value, String> {
        self.0
            .get(index)
            .cloned()
            .ok_or_else(|| "Missing Turso metadata column.".into())
    }
}
