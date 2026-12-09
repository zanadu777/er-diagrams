use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum IndexFolderPlacement {
    UnderTables,
    BesideTables,
    #[default]
    Both,
}

impl IndexFolderPlacement {
    pub fn under_tables(self) -> bool {
        matches!(self, Self::UnderTables | Self::Both)
    }

    pub fn beside_tables(self) -> bool {
        matches!(self, Self::BesideTables | Self::Both)
    }
}
