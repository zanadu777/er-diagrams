use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedRouteTable {
    pub rect: [f32; 4],
    pub columns: Vec<(u64, bool)>,
}
