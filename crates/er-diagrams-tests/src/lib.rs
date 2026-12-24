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
// Keep inline module paths rooted at cases so test files have explicit module declarations.
#[path = "cases"]
pub(crate) mod diagram {
    pub(crate) use depth::DependencyDepth;
    pub(crate) use er_diagrams::test_support::diagram::*;
    use std::collections::HashSet;
    #[path = "."]
    pub(crate) mod depth {
        use super::Diagram;
        pub(crate) use er_diagrams::test_support::diagram::depth::*;
        #[path = r"diagram_depth_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod models {
        use super::Diagram;
        pub(crate) use er_diagrams::test_support::diagram::models::*;
        #[path = r"models_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = r"diagram_tests.rs"]
    pub(crate) mod tests;
}
#[path = "cases"]
pub(crate) mod ddl {
    pub(crate) use er_diagrams::test_support::ddl::*;
    #[path = r"ddl\tests.rs"]
    pub(crate) mod tests;
    #[path = r"ddl\pg_script_tests.rs"]
    pub(crate) mod pg_script_tests;
}
#[path = "cases"]
pub(crate) mod editor {
    use crate::diagram::{Column, DEFAULT_HEADER_COLOR, Diagram, Relationship};
    use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
    pub(crate) use er_diagrams::test_support::editor::*;
    use query::QueryStateTestExt;
    use routing::RouteCacheTestExt;
    use std::collections::HashSet;
    use tests::test_frame;
    #[path = "."]
    pub(crate) mod auto_layout {
        use super::*;
        pub(crate) use er_diagrams::test_support::editor::auto_layout::*;
        #[path = r"editor\auto_layout_tests.rs"]
        pub(crate) mod tests;
    }
    pub(crate) mod canvas {
        pub(crate) use er_diagrams::test_support::editor::canvas::*;
    }
    #[path = "."]
    pub(crate) mod columnar {
        use super::*;
        pub(crate) use er_diagrams::test_support::editor::columnar::*;
        #[path = r"editor\columnar_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod deletion {
        use super::*;
        #[path = r"editor\deletion_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod explorer {
        use super::*;
        use crate::diagram::models::PhysicalModel;
        use crate::diagram::models::{ActualDatabase, DatabaseSource, Dbms, Schema};
        pub(crate) use er_diagrams::test_support::editor::explorer::*;
        use std::sync::mpsc;
        #[path = "."]
        pub(crate) mod model_refresh {
            use super::*;
            pub(crate) use er_diagrams::test_support::editor::explorer::model_refresh::*;
            #[path = r"editor\explorer_refresh_tests.rs"]
            pub(crate) mod tests;
        }
        #[path = r"editor\explorer_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod history {
        use super::*;
        #[path = r"editor\history_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod import {
        use super::*;
        use crate::import::csv::{self};
        #[path = r"editor\import_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod inspector {
        use super::*;
        pub(crate) use er_diagrams::test_support::editor::inspector::*;
        #[path = r"editor\inspector_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod keys {
        use super::*;
        use crate::storage::KeyStyle;
        pub(crate) use er_diagrams::test_support::editor::keys::*;
        #[path = r"editor\keys_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod layout {
        use super::{canvas, *};
        pub(crate) use er_diagrams::test_support::editor::layout::*;
        #[path = r"editor\layout_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod logical_grid {
        use super::{Diagram, Editor, egui};
        pub(crate) use er_diagrams::test_support::editor::logical_grid::*;
        #[path = r"editor\logical_grid_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod notation {
        use super::*;
        use crate::diagram::Notation;
        pub(crate) use er_diagrams::test_support::editor::notation::*;
        #[path = r"editor\notation_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod persistence {
        use super::*;
        use crate::storage;
        #[path = r"editor\persistence_view_tests.rs"]
        pub(crate) mod view_tests;
    }
    #[path = "."]
    pub(crate) mod physical {
        use super::*;
        use crate::diagram::models::Schema;
        #[path = r"editor\physical_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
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

        #[path = r"editor\query_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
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
        #[path = r"editor\query_completion_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod query_editor {
        use eframe::egui::{self, Color32, FontId, Pos2, Vec2};
        pub(crate) use er_diagrams::test_support::editor::query_editor::*;
        pub(crate) fn highlight(text: &str, font: &FontId, dark: bool) -> Result<egui::text::LayoutJob, String> {
            er_diagrams::test_support::editor::query_editor::highlight(text, font, dark, er_diagrams::test_support::dbms::sql_server::SQL_SERVER)
        }
        #[path = r"editor\query_editor_tests.rs"]
        pub(crate) mod tests;
        #[cfg(windows)]
        #[path = r"editor\query_editor_native_tests.rs"]
        mod query_editor_native_tests;
    }
    #[path = r"editor\repaint_tests.rs"]
    mod repaint_tests;
    #[path = "."]
    pub(crate) mod query_history {
        use crate::diagram::models::DatabaseSource;
        pub(crate) use er_diagrams::test_support::editor::query_history::*;
        #[path = r"editor\query_history_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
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
        #[path = r"editor\query_syntax_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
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

