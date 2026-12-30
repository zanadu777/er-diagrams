mod column;
mod connection_style;
pub mod depth;
mod diagram;
mod diagram_view;
mod foreign_key_part;
#[path = "../models/mod.rs"]
pub mod models;
mod notation;
mod relationship;
mod saved_route_table;
mod saved_routes;
mod table;
mod table_identity;

pub use column::Column;
pub use connection_style::ConnectionStyle;
pub use depth::DependencyDepth;
pub use diagram::Diagram;
pub use diagram_view::DiagramView;
pub use foreign_key_part::ForeignKeyPart;
pub use notation::Notation;
pub use relationship::{Relationship, composite_relationship_groups};
pub use saved_route_table::SavedRouteTable;
pub use saved_routes::SavedRoutes;
pub use table::{Table, TableKind, DEFAULT_HEADER_COLOR};
pub use table_identity::TableIdentity;

pub fn default_header_color() -> [u8; 3] {
    DEFAULT_HEADER_COLOR
}

pub fn qualified_display_name(schema: Option<&str>, name: &str) -> String {
    fn part(value: &str) -> String {
        if value.contains(['.', '"']) {
            format!("\"{}\"", value.replace('"', "\"\""))
        } else {
            value.to_owned()
        }
    }
    match schema {
        Some(schema) => format!("{}.{}", part(schema), part(name)),
        None => part(name),
    }
}
