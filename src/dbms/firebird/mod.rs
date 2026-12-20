//! Firebird database integration.
pub mod embedded;
pub mod import;
pub mod query;
pub mod script;

use crate::dbms::{
    Capabilities, DatabaseSystem, Dialect, IdentifierCaseFold, SchemaImporter, Scripter,
};
use crate::ddl::object_script::ObjectScript;
use crate::ddl::{
    TypeSyntax, Validated, identifier_quoting::IdentifierQuoting, parse_type, with_length,
};
use crate::diagram::{
    Column,
    models::{DatabaseSource, Dbms, Schema},
};
use crate::import::ImportPreview;
use crate::physical_generation::LogicalKind;
use crate::vault::Profile;

fn character_set_name(raw: &str) -> Result<String, String> {
    if let Some(quoted) = raw
        .strip_prefix('"')
        .and_then(|name| name.strip_suffix('"'))
    {
        let mut name = String::new();
        let mut chars = quoted.chars().peekable();
        while let Some(character) = chars.next() {
            if character == '"' {
                if chars.next_if_eq(&'"').is_none() {
                    return Err("Malformed quoted character set name.".into());
                }
            }
            name.push(character);
        }
        if name.is_empty() {
            return Err("Character set name is missing.".into());
        }
        return Ok(name);
    }
    let mut chars = raw.chars();
    if !chars
        .next()
        .is_some_and(|character| character.is_ascii_alphabetic() || character == '_')
        || !chars
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '$'))
    {
        return Err("Invalid character set name.".into());
    }
    Ok(raw.into())
}

pub struct Firebird;
impl Dialect for Firebird {
    fn dbms(&self) -> Dbms {
        Dbms::Firebird
    }
    fn reserved_words(&self) -> &'static str {
        "SELECT FROM WHERE TABLE ORDER GROUP BY USER INDEX PRIMARY KEY VALUE"
    }
    fn unquoted_identifier_case_fold(&self) -> Option<IdentifierCaseFold> {
        Some(IdentifierCaseFold::Upper)
    }
    fn type_declaration(&self, column: &Column) -> Result<String, String> {
        let raw = column.data_type.trim();
        let (base_type, character_set) = raw
            .rsplit_once(" CHARACTER SET ")
            .map_or((raw, None), |(base, charset)| (base, Some(charset)));
        let (base_type, dimensions) = if base_type.ends_with(']') {
            let (base, bounds) = base_type
                .rsplit_once('[')
                .ok_or("Malformed Firebird array bounds.")?;
            let bounds = bounds
                .strip_suffix(']')
                .ok_or("Malformed Firebird array bounds.")?;
            let dimensions = bounds.split(',').map(str::trim).collect::<Vec<_>>();
            if dimensions.is_empty() || dimensions.len() > 16 {
                return Err("Invalid Firebird array dimensions.".into());
            }
            for dimension in dimensions {
                let (lower, upper) = dimension
                    .split_once(':')
                    .ok_or("Invalid Firebird array bounds.")?;
                let lower = lower
                    .trim()
                    .parse::<i32>()
                    .map_err(|_| "Invalid Firebird array bounds.")?;
                let upper = upper
                    .trim()
                    .parse::<i32>()
                    .map_err(|_| "Invalid Firebird array bounds.")?;
                if lower > upper {
                    return Err("Invalid Firebird array bounds.".into());
                }
            }
            (base.trim_end(), Some(bounds))
        } else {
            (base_type, None)
        };
        let (base_type, segment_length) = base_type
            .split_once(" SEGMENT SIZE ")
            .map_or((base_type, None), |(base, length)| (base, Some(length)));
        if let Some(length) = segment_length {
            if column.length.is_some()
                || !base_type.eq_ignore_ascii_case("BLOB SUB_TYPE TEXT")
                || length.is_empty()
                || !length.bytes().all(|byte| byte.is_ascii_digit())
                || length
                    .parse::<u16>()
                    .ok()
                    .filter(|length| *length > 0)
                    .is_none()
            {
                return Err("Invalid Firebird BLOB segment size.".into());
            }
        }
        let base_column = Column {
            data_type: base_type.into(),
            ..column.clone()
        };
        let parsed = parse_type(
            &base_column,
            TypeSyntax {
                quoted_names: true,
                ..Default::default()
            },
            self,
        )?;
        let mut declaration = with_length(parsed.raw, column.length);
        if let Some(dimensions) = dimensions {
            declaration.push('[');
            declaration.push_str(dimensions);
            declaration.push(']');
        }
        if let Some(segment_length) = segment_length {
            declaration.push_str(" SEGMENT SIZE ");
            declaration.push_str(segment_length);
        }
        if let Some(character_set) = character_set {
            let character_set = character_set.trim();
            if character_set.is_empty() {
                return Err("Character set name is missing.".into());
            }
            declaration.push_str(" CHARACTER SET ");
            declaration.push_str(&self.quote_identifier(&character_set_name(character_set)?));
        }
        Ok(declaration)
    }
    fn native_type(
        &self,
        kind: LogicalKind,
        decimal: Option<(u8, u8)>,
        length: Option<u32>,
    ) -> String {
        match kind {
            LogicalKind::Text => length
                .map(|n| format!("VARCHAR({n})"))
                .unwrap_or_else(|| "BLOB SUB_TYPE TEXT".into()),
            LogicalKind::Date => "DATE".into(),
            LogicalKind::Time => "TIME".into(),
            LogicalKind::DateTime => "TIMESTAMP".into(),
            LogicalKind::Uuid => "CHAR(36)".into(),
            LogicalKind::Integer => "BIGINT".into(),
            LogicalKind::Boolean => "BOOLEAN".into(),
            LogicalKind::Decimal => decimal
                .map(|(p, s)| format!("DECIMAL({p},{s})"))
                .unwrap_or_else(|| "DECIMAL(18,2)".into()),
            LogicalKind::Real => "DOUBLE PRECISION".into(),
            LogicalKind::Binary => "BLOB SUB_TYPE BINARY".into(),
        }
    }
    fn sql_parser(&self) -> &'static dyn sqlparser::dialect::Dialect {
        &sqlparser::dialect::GenericDialect {}
    }
    fn check_syntax(&self, _: &str) -> Vec<crate::dbms::syntax::Diagnostic> {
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
            "Firebird executes one statement at a time, including DML RETURNING. BEGIN, COMMIT and ROLLBACK can span executions; transaction options and savepoints are not supported.",
        )
    }
}
impl Scripter for Firebird {
    fn create_script(
        &self,
        model: &Validated<'_>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script::generate(model, quoting, None)
    }

