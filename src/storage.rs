use crate::diagram::Diagram;
use serde::{Deserialize, Serialize};
pub use crate::index_folder_placement::IndexFolderPlacement;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyStyle {
    #[default]
    Text,
    Icon,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TypeMappingPreset {
    Us,
    #[default]
    International,
    Custom(String),
}

pub type TypeMappingProfiles = std::collections::BTreeMap<String, crate::physical_generation::TypeMappings>;

impl TypeMappingPreset {
    pub fn label(&self) -> &str {
        match self {
            Self::Us => "US",
            Self::International => "International",
            Self::Custom(name) => name,
        }
    }

    pub fn mappings(&self, profiles: &TypeMappingProfiles) -> Result<crate::physical_generation::TypeMappings, String> {
        match self {
            Self::Us => Ok([(crate::diagram::models::Dbms::SqlServer,
                [("TEXT".into(), "varchar(max)".into())].into_iter().collect())].into_iter().collect()),
            Self::International => Ok(Default::default()),
            Self::Custom(name) => profiles.get(name).cloned()
                .ok_or_else(|| format!("Native type mapping '{name}' no longer exists.")),
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub last_diagram: Option<PathBuf>,
    #[serde(default)]
    pub key_style: KeyStyle,
    #[serde(default)]
    pub index_folder_placement: IndexFolderPlacement,
    #[serde(default)]
    pub wrap_completion_names: bool,
    #[serde(default)]
    pub identifier_quoting: crate::ddl::identifier_quoting::IdentifierQuoting,
    #[serde(default)]
    pub restore_connections: bool,
    #[serde(default)]
    pub query_session: Option<QuerySession>,
    #[serde(default)]
    pub query_sessions: Vec<QuerySession>,
    #[serde(default)]
    pub workspace_layout: WorkspaceLayout,
    #[serde(default)]
    pub database_folders: Vec<PathBuf>,
    #[serde(default)]
    pub clipboard_history: ClipboardHistory,
    #[serde(default)]
    pub dbms_type_mappings: crate::physical_generation::TypeMappings,
    #[serde(default)]
    pub dbms_type_presets: std::collections::HashMap<crate::diagram::models::Dbms, TypeMappingPreset>,
    #[serde(default)]
    pub physical_model_mapping_preset: TypeMappingPreset,
    #[serde(default)]
    pub physical_model_use_size: Option<bool>,
    #[serde(default)]
    pub type_mapping_profiles: TypeMappingProfiles,
    #[serde(default)]
    pub type_mapping_profiles_initialized: bool,
    #[serde(default)]
    pub dbms_creation_options: std::collections::HashMap<crate::diagram::models::Dbms, crate::dbms::DatabaseCreationOptions>,
}

pub fn save_physical_model_mapping_preset(path: &Path, preset: TypeMappingPreset) -> Result<(), String> {
    let mut settings = read_settings(path)?;
    preset.mappings(&settings.type_mapping_profiles)?;
    settings.physical_model_mapping_preset = preset;
    write_settings(path, &settings)
}

pub fn save_physical_model_use_size(path: &Path, use_size: bool) -> Result<(), String> {
    let mut settings = read_settings(path)?;
    settings.physical_model_use_size = Some(use_size);
    write_settings(path, &settings)
}

pub fn save_type_mapping_profiles(path: &Path, profiles: TypeMappingProfiles) -> Result<(), String> {
    let mut settings = read_settings(path)?;
    settings.type_mapping_profiles = profiles;
    settings.type_mapping_profiles_initialized = true;
    write_settings(path, &settings)
}

pub fn delete_type_mapping_profile(path: &Path, name: &str) -> Result<(), String> {
    let mut settings = read_settings(path)?;
    if settings.type_mapping_profiles.remove(name).is_none() {
        return Err(format!("Native type mapping '{name}' no longer exists."));
    }
    if settings.physical_model_mapping_preset == TypeMappingPreset::Custom(name.to_owned()) {
        settings.physical_model_mapping_preset = TypeMappingPreset::International;
    }
    settings.type_mapping_profiles_initialized = true;
    write_settings(path, &settings)
}

pub fn save_dbms_creation_options(
    path: &Path,
    options: std::collections::HashMap<crate::diagram::models::Dbms, crate::dbms::DatabaseCreationOptions>,
) -> Result<(), String> {
    let mut settings = read_settings(path)?;
    settings.dbms_creation_options = options;
    write_settings(path, &settings)
}

pub fn save_dbms_type_mappings(path: &Path, mappings: crate::physical_generation::TypeMappings) -> Result<(), String> {
    let mut settings = read_settings(path)?;
    settings.dbms_type_mappings = mappings;
    write_settings(path, &settings)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardHistory {
    pub entries: Vec<ClipboardEntry>,
    pub selected: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardEntry {
    pub text: String,
    pub pinned: bool,
    #[serde(default)]
    pub summary: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum DesignView {
    #[default]
    Logical,
    Columnar,
    Grid,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceLayout {
    pub explorer_open: bool,
    pub explorer_width: f32,
    pub design_view: Option<DesignView>,
    pub open_design_tabs: [bool; 3],
    pub open_physical_tabs: Vec<(usize, usize)>,
    pub active_physical_tab: Option<(usize, usize)>,
    pub open_physical_columnar_tabs: Vec<(usize, usize)>,
    pub active_physical_columnar_tab: Option<(usize, usize)>,
}

impl Default for WorkspaceLayout {
    fn default() -> Self {
        Self { explorer_open: true, explorer_width: 260.0, design_view: Some(DesignView::Logical), open_design_tabs: [true; 3], open_physical_tabs: Vec::new(), active_physical_tab: None, open_physical_columnar_tabs: Vec::new(), active_physical_columnar_tab: None }
    }
}

pub fn workspace_layout(path: &Path) -> Result<WorkspaceLayout, String> {
    Ok(read_settings(path)?.workspace_layout)
}

pub fn set_index_folder_placement(path: &Path, placement: IndexFolderPlacement) -> Result<(), String> {
    let mut settings = read_settings(path)?;
    settings.index_folder_placement = placement;
    write_settings(path, &settings)
}

pub fn save_workspace_layout(path: &Path, layout: WorkspaceLayout) -> Result<(), String> {
    let mut settings = read_settings(path)?;
    settings.workspace_layout = layout;
    write_settings(path, &settings)
}

pub fn save_workspace_and_clipboard(
    path: &Path, layout: WorkspaceLayout, clipboard_history: ClipboardHistory,
) -> Result<(), String> {
    let mut settings = read_settings(path)?;
    settings.workspace_layout = layout;
    settings.clipboard_history = clipboard_history;
    write_settings(path, &settings)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QuerySession {
    pub diagram: PathBuf,
    pub tabs: Vec<SavedQuery>,
    pub active: Option<usize>,
    #[serde(default)]
    pub connections: Vec<SavedConnection>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedConnection {
    pub model: usize,
    pub source: crate::diagram::models::DatabaseSource,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedQuery {
    pub model: usize,
    pub source: Option<crate::diagram::models::DatabaseSource>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub dbms: Option<crate::diagram::models::Dbms>,
    pub sql: String,
    #[serde(default = "default_output_height")]
    pub output_height: f32,
    #[serde(default = "default_query_zoom")]
    pub zoom_percent: u32,
    #[serde(default)]
    pub messages: bool,
}

pub fn default_output_height() -> f32 { 220.0 }
pub fn default_query_zoom() -> u32 { 100 }

pub fn connection_session(path: &Path) -> Result<(bool, Option<QuerySession>), String> {
    let settings = read_settings(path)?;
    Ok((settings.restore_connections, settings.query_session))
}

pub fn set_restore_connections(path: &Path, enabled: bool) -> Result<(), String> {
    let mut settings = read_settings(path)?;
    settings.restore_connections = enabled;
    if !enabled {
        settings.query_session = None;
        settings.query_sessions.clear();
    }
    write_settings(path, &settings)
}

pub fn save_query_session(path: &Path, session: QuerySession) -> Result<(), String> {
    let mut settings = read_settings(path)?;
    if settings.restore_connections {
        if let Some(previous) = settings.query_session.take() {
            if !settings.query_sessions.iter().any(|entry| entry.diagram == previous.diagram) {
                settings.query_sessions.push(previous);
            }
        }
        settings.query_sessions.retain(|entry| entry.diagram != session.diagram);
        settings.query_sessions.push(session);
        write_settings(path, &settings)?;
    } else {
        return Err("Query session restoration is disabled in settings.".into());
    }
    Ok(())
}

pub fn query_session_for_diagram(path: &Path, diagram: &Path) -> Result<Option<QuerySession>, String> {
    let settings = read_settings(path)?;
    if !settings.restore_connections {
        return Ok(None);
    }
    let diagram = fs::canonicalize(diagram).map_err(|error| format!("{}: {error}", diagram.display()))?;
    Ok(settings.query_sessions.into_iter().find(|session| session.diagram == diagram)
        .or_else(|| settings.query_session.filter(|session| session.diagram == diagram)))
}

pub fn load_diagram(path: &Path) -> Result<Diagram, String> {
    let contents =
        fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let value: serde_json::Value =
        serde_json::from_str(&contents).map_err(|error| format!("{}: {error}", path.display()))?;
    let value = crate::file_version::migrate(value, path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let diagram: Diagram =
        serde_json::from_value(value).map_err(|error| format!("{}: {error}", path.display()))?;
    diagram
        .validate()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(diagram)
}

pub fn save_diagram(path: &Path, diagram: &Diagram) -> Result<(), String> {
    diagram.validate()?;
    crate::file_version::encode(diagram)
        .and_then(|contents| fs::write(path, contents).map_err(|error| error.to_string()))
}

pub fn read_settings(settings_path: &Path) -> Result<Settings, String> {
    let contents = match fs::read_to_string(settings_path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Settings::default());
        }
        Err(error) => return Err(format!("{}: {error}", settings_path.display())),
    };
    let mut settings: Settings = serde_json::from_str(&contents)
        .map_err(|error| format!("{}: {error}", settings_path.display()))?;
    if !settings.type_mapping_profiles_initialized {
        if !settings.dbms_type_mappings.is_empty() && settings.type_mapping_profiles.is_empty() {
            settings.type_mapping_profiles.insert("User default".into(), settings.dbms_type_mappings.clone());
        }
        if !settings.type_mapping_profiles.is_empty() {
            settings.type_mapping_profiles_initialized = true;
        }
    }
    Ok(settings)
}

pub fn last_diagram(settings_path: &Path) -> Result<Option<PathBuf>, String> {
    Ok(read_settings(settings_path)?.last_diagram)
}

pub fn key_style(settings_path: &Path) -> Result<KeyStyle, String> {
    Ok(read_settings(settings_path)?.key_style)
}

pub fn wrap_completion_names(settings_path: &Path) -> Result<bool, String> {
    Ok(read_settings(settings_path)?.wrap_completion_names)
}

pub fn set_identifier_quoting(path: &Path, quoting: crate::ddl::identifier_quoting::IdentifierQuoting) -> Result<(), String> {
    let mut settings = read_settings(path)?;
    settings.identifier_quoting = quoting;
    write_settings(path, &settings)
}

pub fn set_wrap_completion_names(path: &Path, enabled: bool) -> Result<(), String> {
    let mut settings = read_settings(path)?;
    settings.wrap_completion_names = enabled;
    write_settings(path, &settings)
}

pub fn remember_key_style(settings_path: &Path, style: KeyStyle) -> Result<(), String> {
    let mut settings = read_settings(settings_path)?;
    settings.key_style = style;
    write_settings(settings_path, &settings)
}

pub fn remember_diagram(settings_path: &Path, path: &Path) -> Result<(), String> {
    let absolute_path =
        fs::canonicalize(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut settings = read_settings(settings_path)?;
    settings.last_diagram = Some(absolute_path);
    write_settings(settings_path, &settings)
}

pub fn clear_last_diagram(settings_path: &Path) -> Result<(), String> {
    let mut settings = read_settings(settings_path)?;
    settings.last_diagram = None;
    write_settings(settings_path, &settings)
}

pub fn write_settings(settings_path: &Path, settings: &Settings) -> Result<(), String> {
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
