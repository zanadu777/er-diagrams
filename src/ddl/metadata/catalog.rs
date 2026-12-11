use serde::{Deserialize, Serialize};

/// Database-scoped SQL Server objects that are scripted independently of tables.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum CatalogKind {
    Schema,
    DataType,
    TableType,
    XmlSchemaCollection,
    DatabaseTrigger,
    PartitionFunction,
    PartitionScheme,
    EnumType,
    Domain,
    CompositeType,
    Extension,
}

impl CatalogKind {
    pub const ALL: [Self; 11] = [Self::Schema, Self::DataType, Self::TableType, Self::XmlSchemaCollection,
        Self::DatabaseTrigger, Self::PartitionFunction, Self::PartitionScheme,
        Self::EnumType, Self::Domain, Self::CompositeType, Self::Extension];

    pub fn folder(self) -> &'static str {
        match self {
            Self::Schema => "Schemas",
            Self::DataType => "User-defined data types",
            Self::TableType => "User-defined table types",
            Self::XmlSchemaCollection => "XML schema collections",
            Self::DatabaseTrigger => "Database triggers",
            Self::PartitionFunction => "Partition functions",
            Self::PartitionScheme => "Partition schemes",
            Self::EnumType => "Enum types",
            Self::Domain => "Domains",
            Self::CompositeType => "Composite types",
            Self::Extension => "Extensions",
        }
    }

    pub fn singular(self) -> &'static str {
        match self {
            Self::Schema => "schema",
            Self::DataType => "user-defined data type",
            Self::TableType => "user-defined table type",
            Self::XmlSchemaCollection => "XML schema collection",
            Self::DatabaseTrigger => "database trigger",
            Self::PartitionFunction => "partition function",
            Self::PartitionScheme => "partition scheme",
            Self::EnumType => "enum type",
            Self::Domain => "domain",
            Self::CompositeType => "composite type",
            Self::Extension => "extension",
        }
    }

    /// PostgreSQL catalog kinds; the rest are SQL Server kinds, except `Schema`, which both share.
    pub fn postgres_only(self) -> bool {
        matches!(self, Self::EnumType | Self::Domain | Self::CompositeType | Self::Extension)
    }

    pub fn header(self) -> &'static str {
        match self {
            Self::Schema => "-- Schemas only; existing schemas are preserved. Owners and permissions are security objects and are not scripted.",
            Self::DataType => "-- User-defined data types; existing schemas are preserved. Permissions are not scripted.",
            Self::TableType => "-- User-defined table types; referenced alias types must already exist. Existing schemas are preserved.\n-- Constraint names in table types are system-generated and are not reproduced.",
            Self::XmlSchemaCollection => "-- XML schema collections, reproduced from XML_SCHEMA_NAMESPACE. Existing schemas are preserved.",
            Self::DatabaseTrigger => "-- Database-level DDL triggers; objects referenced by trigger bodies must already exist.\n-- Trigger bodies are preserved inside dynamic SQL and are not checked by the local syntax checker.",
            Self::PartitionFunction => "-- Partition functions; boundary values are reproduced from imported metadata.",
            Self::PartitionScheme => "-- Partition schemes; the partition function and filegroups must already exist.",
            Self::EnumType => "-- Enum types; their schemas must already exist. Owners and permissions are not scripted.",
            Self::Domain => "-- Domains; their schemas, base types and objects referenced by CHECK constraints must already exist.",
            Self::CompositeType => "-- Composite types; their schemas and attribute types must already exist.",
            Self::Extension => "-- Extensions; the extension packages must be installed on the server. Existing extensions are preserved.",
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct EnumTypeDefinition {
    pub schema: String,
    pub name: String,
    pub labels: Vec<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct DomainDefinition {
    pub schema: String,
    pub name: String,
    pub base_type: String,
    pub not_null: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collation: Option<String>,
    /// Constraint name and `CHECK (...)` definition.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<(String, String)>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct CompositeTypeDefinition {
    pub schema: String,
    pub name: String,
    /// Attribute name and declared type.
    pub attributes: Vec<(String, String)>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtensionDefinition {
    pub name: String,
    pub schema: String,
    pub version: String,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DatabaseCatalog {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub schemas: Vec<SchemaDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data_types: Vec<DataTypeDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub table_types: Vec<TableTypeDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub xml_schema_collections: Vec<XmlSchemaCollection>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub database_triggers: Vec<DatabaseTrigger>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub partition_functions: Vec<PartitionFunction>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub partition_schemes: Vec<PartitionScheme>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub enum_types: Vec<EnumTypeDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub domains: Vec<DomainDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub composite_types: Vec<CompositeTypeDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extensions: Vec<ExtensionDefinition>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct SchemaDefinition {
    pub name: String,
    #[serde(default)]
    pub owner: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct DataTypeDefinition {
    pub schema: String,
    pub name: String,
    pub base_type: String,
    pub nullable: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsupported: Vec<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct TableTypeColumn {
    pub name: String,
    /// System type declaration, or the type name when `type_schema` is set.
    #[serde(default)]
    pub data_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_schema: Option<String>,
    pub nullable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computed: Option<String>,
    #[serde(default)]
    pub persisted: bool,
    #[serde(default)]
    pub rowguid: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct TableTypeIndexColumn {
    pub name: String,
    pub descending: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct TableTypeIndex {
    pub name: String,
    pub primary: bool,
    pub unique_constraint: bool,
    pub clustered: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash_buckets: Option<String>,
    pub columns: Vec<TableTypeIndexColumn>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct TableTypeDefinition {
    pub schema: String,
    pub name: String,
    pub columns: Vec<TableTypeColumn>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub indexes: Vec<TableTypeIndex>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<String>,
    #[serde(default)]
    pub memory_optimized: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsupported: Vec<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct XmlSchemaCollection {
    pub schema: String,
    pub name: String,
    pub content: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct DatabaseTrigger {
    pub name: String,
    pub sql: Option<String>,
    pub ansi: bool,
    pub quoted: bool,
    pub disabled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsupported: Vec<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PartitionValue {
    pub base_type: String,
    pub value: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PartitionFunction {
    pub name: String,
    pub parameter_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameter_type_schema: Option<String>,
    pub range_right: bool,
    /// Boundary values in boundary order; `None` is a NULL boundary.
    pub values: Vec<Option<PartitionValue>>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PartitionScheme {
    pub name: String,
    pub function: String,
    pub filegroups: Vec<String>,
}

pub fn qualified(schema: &str, name: &str) -> String {
    format!("{schema}.{name}")
}

impl DatabaseCatalog {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn names(&self, kind: CatalogKind) -> Vec<String> {
        let mut names: Vec<String> = match kind {
            CatalogKind::Schema => self.schemas.iter().map(|item| item.name.clone()).collect(),
            CatalogKind::DataType => self.data_types.iter().map(|item| qualified(&item.schema, &item.name)).collect(),
            CatalogKind::TableType => self.table_types.iter().map(|item| qualified(&item.schema, &item.name)).collect(),
            CatalogKind::XmlSchemaCollection => self.xml_schema_collections.iter().map(|item| qualified(&item.schema, &item.name)).collect(),
            CatalogKind::DatabaseTrigger => self.database_triggers.iter().map(|item| item.name.clone()).collect(),
            CatalogKind::PartitionFunction => self.partition_functions.iter().map(|item| item.name.clone()).collect(),
            CatalogKind::PartitionScheme => self.partition_schemes.iter().map(|item| item.name.clone()).collect(),
            CatalogKind::EnumType => self.enum_types.iter().map(|item| qualified(&item.schema, &item.name)).collect(),
            CatalogKind::Domain => self.domains.iter().map(|item| qualified(&item.schema, &item.name)).collect(),
            CatalogKind::CompositeType => self.composite_types.iter().map(|item| qualified(&item.schema, &item.name)).collect(),
            CatalogKind::Extension => self.extensions.iter().map(|item| item.name.clone()).collect(),
        };
        names.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
        names
    }
}

pub fn select<'a, T>(items: &'a [T], key: impl Fn(&T) -> String, name: Option<&str>) -> Vec<&'a T> {
    let mut items = items.iter().filter(|item| name.is_none_or(|name| key(item) == name)).collect::<Vec<_>>();
    items.sort_by_cached_key(|item| key(item));
    items
}

/// Joins catalog statements under the kind's header, reporting missing objects.
pub fn finish_catalog(kind: CatalogKind, name: Option<&str>, statements: Vec<Result<String, String>>) -> Result<String, String> {
    if statements.is_empty() {
        return Err(if name.is_some() { format!("The {} no longer exists.", kind.singular()) } else {
            format!("No imported {} are available. Refresh the database or model to load their metadata.", kind.folder().to_lowercase())
        });
    }
    let statements = statements.into_iter().collect::<Result<Vec<_>, _>>()?;
    Ok(format!("{}\n{}", kind.header(), statements.join("\n\n")))
}
