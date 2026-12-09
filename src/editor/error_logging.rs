use super::Editor;
use crate::diagram::models::DatabaseSource;

pub fn record(
    settings: &Result<std::path::PathBuf, String>,
    operation: &str,
    target: &str,
    error: &str,
) -> String {
    match settings
        .as_ref()
        .map_err(Clone::clone)
        .and_then(|settings| crate::error_log::append(settings, operation, target, error))
    {
        Ok(()) => error.to_owned(),
        Err(reason) => format!("{error}\nCould not write error log: {reason}"),
    }
}

impl Editor {
    pub fn log_database_error(
        &self,
        operation: &str,
        source: &DatabaseSource,
        error: &str,
    ) -> String {
        let target = super::explorer::source_label(source);
        record(&self.settings_path, operation, &target, error)
    }
}
