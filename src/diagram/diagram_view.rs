use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DiagramView {
    pub scale: f32,
    pub position: [f32; 2],
}

impl Default for DiagramView {
    fn default() -> Self {
        Self {
            scale: 1.0,
            position: [0.0, 0.0],
        }
    }
}
