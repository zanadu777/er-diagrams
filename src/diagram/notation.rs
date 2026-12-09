use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Notation {
    Idef1x,
    #[default]
    CrowsFoot,
}
