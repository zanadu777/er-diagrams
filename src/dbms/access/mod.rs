//! Microsoft Access file databases.
pub mod import;
pub mod native;
mod native_types;
pub mod query;
pub mod script;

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
    fn native_type_choices(&self) -> &'static [crate::dbms::NativeTypeChoice] {
        native_types::CHOICES
    }
    fn imported_logical_type(&self, native: &str) -> Option<String> {
        let upper = native.split('(').next().unwrap_or(native).trim().to_ascii_uppercase();
        let logical = match upper.as_str() {
            "YESNO" => "BOOLEAN", "BYTE" | "SHORT" | "LONG" | "BIGINT" => "INTEGER",
            "SINGLE" | "DOUBLE" => "REAL", "CURRENCY" | "DECIMAL" => "DECIMAL",
            "DATETIME" | "DATETIMEEXTENDED" => "DATETIME",
            "TEXT" | "MEMO" => "TEXT", "BINARY" | "OLEOBJECT" => "BINARY",
            "UNIQUEIDENTIFIER" => "UUID",
            _ => return None,
        };
        Some(logical.into())
    }
    fn mapped_length_limit(&self, kind: LogicalKind, base: &str) -> Option<u32> {
        (kind == LogicalKind::Text && base == "TEXT").then_some(255)
    }
    fn supports_mapped_decimal(&self, base: &str) -> bool {
        matches!(base, "DECIMAL" | "NUMERIC")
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
    fn database_creation_fields(&self) -> &'static [crate::dbms::DatabaseCreationField] {
        &[crate::dbms::DatabaseCreationField { key: "collation", label: "Collating order" }]
    }

    fn database_creation_choices(&self, key: &str) -> &'static [&'static str] {
        if key == "collation" {
            &[
                "dbLangGeneral", "dbLangArabic", "dbLangChineseSimplified", "dbLangChineseTraditional",
                "dbLangCyrillic", "dbLangCzech", "dbLangDutch", "dbLangGreek", "dbLangHebrew",
                "dbLangHungarian", "dbLangIcelandic", "dbLangJapanese", "dbLangKorean",
                "dbLangNorwDan", "dbLangPolish", "dbLangSlovenian", "dbLangSpanish",
                "dbLangSwedFin", "dbLangThai", "dbLangTurkish",
            ]
        } else {
            &[]
        }
    }

    fn database_creation_status_selector(&self, key: &str) -> Option<crate::dbms::DatabaseCreationStatusSelector> {
        (key == "collation").then(|| crate::dbms::DatabaseCreationStatusSelector {
            key: "collation", choices: self.database_creation_choices(key),
            custom_label: None, default_label: "Choose at creation",
            note: "Imported sort IDs include their format version. DAO choices depend on the installed Access engine.",
            custom_multiline: false, custom_summary: None,
        })
    }

    fn database_creation_note(&self) -> Option<&'static str> {
        Some("Access database collating order is selected when the file is created. DAO constants require a compatible Microsoft Access database engine; availability depends on its version.")
    }

    fn database_creation_status_extras(&self) -> &'static [(&'static str, &'static str)] {
        &[("Encoding", "Determined by file format")]
    }

    fn validate_database_creation_options(&self, options: &crate::dbms::DatabaseCreationOptions) -> Result<(), String> {
        for (key, value) in options {
            if key != "collation" || !self.database_creation_choices(key).contains(&value.as_str()) {
                return Err("Access collating order must be a supported DAO locale constant.".into());
            }
        }
        Ok(())
    }

    fn database_creation_script(
        &self, name: &str, options: &crate::dbms::DatabaseCreationOptions, schema: &Schema, objects: &str,
    ) -> Result<Option<String>, String> {
        self.validate_database_creation_options(options)?;
        crate::dbms::creation_name(name, "Access")?;
        crate::dbms::validate_modeled_creation(schema, "Access")?;
        if schema.tables.iter().any(|table| table.schema_name.as_deref().is_some_and(|name| !name.is_empty())) {
            return Err("Full Access database creation cannot script schema-qualified tables.".into());
        }
        let creation = options.get("collation").map(|collation| format!(
            "-- For a new .accdb file, in Access VBA with a DAO reference, replace the path and run:\n\
             -- Dim db As DAO.Database\n\
             -- Set db = DBEngine.Workspaces(0).CreateDatabase(\"<new absolute path>\", {collation}, dbVersion120)\n\
             -- db.Close\n\
             -- Do not overwrite an existing file.\n"
        )).unwrap_or_else(|| "-- Create a new Access database using Microsoft Access or DAO; select its collating order during creation.\n".into());
        let commented = crate::dbms::comment_creation_statements(objects);
        Ok(Some(format!(
            "-- Suggested database name: {name} (choose an appropriate Access filename).\n\
             {creation}\
             -- Connect to the new database using the Microsoft Access ODBC driver.\n\
             -- Remove the '-- ' prefix below and execute each statement separately.\n{commented}"
        )))
    }

    fn script_stored_view(
        &self,
        view: &crate::diagram::models::DatabaseView,
        _quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        Err(format!(
            "Access saved query '{}' is not a CREATE VIEW statement. Open its definition to review or execute the reconstructed SELECT.",
            view.qualified_name()
        ))
    }

    fn create_script(
        &self,
        model: &Validated<'_>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        if !model.schema.views.is_empty() {
            return Err(
                "Access creation scripts do not include saved queries; use Script tables to script tables and relationships."
                    .into(),
            );
        }
        script::tables(model.schema, None, quoting)
    }
    fn script_tables(
        &self,
        schema: &Schema,
        selected: Option<u64>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script::tables(schema, selected, quoting)
    }
}

impl SchemaImporter for Access {
    fn import(
        &self,
        source: &DatabaseSource,
        profile: Option<&Profile>,
    ) -> Result<ImportPreview, String> {
        match source {
            DatabaseSource::Access { path } => {
                import::infer_file(path, profile.map(|profile| profile.password.as_str()))
            }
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
        profile: Option<Profile>,
    ) -> Option<Box<dyn crate::dbms::query::QueryBackend>> {
        match source {
            DatabaseSource::Access { path } => {
                Some(Box::new(query::Backend::new(path.clone(), profile)))
            }
            _ => None,
        }
    }
}
