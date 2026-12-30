mod action;
mod config;
pub mod native_types;
pub(crate) mod indexes;
pub mod controls;
mod renderer;
mod type_rules;
pub mod trash_button;

pub use action::TableEdit;
pub use config::TableDetailsConfig;
pub use renderer::TableDetails;
pub use type_rules::TypeRules;
