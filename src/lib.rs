mod dbms;
mod ddl;
mod diagram;
mod editor;
mod error_log;
mod file_version;
mod import;
mod index_folder_placement;
mod logical_types;
mod physical_generation;
mod storage;
mod vault;

use editor::Editor;
use eframe::egui;

/// Starts the desktop application.
pub fn run() -> eframe::Result {
    let options = eframe::NativeOptions {
        persist_window: true,
        clipboard_shortcuts: false,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([800.0, 500.0]),
        ..Default::default()
    };
    eframe::run_native(
        "ER Diagram Editor",
        options,
        Box::new(|cc| {
            logical_grid::install_fonts(&cc.egui_ctx);
            let registry = std::sync::Arc::new(dbms::Registry::builtin());
            Ok(Box::new(Editor::startup(registry)))
        }),
    )
}

/// Unstable implementation access for the separate workspace test package.
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub mod test_support {
    pub mod error_log {
        pub use crate::error_log::*;
    }
    pub mod diagram {
        pub use crate::diagram::*;
    }
    pub mod dbms {
        pub use crate::dbms::*;
    }
    pub mod ddl {
        pub use crate::ddl::*;
    }
    pub mod editor {
        pub use crate::editor::*;
    }
    pub mod import {
        pub use crate::import::*;
    }
    pub mod logical_types {
        pub use crate::logical_types::*;
    }
    pub mod physical_generation {
        pub use crate::physical_generation::*;
    }
    pub mod storage {
        pub use crate::storage::*;
    }
    pub mod vault {
        pub use crate::vault::*;
    }
}
