use super::*;
use crate::diagram::models::{DatabaseSource, Dbms};
use std::{collections::HashMap, io::Read, path::{Path, PathBuf}, sync::mpsc};

#[derive(Clone, Debug)]
pub struct FolderEntry {
    pub path: PathBuf,
    pub dbms: Option<Dbms>,
}

enum DirectoryState {
    Loading(mpsc::Receiver<Result<Vec<FolderEntry>, String>>),
    Ready(Vec<FolderEntry>),
    Failed(String),
}

type ImportResult = Result<(DatabaseSource, crate::import::ImportPreview), (Option<DatabaseSource>, String)>;

#[derive(Default)]
pub struct FolderExplorer {
    pub roots: Vec<PathBuf>,
    path_input: String,
    directories: HashMap<PathBuf, DirectoryState>,
    selected: Option<PathBuf>,
    import: Option<mpsc::Receiver<ImportResult>>,
}

/// Read one directory without following directory symlinks, which may form cycles.
pub fn read_directory(path: &Path, registry: &crate::dbms::Registry) -> Result<Vec<FolderEntry>, String> {
    let entries = std::fs::read_dir(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut result = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("{}: {error}", path.display()))?;
        let kind = entry.file_type().map_err(|error| format!("{}: {error}", entry.path().display()))?;
        if kind.is_dir() {
            result.push(FolderEntry { path: entry.path(), dbms: None });
        } else if kind.is_file() {
            let path = entry.path();
            let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
            if let Some(system) = registry.systems().find(|system| system.capabilities().file_extensions.iter().any(|known| known.eq_ignore_ascii_case(extension))) {
                let dbms = if extension.eq_ignore_ascii_case("db") {
                    let mut header = Vec::with_capacity(12);
                    let file = std::fs::File::open(&path).map_err(|error| format!("Could not inspect '{}': {error}", path.display()))?;
                    file.take(12).read_to_end(&mut header).map_err(|error| format!("Could not inspect '{}': {error}", path.display()))?;
                    if header.len() == 12 && &header[8..12] == b"DUCK" { Dbms::DuckDb } else { system.dbms() }
                } else {
                    system.dbms()
                };
                result.push(FolderEntry { path, dbms: Some(dbms) });
            }
        }
    }
    result.sort_by(|a, b| a.dbms.is_some().cmp(&b.dbms.is_some())
        .then_with(|| a.path.file_name().cmp(&b.path.file_name())));
    Ok(result)
}

fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy().trim_end_matches(['\\', '/']).eq_ignore_ascii_case(b.to_string_lossy().trim_end_matches(['\\', '/']))
    } else {
        a == b
    }
}

impl FolderExplorer {
    fn save_roots(&mut self, settings_path: &Path, roots: Vec<PathBuf>) -> Result<(), String> {
        let mut settings = crate::storage::read_settings(settings_path)?;
        settings.database_folders = roots.clone();
        crate::storage::write_settings(settings_path, &settings)?;
        self.roots = roots;
        Ok(())
    }

    fn add(&mut self, settings_path: &Path, path: PathBuf) -> Result<(), String> {
        if !path.is_absolute() {
            return Err("Enter an absolute local or network folder path.".into());
        }
        if self.roots.iter().any(|root| same_path(root, &path)) {
            return Err("That folder is already in the list.".into());
        }
        let mut roots = self.roots.clone();
        roots.push(path);
        self.save_roots(settings_path, roots)
    }

    fn draw_directory(&mut self, ui: &mut egui::Ui, path: &Path, registry: &std::sync::Arc<crate::dbms::Registry>, create: &mut Option<(Dbms, PathBuf)>) {
        if !self.directories.contains_key(path) {
            let path_owned = path.to_owned();
            let registry = registry.clone();
            let ctx = ui.ctx().clone();
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(read_directory(&path_owned, &registry));
                ctx.request_repaint();
            });
            self.directories.insert(path.to_owned(), DirectoryState::Loading(rx));
        }
        if let Some(DirectoryState::Loading(rx)) = self.directories.get(path) {
            let result = match rx.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => Some(Err("Folder reader stopped unexpectedly.".into())),
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.directories.insert(path.to_owned(), match result {
                    Ok(entries) => DirectoryState::Ready(entries),
                    Err(error) => DirectoryState::Failed(error),
                });
            }
        }
        let entries = match self.directories.get(path) {
            Some(DirectoryState::Loading(_)) => {
                ui.horizontal(|ui| { ui.spinner(); ui.small("Reading folder..."); });
                return;
            }
            Some(DirectoryState::Failed(error)) => {
                ui.colored_label(ui.visuals().error_fg_color, format!("Could not read folder: {error}"));
                ui.small("Right-click the folder and choose Refresh to retry.");
                return;
            }
            Some(DirectoryState::Ready(entries)) => entries.clone(),
            None => return,
        };
        if entries.is_empty() { ui.small("No folders or supported database files."); }
        for entry in entries {
            let name = entry.path.file_name().unwrap_or(entry.path.as_os_str()).to_string_lossy();
            if let Some(dbms) = entry.dbms {
                let response = ui.selectable_label(self.selected.as_ref() == Some(&entry.path), format!("{name} ({})", dbms.label()));
                if response.clicked() || response.secondary_clicked() { self.selected = Some(entry.path.clone()); }
                response.context_menu(|ui| {
                    if ui.button("Create diagram").clicked() {
                        *create = Some((dbms, entry.path.clone()));
                        ui.close();
                    }
                });
            } else {
                let header = egui::CollapsingHeader::new(name.as_ref())
                    .id_salt(("database_folder", &entry.path))
                    .show(ui, |ui| self.draw_directory(ui, &entry.path, registry, create));
                header.header_response.context_menu(|ui| {
                    if ui.button("Refresh").clicked() {
                        self.directories.retain(|path, _| !path.starts_with(&entry.path));
                        ui.close();
                    }
                });
            }
        }
    }
}

