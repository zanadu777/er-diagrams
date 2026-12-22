use super::TriggerDefinition;
use crate::diagram::{Column, Table, TableIdentity};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Native table metadata imported from a database, stored with physical models.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TableDefinition {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mysql_default_context: Option<super::MySqlRoutine>,
    pub original_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_schema: Option<String>,
    pub original_columns: Vec<Column>,
    pub columns: BTreeMap<String, ColumnDefinition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    pub indexes: Vec<IndexDefinition>,
    pub checks: Vec<CheckDefinition>,
    pub foreign_keys: BTreeMap<String, ForeignKeyDefinition>,
    pub dependencies: Vec<String>,
    pub storage: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sql_security_definer: Option<bool>,
    pub unsupported: Vec<String>,
    pub fulltext: Option<FullTextDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub triggers: Vec<TriggerDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub partitions: Vec<PartitionDefinition>,
    /// Generated Access DDL for unchanged imported fields, indexes and keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access_ddl: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surrealdb_relation: Option<SurrealDbRelationDefinition>,
    /// Stored native DDL of tables that are reproduced verbatim (SQLite virtual tables).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition: Option<String>,
    /// Database system whose importer produced this metadata, when it is not shared with
    /// SQL Server/PostgreSQL ("sqlite"). Other systems ignore foreign metadata.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dialect: String,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SurrealDbRelationDefinition {
    pub in_tables: Vec<String>,
    pub out_tables: Vec<String>,
    pub enforced: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lightweight: bool,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PartitionDefinition {
    pub identity: TableIdentity,
    pub parent: Option<TableIdentity>,
    pub bound: String,
    pub key: Option<String>,
    #[serde(default)]
    pub statements: Vec<String>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FullTextDefinition {
    pub catalog: String,
    pub key: String,
    pub tracking: String,
    pub system_stoplist: bool,
    pub enabled: bool,
    pub columns: Vec<(String, Option<String>, i32, bool)>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ColumnDefinition {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias_base_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias_length: Option<u32>,
    pub identity: Option<String>,
    pub computed: Option<String>,
    pub persisted: bool,
    pub rowguid: bool,
    pub sparse: bool,
    pub collation: Option<String>,
    pub xml_collection: Option<String>,
    pub xml_document: bool,
    pub default: Option<(String, String)>,
    /// A primary-key column declared without NOT NULL (SQLite); scripts keep it undeclared.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub nullable_key: bool,
}

pub fn alias_column_metadata<'a>(
    table: &'a Table,
    column: &Column,
) -> Option<&'a ColumnDefinition> {
    let metadata = table.native.as_ref()?;
    let original = metadata.original_columns.iter().find(|saved| {
        saved.id == column.id
            && saved.data_type == column.data_type
            && saved.length == column.length
    })?;
    metadata
        .columns
        .get(&original.name)
        .filter(|definition| definition.alias_base_type.is_some())
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct IndexDefinition {
    pub name: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expression: Option<String>,
    pub primary: bool,
    pub constraint: bool,
    pub unique: bool,
    pub columns: Vec<(String, bool)>,
    pub included: Vec<String>,
    pub filter: Option<String>,
    pub options: String,
    pub storage: String,
    pub disabled: bool,
    pub xml_parent: Option<String>,
    /// Full native DDL text, when the database can supply it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition: Option<String>,
    /// The native DDL cannot be rebuilt from the structured fields.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub custom: bool,
    /// The database generated this name because none was declared; scripts omit it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unnamed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firebird_constraint_index: Option<FirebirdConstraintIndex>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct FirebirdConstraintIndex {
    pub name: String,
    pub descending: bool,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CheckDefinition {
    pub name: String,
    pub expression: String,
    pub disabled: bool,
    pub untrusted: bool,
    pub not_for_replication: bool,
    #[serde(default)]
    pub no_inherit: bool,
    /// The database generated this name because none was declared; scripts omit it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unnamed: bool,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ForeignKeyDefinition {
    pub name: String,
    pub delete_action: String,
    pub update_action: String,
    pub disabled: bool,
    pub untrusted: bool,
    pub not_for_replication: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub match_type: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub deferrable: String,
    /// Declared without target columns, referencing the parent's primary key (SQLite).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub default_target: bool,
    /// The database generated this name because none was declared; scripts omit it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unnamed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firebird_constraint_index: Option<FirebirdConstraintIndex>,
}

pub fn current_column<'a>(table: &'a Table, original: &str) -> Result<&'a Column, String> {
    let metadata = table
        .native
        .as_ref()
        .ok_or("Missing native table metadata.")?;
    let saved = metadata
        .original_columns
        .iter()
        .find(|column| column.name == original)
        .ok_or_else(|| format!("Missing imported column '{}.{original}'.", table.name))?;
    table
        .columns
        .iter()
        .find(|column| column.id == saved.id)
        .ok_or_else(|| {
            format!(
                "Imported constraint or index still references deleted column '{}.{original}'.",
                table.name
            )
        })
}
