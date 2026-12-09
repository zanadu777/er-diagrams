use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionStyle {
    #[default]
    Orthogonal,
    Straight,
    Curved,
}
