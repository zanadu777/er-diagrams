#![cfg(test)]
mod boundaries;

/// Built-in database system for a test, resolved through the same registry the application injects.
pub(crate) fn system(dbms: er_diagrams::test_support::diagram::models::Dbms) -> &'static dyn er_diagrams::test_support::dbms::DatabaseSystem {
    registry().get(dbms)
}

/// Shared built-in registry for tests.
pub(crate) fn registry() -> &'static er_diagrams::test_support::dbms::Registry {
    static REGISTRY: std::sync::OnceLock<er_diagrams::test_support::dbms::Registry> = std::sync::OnceLock::new();
    REGISTRY.get_or_init(er_diagrams::test_support::dbms::Registry::builtin)
}
pub(crate) mod diagram {
    pub(crate) use depth::DependencyDepth;
    pub(crate) use er_diagrams::test_support::diagram::*;
    use std::collections::HashSet;
    pub(crate) mod depth {
        use super::Diagram;
        pub(crate) use er_diagrams::test_support::diagram::depth::*;
        pub(crate) mod tests {
            include!(r"cases\diagram_depth_tests.rs");
        }
    }
    pub(crate) mod models {
        use super::Diagram;
        pub(crate) use er_diagrams::test_support::diagram::models::*;
        pub(crate) mod tests {
            include!(r"cases\models_tests.rs");
        }
    }
    pub(crate) mod tests {
        include!(r"cases\diagram_tests.rs");
    }
}
pub(crate) mod ddl {
    pub(crate) use er_diagrams::test_support::ddl::*;
    pub(crate) mod tests {
        include!(r"cases\ddl\tests.rs");
    }
    pub(crate) mod pg_script_tests {
        include!(r"cases\ddl\pg_script_tests.rs");
    }
}
pub(crate) mod editor {
    use crate::diagram::{Column, DEFAULT_HEADER_COLOR, Diagram, Relationship};
    use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
    pub(crate) use er_diagrams::test_support::editor::*;
    use query::QueryStateTestExt;
    use routing::RouteCacheTestExt;
    use std::collections::HashSet;
    use tests::test_frame;
    pub(crate) mod auto_layout {
        use super::*;
        pub(crate) use er_diagrams::test_support::editor::auto_layout::*;
        pub(crate) mod tests {
            include!(r"cases\editor\auto_layout_tests.rs");
        }
    }
    pub(crate) mod canvas {
        pub(crate) use er_diagrams::test_support::editor::canvas::*;
    }
    pub(crate) mod columnar {
        use super::*;
        pub(crate) use er_diagrams::test_support::editor::columnar::*;
        pub(crate) mod tests {
            include!(r"cases\editor\columnar_tests.rs");
        }
    }
    pub(crate) mod deletion {
        use super::*;
        pub(crate) mod tests {
            include!(r"cases\editor\deletion_tests.rs");
        }
    }
    pub(crate) mod explorer {
        use super::*;
        use crate::diagram::models::PhysicalModel;
        use crate::diagram::models::{ActualDatabase, DatabaseSource, Dbms, Schema};
        pub(crate) use er_diagrams::test_support::editor::explorer::*;
        use std::sync::mpsc;
        pub(crate) mod model_refresh {
            use super::*;
            pub(crate) use er_diagrams::test_support::editor::explorer::model_refresh::*;
            pub(crate) mod tests {
                include!(r"cases\editor\explorer_refresh_tests.rs");
            }
        }
        pub(crate) mod tests {
            include!(r"cases\editor\explorer_tests.rs");
        }
    }
    pub(crate) mod history {
        use super::*;
        pub(crate) mod tests {
            include!(r"cases\editor\history_tests.rs");
        }
    }
    pub(crate) mod import {
        use super::*;
        use crate::import::csv::{self};
        pub(crate) mod tests {
            use crate::diagram::models::Dbms;
            include!(r"cases\editor\import_tests.rs");
        }
    }
    pub(crate) mod inspector {
        use super::*;
        pub(crate) use er_diagrams::test_support::editor::inspector::*;
        pub(crate) mod tests {
            include!(r"cases\editor\inspector_tests.rs");
        }
    }
    pub(crate) mod keys {
        use super::*;
        use crate::storage::KeyStyle;
        pub(crate) use er_diagrams::test_support::editor::keys::*;
        pub(crate) mod tests {
            include!(r"cases\editor\keys_tests.rs");
        }
    }
    pub(crate) mod layout {
        use super::{canvas, *};
        pub(crate) use er_diagrams::test_support::editor::layout::*;
        pub(crate) mod tests {
            include!(r"cases\editor\layout_tests.rs");
        }
    }
    pub(crate) mod logical_grid {
        use super::{Diagram, Editor, egui};
        pub(crate) use er_diagrams::test_support::editor::logical_grid::*;
        pub(crate) mod tests {
            include!(r"cases\editor\logical_grid_tests.rs");
        }
    }
    pub(crate) mod notation {
        use super::*;
        use crate::diagram::Notation;
        pub(crate) use er_diagrams::test_support::editor::notation::*;
        pub(crate) mod tests {
            include!(r"cases\editor\notation_tests.rs");
        }
    }
    pub(crate) mod persistence {
        use super::*;
        use crate::storage;
        pub(crate) mod view_tests {
            include!(r"cases\editor\persistence_view_tests.rs");
        }
    }
    pub(crate) mod physical {
        use super::*;
        use crate::diagram::models::Schema;
        pub(crate) mod tests {
            include!(r"cases\editor\physical_tests.rs");
        }
    }
    pub(crate) mod query {
        use super::*;
        use crate::diagram::models::DatabaseSource;
        pub(crate) use er_diagrams::test_support::editor::query::*;
        pub(crate) use er_diagrams::test_support::dbms::query::truncate_cell;
        pub(crate) use er_diagrams::test_support::dbms::sql_server::query::completion_message;
        pub(crate) use er_diagrams::test_support::dbms::postgres::query::completion_message as postgres_completion_message;
        use std::sync::mpsc;
        pub(crate) fn spawn_session(profile: er_diagrams::test_support::vault::Profile, ctx: eframe::egui::Context)
            -> (mpsc::Sender<String>, mpsc::Receiver<SessionEvent>) {
            er_diagrams::test_support::editor::query_session::spawn(
                Box::new(er_diagrams::test_support::dbms::sql_server::query::SqlServerBackend::new(profile)), ctx)
        }
        pub trait QueryStateTestExt {
            fn open(&mut self, source: crate::diagram::models::DatabaseSource) -> u64;
            fn sql(&self, id: u64) -> &str;
        }
        impl QueryStateTestExt for QueryState {
            fn open(&mut self, source: DatabaseSource) -> u64 {
                self.open_inner(source, None)
            }