        #[path = r"editor\routing_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod selection {
        use super::*;
        pub(crate) use er_diagrams::test_support::editor::selection::*;
        #[path = r"editor\selection_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod server {
        use super::*;
        use crate::vault::{Profile, Vault};
        pub(crate) use er_diagrams::test_support::editor::server::*;
        use std::sync::mpsc;
        #[path = r"editor\server_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod tabs {
        use super::{DesignTab, Editor};
        use eframe::egui::{self, Pos2, Rect, Vec2};
        pub(crate) use er_diagrams::test_support::editor::tabs::*;
        #[path = r"editor\tabs_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod view_diagram {
        use super::*;
        use crate::diagram::models::{Dbms, Schema};
        pub(crate) use er_diagrams::test_support::editor::view_diagram::*;
        #[path = r"editor\view_diagram_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod window {
        use super::*;
        pub(crate) use er_diagrams::test_support::editor::window::*;
        #[path = r"editor\window_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod zoom {
        use super::canvas::{selection_bounds, table_rect};
        use super::*;
        pub(crate) use er_diagrams::test_support::editor::zoom::*;
        #[path = r"editor\zoom_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = r"editor\tests.rs"]
    pub(crate) mod tests;
}
#[path = "cases"]
pub(crate) mod import {
    pub(crate) use er_diagrams::test_support::import::ImportPreview;
    #[path = "."]
    pub(crate) mod csv {
        pub(crate) use er_diagrams::test_support::import::csv::*;
        use std::path::Path;
        #[path = r"import\csv_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod json {
        use super::csv::InferredTable;
        pub(crate) use er_diagrams::test_support::import::json::*;
        #[path = r"import\json_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod layout {
        use super::plan::ImportPlan;
        pub(crate) use er_diagrams::test_support::import::layout::*;
        #[path = r"import\layout_tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod plan {
        use super::csv::{InferredColumn, InferredTable};
        use super::json::JsonColumn;
        pub(crate) use er_diagrams::test_support::import::plan::*;
        #[path = r"import\plan_tests.rs"]
        pub(crate) mod tests;
    }
}
#[path = "cases"]
pub(crate) mod dbms {
    #[path = "."]
    pub(crate) mod access {
        #[path = r"dbms\access\tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod clickhouse {
        #[path = r"dbms\clickhouse\tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod duckdb {
        #[path = r"dbms\duckdb\fixtures.rs"]
        pub(crate) mod fixtures;
        #[path = r"dbms\duckdb\query_backend.rs"]
        pub(crate) mod query_backend;
        #[path = r"dbms\duckdb\query_parser.rs"]
        pub(crate) mod query_parser;
        #[path = r"dbms\duckdb\schema_import.rs"]
        pub(crate) mod schema_import;
        #[path = r"dbms\duckdb\sequences.rs"]
        pub(crate) mod sequences;
    }
    #[path = "."]
    pub(crate) mod firebird {
        #[cfg(all(windows, target_arch = "x86_64"))]
        fn table<'a>(
            schema: &'a er_diagrams::test_support::diagram::models::Schema,
            name: &str,
        ) -> &'a er_diagrams::test_support::diagram::Table {
            schema.tables.iter().find(|table| table.name == name).unwrap()
        }
        #[path = r"dbms\firebird\connections.rs"]
        pub(crate) mod connections;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\check_constraints.rs"]
        pub(crate) mod check_constraints;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\computed_columns.rs"]
        pub(crate) mod computed_columns;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\default_and_check_metadata.rs"]
        pub(crate) mod default_and_check_metadata;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\defaults.rs"]
        pub(crate) mod defaults;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\foreign_keys.rs"]
        pub(crate) mod foreign_keys;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\key_constraints.rs"]
        pub(crate) mod key_constraints;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\routine_defaults.rs"]
        pub(crate) mod routine_defaults;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\routine_parameters.rs"]
        pub(crate) mod routine_parameters;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\function_parameters.rs"]
        pub(crate) mod function_parameters;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\catalog_without_tables.rs"]
        pub(crate) mod catalog_without_tables;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\ddl_triggers.rs"]
        pub(crate) mod ddl_triggers;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\blob_types.rs"]
        pub(crate) mod blob_types;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\packages.rs"]
        pub(crate) mod packages;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\exceptions.rs"]
        pub(crate) mod exceptions;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\blob_filters.rs"]
        pub(crate) mod blob_filters;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\array_types.rs"]
        pub(crate) mod array_types;
        #[path = r"dbms\firebird\array_routines.rs"]
        pub(crate) mod array_routines;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\collations.rs"]
        pub(crate) mod collations;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\roles.rs"]
        pub(crate) mod roles;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\grants.rs"]
        pub(crate) mod grants;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\expression_metadata.rs"]
        pub(crate) mod expression_metadata;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\indexes.rs"]
        pub(crate) mod indexes;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\schema_round_trip.rs"]
        pub(crate) mod schema_round_trip;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\domains_and_routines.rs"]
        pub(crate) mod domains_and_routines;
        #[path = r"dbms\firebird\table_definitions.rs"]
        pub(crate) mod table_definitions;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\views.rs"]
        pub(crate) mod views;
        #[cfg(all(windows, target_arch = "x86_64"))]
        #[path = r"dbms\firebird\versions.rs"]
        pub(crate) mod versions;
        #[path = r"dbms\firebird\server.rs"]
        pub(crate) mod server;
    }
    #[path = "."]
    pub(crate) mod gluesql {
        #[path = r"dbms\gluesql\tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod libsql {
        #[path = r"dbms\libsql\remote_tests.rs"]
        pub(crate) mod remote_tests;
    }
    #[path = "."]
    pub(crate) mod mysql {
        #[path = r"dbms\mysql\tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod postgres {
        pub(crate) use er_diagrams::test_support::dbms::postgres::*;
        #[path = "."]
        pub(crate) mod import {
            pub(crate) use er_diagrams::test_support::dbms::postgres::import::*;
            #[path = r"dbms\postgres\tests.rs"]
            pub(crate) mod tests;
            #[path = "."]
            pub(crate) mod metadata {
                pub(crate) use er_diagrams::test_support::dbms::postgres::import::metadata::*;
                pub(crate) use er_diagrams::test_support::dbms::postgres::import::metadata::indexes::indexes_sql;
                #[path = r"dbms\postgres\metadata_tests.rs"]
                pub(crate) mod tests;
            }
        }
    }
    #[path = "."]
    pub(crate) mod sql_server {
        pub(crate) use er_diagrams::test_support::dbms::sql_server::*;
        #[path = "."]
        pub(crate) mod import {
            use crate::vault::Profile;
            pub(crate) use er_diagrams::test_support::dbms::sql_server::import::*;
            use tiberius::Config;
            #[path = "."]
            pub(crate) mod metadata {
                pub(crate) use er_diagrams::test_support::dbms::sql_server::import::metadata::*;
                use std::collections::HashSet;
                #[path = r"dbms\sql_server\metadata_tests.rs"]
                pub(crate) mod tests;
            }
            #[path = r"dbms\sql_server\tests.rs"]
            pub(crate) mod tests;
            #[path = r"dbms\sql_server\row_count_tests.rs"]
            pub(crate) mod row_count_tests;
        }
    }
    #[path = "."]
    pub(crate) mod sqlite {
        #[path = "."]
        pub(crate) mod import {
            pub(crate) use er_diagrams::test_support::dbms::sqlite::import::*;
            use rusqlite::{Connection, OpenFlags};
            #[path = r"dbms\sqlite\import_tests.rs"]
            pub(crate) mod tests;
            #[path = r"dbms\sqlite\parse_tests.rs"]
            pub(crate) mod parse_tests;
        }
        #[path = r"dbms\sqlite\parity_tests.rs"]
        pub(crate) mod parity_tests;
    }
    #[path = "."]
    pub(crate) mod surrealdb {
        #[path = r"dbms\surrealdb\tests.rs"]
        pub(crate) mod tests;
    }
    #[path = "."]
    pub(crate) mod turso {
        #[path = r"dbms\turso\local_tests.rs"]
        pub(crate) mod local_tests;
        #[path = r"dbms\turso\remote_protocol_tests.rs"]
        pub(crate) mod remote_protocol_tests;
    }
}
#[path = "cases"]
pub(crate) mod physical_generation {
    use crate::diagram::models::{Dbms, Schema};
    pub(crate) use er_diagrams::test_support::physical_generation::*;
    #[path = r"physical_generation_tests.rs"]
    pub(crate) mod tests;
}
#[path = "cases"]
pub(crate) mod storage {
    use crate::diagram::Diagram;
    pub(crate) use er_diagrams::test_support::storage::*;
    use std::{fs, path::PathBuf};
    #[path = r"storage_tests.rs"]
    pub(crate) mod tests;
}
#[path = "cases"]
pub(crate) mod vault {
    use base64::{Engine, engine::general_purpose::STANDARD};
    pub(crate) use er_diagrams::test_support::vault::*;
    #[path = r"vault_tests.rs"]
    pub(crate) mod tests;
}
