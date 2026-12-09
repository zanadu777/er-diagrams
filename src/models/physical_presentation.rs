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
}
