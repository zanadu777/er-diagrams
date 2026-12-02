use crate::diagram::Diagram;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum KeyStyle {
    #[default]
    Text,
    Icon,
}

#[derive(Default, Serialize, Deserialize)]
struct Settings {
    #[serde(default)]
    last_diagram: Option<PathBuf>,
    #[serde(default)]
    key_style: KeyStyle,
}

pub(crate) fn load_diagram(path: &Path) -> Result<Diagram, String> {
    let contents =
        fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let diagram: Diagram =
        serde_json::from_str(&contents).map_err(|error| format!("{}: {error}", path.display()))?;
    diagram
        .validate()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(diagram)
}

pub(crate) fn save_diagram(path: &Path, diagram: &Diagram) -> Result<(), String> {
    diagram.validate()?;
    serde_json::to_string_pretty(diagram)
        .map_err(|error| error.to_string())
        .and_then(|contents| fs::write(path, contents).map_err(|error| error.to_string()))
}

fn read_settings(settings_path: &Path) -> Result<Settings, String> {
    let contents = match fs::read_to_string(settings_path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Settings::default());
        }
        Err(error) => return Err(format!("{}: {error}", settings_path.display())),
    };
    let settings: Settings = serde_json::from_str(&contents)
        .map_err(|error| format!("{}: {error}", settings_path.display()))?;
    Ok(settings)
}

pub(crate) fn last_diagram(settings_path: &Path) -> Result<Option<PathBuf>, String> {
    Ok(read_settings(settings_path)?.last_diagram)
}

pub(crate) fn key_style(settings_path: &Path) -> Result<KeyStyle, String> {
    Ok(read_settings(settings_path)?.key_style)
}

pub(crate) fn remember_key_style(settings_path: &Path, style: KeyStyle) -> Result<(), String> {
    let mut settings = read_settings(settings_path)?;
    settings.key_style = style;
    write_settings(settings_path, &settings)
}

pub(crate) fn remember_diagram(settings_path: &Path, path: &Path) -> Result<(), String> {
    let absolute_path =
        fs::canonicalize(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut settings = read_settings(settings_path)?;
    settings.last_diagram = Some(absolute_path);
    write_settings(settings_path, &settings)
}

fn write_settings(settings_path: &Path, settings: &Settings) -> Result<(), String> {
    use std::io::Write;
    let contents = serde_json::to_string_pretty(settings).map_err(|error| error.to_string())?;
    let parent = settings_path
        .parent()
        .ok_or_else(|| format!("Invalid settings path: {}", settings_path.display()))?;
    fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| format!("{}: {error}", settings_path.display()))?;
    temp.write_all(contents.as_bytes())
        .and_then(|_| temp.flush())
        .map_err(|error| format!("{}: {error}", settings_path.display()))?;
    temp.persist(settings_path)
        .map_err(|error| format!("{}: {}", settings_path.display(), error.error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_style_defaults_and_preserves_last_diagram_in_both_save_orders() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.json");
        let diagram = dir.path().join("diagram.json");
        save_diagram(&diagram, &Diagram::new()).unwrap();
        assert_eq!(key_style(&settings).unwrap(), KeyStyle::Text);
        remember_key_style(&settings, KeyStyle::Icon).unwrap();
        assert!(last_diagram(&settings).unwrap().is_none());
        remember_diagram(&settings, &diagram).unwrap();
        assert_eq!(key_style(&settings).unwrap(), KeyStyle::Icon);
        let expected = fs::canonicalize(&diagram).unwrap();
        assert_eq!(last_diagram(&settings).unwrap(), Some(expected.clone()));
        remember_key_style(&settings, KeyStyle::Text).unwrap();
        assert_eq!(last_diagram(&settings).unwrap(), Some(expected));
        assert_eq!(key_style(&settings).unwrap(), KeyStyle::Text);
    }

    #[test]
    fn legacy_settings_default_to_text_and_invalid_settings_are_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, r#"{"last_diagram":"example.json"}"#).unwrap();
        assert_eq!(key_style(&path).unwrap(), KeyStyle::Text);
        assert_eq!(
            last_diagram(&path).unwrap(),
            Some(PathBuf::from("example.json"))
        );
        fs::write(&path, "invalid").unwrap();
        assert!(remember_key_style(&path, KeyStyle::Icon).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "invalid");
    }
}