            fn sql(&self, id: u64) -> &str {
                &self
                    .tabs
                    .iter()
                    .find(|tab| tab.id == id)
                    .expect("query exists")
                    .sql
            }
        }

        pub(crate) mod tests {
            include!(r"cases\editor\query_tests.rs");
        }
    }
    pub(crate) mod query_completion {
        use crate::diagram::models::Schema;
        use eframe::egui;
        pub(crate) use er_diagrams::test_support::editor::query_completion::*;
        use er_diagrams::test_support::dbms::sql_server::SQL_SERVER;
        pub(crate) fn format_name(name: &str, wrap: bool) -> String {
            format_name_in(SQL_SERVER, name, wrap)
        }
        pub(crate) fn casing_actions(sql: &str, schemas: &[(&str, &str, &Schema)], database: &str)
            -> Vec<er_diagrams::test_support::editor::query_syntax::QuickAction> {
            casing_actions_in(SQL_SERVER, sql, schemas, database)
        }
        pub(crate) fn suggestions(query: &egui::CompletionQuery<'_>, schema: &Schema, database: &str, wrap_names: bool)
            -> Vec<egui::Suggestion> {
            suggestions_in(SQL_SERVER, query, schema, database, wrap_names)
        }
        pub(crate) mod tests {
            include!(r"cases\editor\query_completion_tests.rs");
        }
    }
    pub(crate) mod query_editor {
        use eframe::egui::{self, Color32, FontId, Pos2, Vec2};
        pub(crate) use er_diagrams::test_support::editor::query_editor::*;
        pub(crate) fn highlight(text: &str, font: &FontId, dark: bool) -> Result<egui::text::LayoutJob, String> {
            er_diagrams::test_support::editor::query_editor::highlight(text, font, dark, er_diagrams::test_support::dbms::sql_server::SQL_SERVER)
        }
        pub(crate) mod tests {
            include!(r"cases\editor\query_editor_tests.rs");
        }
        #[cfg(windows)]
        mod query_editor_native_tests {
            include!(r"cases\editor\query_editor_native_tests.rs");
        }
    }
    mod repaint_tests {
        use super::*;
        include!(r"cases\editor\repaint_tests.rs");
    }
    pub(crate) mod query_history {
        use crate::diagram::models::DatabaseSource;
        pub(crate) use er_diagrams::test_support::editor::query_history::*;
        pub(crate) mod tests {
            include!(r"cases\editor\query_history_tests.rs");
        }
    }
    pub(crate) mod query_syntax {
        pub(crate) use er_diagrams::test_support::editor::query_syntax::*;
        pub(crate) use er_diagrams::test_support::dbms::sql_server::syntax::check_all;
        use er_diagrams::test_support::dbms::sql_server::SQL_SERVER;
        pub(crate) fn check(sql: &str) -> Option<Diagnostic> {
            check_all(sql).into_iter().next()
        }
        pub(crate) fn actions(sql: &str, error: Option<&Diagnostic>) -> Vec<QuickAction> {
            actions_in(SQL_SERVER, sql, error)
        }
        pub(crate) mod tests {
            include!(r"cases\editor\query_syntax_tests.rs");
        }
    }
    pub(crate) mod routing {
        use super::*;
        pub(crate) use er_diagrams::test_support::editor::routing::*;
        use std::{collections::HashMap, sync::mpsc};
        pub trait RouteCacheTestExt {
            fn is_routing(&self) -> bool;
        }
        impl RouteCacheTestExt for RouteCache {
            fn is_routing(&self) -> bool {
                self.worker.is_some()
            }
        }

