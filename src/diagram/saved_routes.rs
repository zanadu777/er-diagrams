use super::SavedRouteTable;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedRoutes {
    pub tables: BTreeMap<u64, SavedRouteTable>,
    pub links: BTreeMap<u64, [u64; 4]>,
    pub paths: BTreeMap<u64, Vec<[f32; 2]>>,
}
