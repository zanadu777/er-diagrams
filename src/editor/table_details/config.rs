use super::TypeRules;
use eframe::egui;

#[derive(Clone, Copy)]
pub struct TableDetailsConfig<'a> {
    pub id: egui::Id,
    pub types: TypeRules<'a>,
    pub logical_table: Option<&'a crate::diagram::Table>,
    pub identifier_quoting: crate::ddl::identifier_quoting::IdentifierQuoting,
    pub editable: bool,
    pub show_header: bool,
    pub name_suffix: Option<&'a str>,
    pub show_relationships: bool,
    pub linked_column: Option<u64>,
    pub selected_column: Option<u64>,
    pub selected_columns: Option<&'a std::collections::HashSet<(u64, u64)>>,
    pub depth: Option<crate::diagram::DependencyDepth>,
}