    fn script_tables(
        &self,
        schema: &Schema,
        selected: Option<u64>,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script::generate_schema(schema, quoting, selected)
    }

    fn script_object(
        &self,
        schema: &Schema,
        object: &ObjectScript,
        quoting: IdentifierQuoting,
    ) -> Result<String, String> {
        script::generate_object(schema, object, quoting)
    }
}
impl SchemaImporter for Firebird {
    fn import(
        &self,
        source: &DatabaseSource,
        profile: Option<&Profile>,
    ) -> Result<ImportPreview, String> {
        import::read(source, profile)
    }
}
impl DatabaseSystem for Firebird {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            server: true,
            file_extensions: &["fdb"],
            detailed_metadata: true,
            sequences: true,
            routines: true,
            query_tabs: true,
            ..Default::default()
        }
    }
    fn file_source(&self, path: std::path::PathBuf) -> Option<DatabaseSource> {
        Some(DatabaseSource::FirebirdFile { path })
    }
    fn list_databases(&self, profile: &Profile) -> Result<Vec<String>, String> {
        let _connection = query::connect(profile)?;
        let mut databases = profile.databases.clone();
        if !databases.contains(&profile.database) {
            databases.push(profile.database.clone());
        }
        Ok(databases)
    }
    fn query_backend(
        &self,
        source: &DatabaseSource,
        profile: Option<Profile>,
    ) -> Option<Box<dyn crate::dbms::query::QueryBackend>> {
        match source {
            DatabaseSource::Firebird { .. } => Some(Box::new(query::Backend::new(
                source.clone(),
                Some(profile?),
            ))),
            DatabaseSource::FirebirdFile { .. } => {
                Some(Box::new(query::Backend::new(source.clone(), None)))
            }
            _ => None,
        }
    }
}
