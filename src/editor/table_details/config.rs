use super::TypeRules;
use eframe::egui;

#[derive(Clone, Copy)]
pub struct TableDetailsConfig<'a> {
    pub id: egui::Id,
    pub types: TypeRules<'a>,
    pub identifier_quoting: crate::ddl::identifier_quoting::IdentifierQuoting,
    pub editable: bool,
    pub show_header: bool,
    pub name_suffix: Option<&'a str>,
    pub show_relationships: bool,
    pub linked_column: Option<u64>,
    pub depth: Option<crate::diagram::DependencyDepth>,
}
