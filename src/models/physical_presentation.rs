use crate::diagram::{ConnectionStyle, DiagramView, Notation, SavedRoutes};
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PhysicalPresentation {
    #[serde(default)]
    pub next_id: Option<u64>,
    #[serde(default)]
    pub view: DiagramView,
    #[serde(default)]
    pub notation: Notation,
    #[serde(default)]
    pub connection_style: ConnectionStyle,
    #[serde(default)]
    pub routes: Option<SavedRoutes>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub columnar_positions: std::collections::BTreeMap<u64, [f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columnar_view: Option<DiagramView>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub logical_table_sources: std::collections::BTreeMap<u64, u64>,
}