        pub(crate) mod tests {
            include!(r"cases\editor\routing_tests.rs");
        }
    }
    pub(crate) mod selection {
        use super::*;
        pub(crate) use er_diagrams::test_support::editor::selection::*;
        pub(crate) mod tests {
            include!(r"cases\editor\selection_tests.rs");
        }
    }
    pub(crate) mod server {
        use super::*;
        use crate::vault::{Profile, Vault};
        pub(crate) use er_diagrams::test_support::editor::server::*;
        use std::sync::mpsc;
        pub(crate) mod tests {
            include!(r"cases\editor\server_tests.rs");
        }
    }
    pub(crate) mod tabs {
        use super::{DesignTab, Editor};
        use eframe::egui::{self, Pos2, Rect, Vec2};
        pub(crate) use er_diagrams::test_support::editor::tabs::*;
        pub(crate) mod tests {
            include!(r"cases\editor\tabs_tests.rs");
        }
    }
    pub(crate) mod view_diagram {
        use super::*;
        use crate::diagram::models::{Dbms, Schema};
        pub(crate) use er_diagrams::test_support::editor::view_diagram::*;
        pub(crate) mod tests {
            include!(r"cases\editor\view_diagram_tests.rs");
        }
    }
    pub(crate) mod window {
        use super::*;
        pub(crate) use er_diagrams::test_support::editor::window::*;
        pub(crate) mod tests {
            include!(r"cases\editor\window_tests.rs");
        }
    }
    pub(crate) mod zoom {
        use super::canvas::{selection_bounds, table_rect};
        use super::*;
        pub(crate) use er_diagrams::test_support::editor::zoom::*;
        pub(crate) mod tests {
            include!(r"cases\editor\zoom_tests.rs");
        }
    }
    pub(crate) mod tests {
        include!(r"cases\editor\tests.rs");
    }
}
pub(crate) mod import {
    pub(crate) use er_diagrams::test_support::import::ImportPreview;
    pub(crate) mod csv {
        pub(crate) use er_diagrams::test_support::import::csv::*;
        use std::path::Path;
        pub(crate) mod tests {
            include!(r"cases\import\csv_tests.rs");
        }
    }
    pub(crate) mod json {
        use super::csv::InferredTable;
        pub(crate) use er_diagrams::test_support::import::json::*;
        pub(crate) mod tests {
            include!(r"cases\import\json_tests.rs");
        }
    }
    pub(crate) mod layout {
        use super::plan::ImportPlan;
        pub(crate) use er_diagrams::test_support::import::layout::*;
        pub(crate) mod tests {
            include!(r"cases\import\layout_tests.rs");
        }
    }
    pub(crate) mod plan {
        use super::csv::{InferredColumn, InferredTable};
        use super::json::JsonColumn;
        pub(crate) use er_diagrams::test_support::import::plan::*;
        pub(crate) mod tests {
            include!(r"cases\import\plan_tests.rs");
        }
    }
}
pub(crate) mod dbms {
    pub(crate) mod mysql {
        pub(crate) mod tests {
            include!(r"cases\import\mysql_tests.rs");
        }
    }
    pub(crate) mod postgres {
        pub(crate) use er_diagrams::test_support::dbms::postgres::*;
        pub(crate) mod import {
            pub(crate) use er_diagrams::test_support::dbms::postgres::import::*;
            pub(crate) mod tests {
                include!(r"cases\import\postgres_tests.rs");
            }
            pub(crate) mod metadata {
                pub(crate) use er_diagrams::test_support::dbms::postgres::import::metadata::*;
                pub(crate) use er_diagrams::test_support::dbms::postgres::import::metadata::indexes::indexes_sql;
                pub(crate) mod tests {
                    include!(r"cases\import\postgres_metadata_tests.rs");
                }
            }
        }
    }
    pub(crate) mod sql_server {
        pub(crate) use er_diagrams::test_support::dbms::sql_server::*;
        pub(crate) mod import {
            use crate::vault::Profile;
            pub(crate) use er_diagrams::test_support::dbms::sql_server::import::*;
            use tiberius::Config;
            pub(crate) mod metadata {
                pub(crate) use er_diagrams::test_support::dbms::sql_server::import::metadata::*;
                use std::collections::HashSet;
                pub(crate) mod tests {
                    include!(r"cases\import\sql_server_metadata_tests.rs");
                }
            }
            pub(crate) mod tests {
                include!(r"cases\import\sql_server_tests.rs");
            }
        }
    }
    pub(crate) mod sqlite {
        pub(crate) mod import {
            pub(crate) use er_diagrams::test_support::dbms::sqlite::import::*;
            use rusqlite::{Connection, OpenFlags};
            pub(crate) mod tests {
                include!(r"cases\import\sqlite_tests.rs");
            }
            pub(crate) mod parity_tests {
                include!(r"cases\import\sqlite_parity_tests.rs");
            }
            pub(crate) mod parse_tests {
                include!(r"cases\import\sqlite_parse_tests.rs");
            }
        }
    }
}
pub(crate) mod physical_generation {
    use crate::diagram::models::{Dbms, Schema};
    pub(crate) use er_diagrams::test_support::physical_generation::*;
    pub(crate) mod tests {
        include!(r"cases\physical_generation_tests.rs");
    }
}
pub(crate) mod storage {
    use crate::diagram::Diagram;
    pub(crate) use er_diagrams::test_support::storage::*;
    use std::{fs, path::PathBuf};
    pub(crate) mod tests {
        include!(r"cases\storage_tests.rs");
    }
}
pub(crate) mod vault {
    use base64::{Engine, engine::general_purpose::STANDARD};
    pub(crate) use er_diagrams::test_support::vault::*;
    pub(crate) mod tests {
        include!(r"cases\vault_tests.rs");
    }
}
