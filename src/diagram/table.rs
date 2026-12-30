use super::{Column, default_header_color};
use serde::{Deserialize, Serialize};

pub const DEFAULT_HEADER_COLOR: [u8; 3] = [220, 235, 246];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TableKind {
    #[default]
    Standard,
    Lookup,
    Subtype,
    Join,
}

impl TableKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::Lookup => "Lookup",
            Self::Subtype => "Subtype",
            Self::Join => "Join",
        }
    }

    pub fn badge_label(self) -> Option<&'static str> {
        match self {
            Self::Standard => None,
            Self::Lookup => Some("Lookup"),
            Self::Subtype => Some("Subtype"),
            Self::Join => Some("Join"),
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Table {
    /// Native metadata imported from or scripted for the model's DBMS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native: Option<crate::ddl::metadata::TableDefinition>,
    pub id: u64,
    pub name: String,
    /// Explicit schema for structured table names; absent for legacy combined names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_name: Option<String>,
    pub x: f32,
    pub y: f32,
    #[serde(default = "default_header_color")]
    pub header_color: [u8; 3],
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_lookup: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_subtype: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_join: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sync_key: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub specified_values: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lookup_rows: Vec<Vec<Option<String>>>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub identity_overrides: std::collections::BTreeMap<u64, bool>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub row_version_columns: std::collections::BTreeSet<u64>,
    pub columns: Vec<Column>,
}

impl Table {
    pub fn column_is_row_version(&self, column: &Column) -> bool {
        self.row_version_columns.contains(&column.id)
            || column.data_type.trim().eq_ignore_ascii_case("ROWVERSION")
    }

    pub fn imported_column_metadata(&self, column: &Column) -> Option<&crate::ddl::metadata::ColumnDefinition> {
        let native = self.native.as_ref()?;
        let original = native.original_columns.iter().find(|saved| saved.id == column.id)?;
        native.columns.get(&original.name)
    }

    pub fn column_is_identity(&self, column: &Column) -> bool {
        self.identity_overrides.get(&column.id).copied().unwrap_or_else(|| {
            self.imported_column_metadata(column).is_some_and(|metadata| metadata.identity.is_some())
        })
    }

    pub fn identity_type_supported(data_type: &str) -> bool {
        matches!(data_type.trim().to_ascii_lowercase().as_str(),
            "smallint" | "integer" | "bigint" | "int" | "int2" | "int4" | "int8")
    }

    pub fn kind(&self) -> TableKind {
        if self.is_lookup {
            TableKind::Lookup
        } else if self.is_subtype {
            TableKind::Subtype
        } else if self.is_join {
            TableKind::Join
        } else {
            TableKind::Standard
        }
    }

    pub fn set_kind(&mut self, kind: TableKind) {
        self.is_lookup = kind == TableKind::Lookup;
        self.is_subtype = kind == TableKind::Subtype;
        self.is_join = kind == TableKind::Join;
        if kind != TableKind::Lookup {
            self.sync_key = false;
            self.specified_values = false;
        }
    }

    pub fn identity(&self) -> super::TableIdentity {
        super::TableIdentity { schema_name: self.schema_name.clone(), name: self.name.clone() }
    }

    pub fn qualified_name(&self) -> String {
        super::qualified_display_name(self.schema_name.as_deref(), &self.name)
    }
}
