use serde::{Deserialize, Serialize};

/// Database-scoped objects that are scripted independently of tables.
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
    Package,
    Exception,
    BlobFilter,
    Collation,
    Role,
    RoleGrant,
    DatabaseGrant,
    RelationGrant,
    ObjectGrant,
}

impl CatalogKind {
    pub const ALL: [Self; 20] = [
        Self::Schema,
        Self::DataType,
        Self::TableType,
        Self::XmlSchemaCollection,
        Self::DatabaseTrigger,
        Self::PartitionFunction,
        Self::PartitionScheme,
        Self::EnumType,
        Self::Domain,
        Self::CompositeType,
        Self::Extension,
        Self::Package,
        Self::Exception,
        Self::BlobFilter,
        Self::Collation,
        Self::Role,
        Self::RoleGrant,
        Self::DatabaseGrant,
        Self::RelationGrant,
        Self::ObjectGrant,
    ];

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
            Self::Package => "Packages",
            Self::Exception => "Exceptions",
            Self::BlobFilter => "BLOB filters",
            Self::Collation => "Collations",
            Self::Role => "Roles",
            Self::RoleGrant => "Role memberships",
            Self::DatabaseGrant => "Database privileges",
            Self::RelationGrant => "Table and view privileges",
            Self::ObjectGrant => "Routine and object privileges",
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
            Self::Package => "package",
            Self::Exception => "exception",
            Self::BlobFilter => "BLOB filter",
            Self::Collation => "collation",
            Self::Role => "role",
            Self::RoleGrant => "role membership",
            Self::DatabaseGrant => "database privilege",
            Self::RelationGrant => "table or view privilege",
            Self::ObjectGrant => "routine or object privilege",
        }
    }

    /// PostgreSQL catalog kinds; the rest are SQL Server kinds, except `Schema`, which both share.
    pub fn postgres_only(self) -> bool {
        matches!(
            self,
            Self::EnumType | Self::Domain | Self::CompositeType | Self::Extension
        )
    }

    pub fn header(self) -> &'static str {
        match self {
            Self::Schema => {
                "-- Schemas only; existing schemas are preserved. Owners and permissions are security objects and are not scripted."
            }
            Self::DataType => {
                "-- User-defined data types; existing schemas are preserved. Permissions are not scripted."
            }
            Self::TableType => {
                "-- User-defined table types; referenced alias types must already exist. Existing schemas are preserved.\n-- Constraint names in table types are system-generated and are not reproduced."
            }
            Self::XmlSchemaCollection => {
                "-- XML schema collections, reproduced from XML_SCHEMA_NAMESPACE. Existing schemas are preserved."
            }
            Self::DatabaseTrigger => {
                "-- Database-level DDL triggers; objects referenced by trigger bodies must already exist.\n-- Trigger bodies are preserved inside dynamic SQL and are not checked by the local syntax checker."
            }
            Self::PartitionFunction => {
                "-- Partition functions; boundary values are reproduced from imported metadata."
            }
            Self::PartitionScheme => {
                "-- Partition schemes; the partition function and filegroups must already exist."
            }
            Self::EnumType => {
                "-- Enum types; their schemas must already exist. Owners and permissions are not scripted."
            }
            Self::Domain => {
                "-- Domains; their schemas, base types and objects referenced by CHECK constraints must already exist."
            }
            Self::CompositeType => {
                "-- Composite types; their schemas and attribute types must already exist."
            }
            Self::Extension => {
                "-- Extensions; the extension packages must be installed on the server. Existing extensions are preserved."
            }
            Self::Package => {
                "-- Packages; referenced objects must exist before their headers and bodies are created."
            }
            Self::Exception => {
                "-- Exceptions; create these before routines and triggers that use them."
            }
            Self::BlobFilter => {
                "-- BLOB filter declarations; the external libraries must be installed separately."
            }
            Self::Collation => {
                "-- Collations; their external definitions must be installed on the target server."
            }
            Self::Role => {
                "-- Roles and their system privileges; ownership and object grants are not scripted."
            }
            Self::RoleGrant => {
                "-- Role memberships; roles and grantees must exist and grantor privileges must be available."
            }
            Self::DatabaseGrant => {
                "-- Database-scoped privileges; the target database and recipient accounts must already exist."
            }
            Self::RelationGrant => {
                "-- Table and view privileges; objects must exist and grantor privileges must be available."
            }
            Self::ObjectGrant => {
                "-- Routine and object privileges; objects must exist and grantor privileges must be available."
            }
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsupported: Vec<String>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surrealdb_compatibility: Option<u8>,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub packages: Vec<PackageDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exceptions: Vec<ExceptionDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blob_filters: Vec<BlobFilterDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collations: Vec<CollationDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<RoleDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub role_grants: Vec<RoleGrantDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub database_grants: Vec<DatabaseGrantDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relation_grants: Vec<RelationGrantDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub object_grants: Vec<ObjectGrantDefinition>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct DatabaseGrantDefinition {
    pub database: String,
    pub grantee: String,
    pub privilege: String,
    pub grant_option: Option<i32>,
}

impl DatabaseGrantDefinition {
    pub fn display_name(&self) -> String {
        format!(
            "{:?} {:?} -> {:?} (grant option: {:?})",
            self.database, self.privilege, self.grantee, self.grant_option
        )
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjectGrantDefinition {
    pub object: String,
    pub object_type: i32,
    pub grantee: String,
    pub grantor: String,
    pub privilege: String,
    pub field: Option<String>,
    pub grantee_type: Option<i32>,
    pub grant_option: Option<i32>,
}

impl ObjectGrantDefinition {
    pub fn display_name(&self) -> String {
        format!(
            "{:?} {:?} {:?} {:?} -> {:?} {:?} (by {:?})",
            self.object_type,
            self.object,
            self.privilege,
            self.field,
            self.grantee_type,
            self.grantee,
            self.grantor
        )
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct RelationGrantDefinition {
    pub relation: String,
    pub grantee: String,
    pub grantor: String,
    pub privilege: String,
    pub field: Option<String>,
    pub grantee_type: Option<i32>,
    pub grant_option: Option<i32>,
}

impl RelationGrantDefinition {
    pub fn display_name(&self) -> String {
        format!(
            "{:?} {:?} {:?} -> {:?} {:?} (by {:?})",
            self.relation,
            self.privilege,
            self.field,
            self.grantee_type,
            self.grantee,
            self.grantor
        )
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct RoleGrantDefinition {
    pub role: String,
    pub grantee: String,
    pub grantor: String,
    pub grantee_type: Option<i32>,
    pub grant_option: Option<i32>,
    pub field: Option<String>,
    pub object_type: Option<i32>,
}

impl RoleGrantDefinition {
    pub fn display_name(&self) -> String {
        format!(
            "{:?} -> {:?} {:?} (by {:?})",
            self.role, self.grantee_type, self.grantee, self.grantor
        )
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct RoleDefinition {
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub system_privileges: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsupported: Vec<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct CollationDefinition {
    pub name: String,
    pub character_set: Option<String>,
    pub external_name: Option<String>,
    pub attributes: Option<i32>,
    pub specific_attributes: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct BlobFilterDefinition {
    pub name: String,
    pub input_subtype: Option<i32>,
    pub output_subtype: Option<i32>,
    pub module: Option<String>,
    pub entrypoint: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ExceptionDefinition {
    pub name: String,
    pub message: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PackageDefinition {
    pub name: String,
    pub header: Option<String>,
    pub body: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsupported: Vec<String>,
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
    if schema.is_empty() {
        name.to_owned()
    } else {
        format!("{schema}.{name}")
    }
}

impl DatabaseCatalog {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn names(&self, kind: CatalogKind) -> Vec<String> {
        let mut names: Vec<String> = match kind {
            CatalogKind::Schema => self.schemas.iter().map(|item| item.name.clone()).collect(),
            CatalogKind::DataType => self
                .data_types
                .iter()
                .map(|item| qualified(&item.schema, &item.name))
                .collect(),
            CatalogKind::TableType => self
                .table_types
                .iter()
                .map(|item| qualified(&item.schema, &item.name))
                .collect(),
            CatalogKind::XmlSchemaCollection => self
                .xml_schema_collections
                .iter()
                .map(|item| qualified(&item.schema, &item.name))
                .collect(),
            CatalogKind::DatabaseTrigger => self
                .database_triggers
                .iter()
                .map(|item| item.name.clone())
                .collect(),
            CatalogKind::PartitionFunction => self
                .partition_functions
                .iter()
                .map(|item| item.name.clone())
                .collect(),
            CatalogKind::PartitionScheme => self
                .partition_schemes
                .iter()
                .map(|item| item.name.clone())
                .collect(),
            CatalogKind::EnumType => self
                .enum_types
                .iter()
                .map(|item| qualified(&item.schema, &item.name))
                .collect(),
            CatalogKind::Domain => self
                .domains
                .iter()
                .map(|item| qualified(&item.schema, &item.name))
                .collect(),
            CatalogKind::CompositeType => self
                .composite_types
                .iter()
                .map(|item| qualified(&item.schema, &item.name))
                .collect(),
            CatalogKind::Extension => self
                .extensions
                .iter()
                .map(|item| item.name.clone())
                .collect(),
            CatalogKind::Package => self.packages.iter().map(|item| item.name.clone()).collect(),
            CatalogKind::Exception => self
                .exceptions
                .iter()
                .map(|item| item.name.clone())
                .collect(),
            CatalogKind::BlobFilter => self
                .blob_filters
                .iter()
                .map(|item| item.name.clone())
                .collect(),
            CatalogKind::Collation => self
                .collations
                .iter()
                .map(|item| item.name.clone())
                .collect(),
            CatalogKind::Role => self.roles.iter().map(|item| item.name.clone()).collect(),
            CatalogKind::RoleGrant => self
                .role_grants
                .iter()
                .map(RoleGrantDefinition::display_name)
                .collect(),
            CatalogKind::DatabaseGrant => self
                .database_grants
                .iter()
                .map(DatabaseGrantDefinition::display_name)
                .collect(),
            CatalogKind::RelationGrant => self
                .relation_grants
                .iter()
                .map(RelationGrantDefinition::display_name)
                .collect(),
            CatalogKind::ObjectGrant => self
                .object_grants
                .iter()
                .map(ObjectGrantDefinition::display_name)
                .collect(),
        };
        names.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
        names
    }
}

pub fn select<'a, T>(items: &'a [T], key: impl Fn(&T) -> String, name: Option<&str>) -> Vec<&'a T> {
    let mut items = items
        .iter()
        .filter(|item| name.is_none_or(|name| key(item) == name))
        .collect::<Vec<_>>();
    items.sort_by_cached_key(|item| key(item));
    items
}

/// Joins catalog statements under the kind's header, reporting missing objects.
pub fn finish_catalog(
    kind: CatalogKind,
    name: Option<&str>,
    statements: Vec<Result<String, String>>,
) -> Result<String, String> {
    if statements.is_empty() {
        return Err(if name.is_some() {
            format!("The {} no longer exists.", kind.singular())
        } else {
            format!(
                "No imported {} are available. Refresh the database or model to load their metadata.",
                kind.folder().to_lowercase()
            )
        });
    }
    let statements = statements.into_iter().collect::<Result<Vec<_>, _>>()?;
    Ok(format!("{}\n{}", kind.header(), statements.join("\n\n")))
}