impl Editor {
    pub(super) fn poll_folder_import(&mut self) {
        let Some(worker) = &self.explorer.folders.import else { return };
        let result = match worker.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err((None, "Database file import worker stopped unexpectedly.".into())),
        };
        self.explorer.folders.import = None;
        match result {
            Ok((source, preview)) => {
                if self.database_preview.is_some() || self.import_preview.is_some() || self.server.connection_open || self.server.worker.is_some() {
                    self.error = Some("The database was read, but another import is open. Finish it and try again.".into());
                    return;
                }
                self.explorer.pending_source = Some(source);
                self.database_preview = Some(preview);
                self.database_preview_is_server = false;
                self.import_preview = None;
            }
            Err((Some(source), error)) if source.dbms() == Dbms::Access && super::import::requires_access_password(&error) => {
                self.request_access_password(source);
            }
            Err((_, error)) => self.error = Some(format!("Could not import database file: {error}")),
        }
    }

    pub(super) fn show_folder_explorer(&mut self, root: &mut egui::Ui) {
        let mut add = None;
        let mut remove = None;
        let mut create = None;
        let registry = self.registry.clone();
        let panel = egui::Panel::left("model_explorer")
            .default_size(self.explorer.width).min_size(160.0).show(root, |ui| {
                super::explorer::sidebar_tabs(ui, &mut self.explorer.sidebar_tab);
                ui.horizontal(|ui| {
                    ui.heading("Folder explorer");
                    if ui.button("<").on_hover_text("Collapse explorer").clicked() { self.explorer.open = false; }
                });
                if ui.button("Browse for folder...").clicked() {
                    add = rfd::FileDialog::new().pick_folder();
                }
                ui.label("Local or shared folder path:");
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 50.0).max(30.0);
                    ui.add_sized([width, 0.0], egui::TextEdit::singleline(&mut self.explorer.folders.path_input));
                    if ui.button("Add").clicked() {
                        add = Some(PathBuf::from(self.explorer.folders.path_input.trim()));
                    }
                });
                if self.explorer.folders.import.is_some() {
                    ui.horizontal(|ui| { ui.spinner(); ui.label("Reading database for diagram..."); });
                }
                ui.separator();
                egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                    if self.explorer.folders.roots.is_empty() { ui.label("Add a local folder or network share."); }
                    for path in self.explorer.folders.roots.clone() {
                        let header = egui::CollapsingHeader::new(path.display().to_string())
                            .id_salt(("database_folder_root", &path)).default_open(true)
                            .show(ui, |ui| self.explorer.folders.draw_directory(ui, &path, &registry, &mut create));
                        header.header_response.context_menu(|ui| {
                            if ui.button("Refresh").clicked() {
                                self.explorer.folders.directories.retain(|child, _| !child.starts_with(&path));
                                ui.close();
                            }
                            if ui.button("Remove folder").clicked() {
                                remove = Some(path.clone());
                                ui.close();
                            }
                        });
                    }
                });
            });
        self.explorer.width = panel.response.rect.width();
        if let Some(path) = add {
            let result = self.settings_path.as_ref().map_err(Clone::clone)
                .and_then(|settings| self.explorer.folders.add(settings, path));
            match result {
                Ok(()) => self.explorer.folders.path_input.clear(),
                Err(error) => self.error = Some(format!("Could not add folder: {error}")),
            }
        }
        if let Some(path) = remove {
            let roots = self.explorer.folders.roots.iter().filter(|root| *root != &path).cloned().collect();
            let result = self.settings_path.as_ref().map_err(Clone::clone)
                .and_then(|settings| self.explorer.folders.save_roots(settings, roots));
            match result {
                Ok(()) => {
                    self.explorer.folders.directories.retain(|child, _| !child.starts_with(&path));
                    if self.explorer.folders.selected.as_ref().is_some_and(|selected| selected.starts_with(&path)) {
                        self.explorer.folders.selected = None;
                    }
                }
                Err(error) => self.error = Some(format!("Could not remove folder: {error}")),
            }
        }
        if let Some((dbms, path)) = create {
            if self.explorer.folders.import.is_some() || self.server.worker.is_some() || self.database_preview.is_some()
                || self.import_preview.is_some() || self.server.connection_open {
                self.error = Some("Finish the current import or close the connection window before creating another diagram.".into());
                return;
            }
            if dbms == Dbms::Firebird && !super::import::confirm_firebird_file() {
                return;
            }
            let ctx = root.ctx().clone();
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let source = std::fs::canonicalize(&path)
                    .map_err(|error| format!("{}: {error}", path.display()))
                    .and_then(|path| registry.get(dbms).file_source(path).ok_or_else(|| format!("{} is not a file-based database.", dbms.label())));
                let result = match source {
                    Ok(source) => registry.read_source(&source, None)
                        .map(|preview| (source.clone(), preview))
                        .map_err(|error| (Some(source), error)),
                    Err(error) => Err((None, error)),
                };
                let _ = tx.send(result);
                ctx.request_repaint();
            });
            self.explorer.folders.import = Some(rx);
        }
    }
}
