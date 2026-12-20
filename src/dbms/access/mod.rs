//! Microsoft Access file databases.
pub mod import;
pub mod native;
pub mod query;

use crate::dbms::{Capabilities, DatabaseSystem, Dialect, SchemaImporter, Scripter};
use crate::ddl::{Validated, identifier_quoting::IdentifierQuoting};
use crate::diagram::{
    Column,
    models::{DatabaseSource, Dbms, Schema},
};
use crate::import::ImportPreview;
use crate::physical_generation::LogicalKind;
use crate::vault::Profile;
use std::path::PathBuf;

pub struct Access;

impl Dialect for Access {
    fn dbms(&self) -> Dbms {
        Dbms::Access
    }
    fn quote_identifier(&self, name: &str) -> String {
        format!("[{}]", name.replace(']', "]]"))
    }
    fn identifier_quotes(&self) -> &'static [u8] {
        b"["
    }
    fn reserved_words(&self) -> &'static str {
        "SELECT FROM WHERE TABLE ORDER GROUP BY DATE VALUE USER NAME INDEX KEY PRIMARY"
    }
    fn type_declaration(&self, column: &Column) -> Result<String, String> {
        let declaration = column.data_type.trim();
        if declaration.is_empty() || declaration.contains('\0') {
            return Err("Invalid Access column type.".into());
        }
        Ok(match column.length {
            Some(length) => format!("{declaration}({length})"),
            None => declaration.to_owned(),
        })
    }
    fn native_type(
        &self,
        kind: LogicalKind,
        decimal: Option<(u8, u8)>,
        length: Option<u32>,
    ) -> String {
        match kind {
            LogicalKind::Text => length
                .map(|n| format!("TEXT({n})"))
                .unwrap_or_else(|| "MEMO".into()),
            LogicalKind::Date | LogicalKind::Time | LogicalKind::DateTime => "DATETIME".into(),
            LogicalKind::Uuid => "UNIQUEIDENTIFIER".into(),
            LogicalKind::Integer => "LONG".into(),
            LogicalKind::Boolean => "YESNO".into(),
            LogicalKind::Decimal => decimal
                .map(|(p, s)| format!("DECIMAL({p},{s})"))
                .unwrap_or_else(|| "CURRENCY".into()),
            LogicalKind::Real => "DOUBLE".into(),
            LogicalKind::Binary => "OLEOBJECT".into(),
        }
    }
    fn sql_parser(&self) -> &'static dyn sqlparser::dialect::Dialect {
        &sqlparser::dialect::GenericDialect {}
    }
    fn check_syntax(&self, _sql: &str) -> Vec<crate::dbms::syntax::Diagnostic> {
        Vec::new()
    }
    fn highlight_functions(&self) -> &'static [&'static str] {
        &[]
    }
    fn highlight_keywords(&self) -> &'static [&'static str] {
        &[]
    }
    fn query_tab_note(&self) -> Option<&'static str> {
        Some(
            "SELECT * FROM [table] and SELECT COUNT(*) FROM [table] use the Rust reader until a Microsoft driver connection is opened. Other SQL requires Microsoft's Access ODBC driver on Windows; execute one statement at a time.",
        )
    }
}

impl Scripter for Access {
    fn create_script(
        &self,
        _model: &Validated<'_>,
        _quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        Err("Access schema scripting is not yet supported.".into())
    }
    fn script_tables(
        &self,
        _schema: &Schema,
        _selected: Option<u64>,
        _quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        Err("Access table scripting is not yet supported.".into())
    }
}

impl SchemaImporter for Access {
    fn import(
        &self,
        source: &DatabaseSource,
        _profile: Option<&Profile>,
    ) -> Result<ImportPreview, String> {
        match source {
            DatabaseSource::Access { path } => import::infer_file(path),
            _ => Err("The source is not an Access database.".into()),
        }
    }
}

impl DatabaseSystem for Access {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            file_extensions: &["mdb", "accdb"],
            query_tabs: true,
            ..Default::default()
        }
    }
    fn file_source(&self, path: PathBuf) -> Option<DatabaseSource> {
        Some(DatabaseSource::Access { path })
    }
    fn query_backend(
        &self,
        source: &DatabaseSource,
        _profile: Option<Profile>,
    ) -> Option<Box<dyn crate::dbms::query::QueryBackend>> {
        match source {
            DatabaseSource::Access { path } => Some(Box::new(query::Backend::new(path.clone()))),
            _ => None,
        }
    }
}
