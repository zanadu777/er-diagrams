use super::*;
use crate::diagram::models::Dbms;
use crate::vault::{Profile, Vault};
use std::{path::PathBuf, sync::mpsc};
use zeroize::{Zeroize, Zeroizing};

fn password_field(ui: &mut egui::Ui, value: &mut String, visible: &mut bool) -> egui::Response {
    ui.horizontal(|ui| {
        let button_size = egui::vec2(28.0, ui.spacing().interact_size.y);
        let width = (ui.available_width() - button_size.x - ui.spacing().item_spacing.x).max(40.0);
        let edit = ui.add(egui::TextEdit::singleline(value).password(!*visible).desired_width(width));
        let button = ui.add(egui::Button::new("").min_size(button_size))
            .on_hover_text(if *visible { "Hide password" } else { "Show password" });
        if button.clicked() {
            *visible = !*visible;
        }
        let center = button.rect.center();
        let stroke = egui::Stroke::new(1.3, ui.visuals().widgets.inactive.fg_stroke.color);
        let points = [
            center + egui::vec2(-8.0, 0.0), center + egui::vec2(-4.0, -4.0),
            center + egui::vec2(0.0, -5.0), center + egui::vec2(4.0, -4.0),
            center + egui::vec2(8.0, 0.0), center + egui::vec2(4.0, 4.0),
            center + egui::vec2(0.0, 5.0), center + egui::vec2(-4.0, 4.0),
            center + egui::vec2(-8.0, 0.0),
        ];
        ui.painter().add(egui::Shape::line(points.to_vec(), stroke));
        ui.painter().circle_filled(center, 2.0, stroke.color);
        if !*visible {
            ui.painter().line_segment([center + egui::vec2(-7.0, 7.0), center + egui::vec2(7.0, -7.0)], stroke);
        }
        edit
    }).inner
}

fn same_profile_name(a: &Profile, b: &Profile) -> bool {
    a.dbms == b.dbms && a.name.trim().eq_ignore_ascii_case(b.name.trim())
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsPage {
    #[default]
    Credentials,
    Appearance,
    QueryEditor,
}

pub struct ServerState {
    pub worker_source: Option<crate::diagram::models::DatabaseSource>,
    pub settings_open: bool,
    pub connection_open: bool,
    pub settings_page: SettingsPage,
    pub initialized: bool,
    pub vault_status: Option<(PathBuf, bool)>,
    pub vault: Option<Vault>,
    pub master: Zeroizing<String>,
    pub confirmation: Zeroizing<String>,
    pub profile: Profile,
    pub pending_save: bool,
    pub auto_unlock_on_open: bool,
    pub saved_notice: bool,
    pub worker: Option<mpsc::Receiver<Result<crate::import::ImportPreview, String>>>,
    pub database_worker: Option<mpsc::Receiver<Result<Vec<String>, String>>>,
    pub databases: Vec<String>,
    database_discovery_key: Option<DiscoveryKey>,
    database_discovery_message: Option<String>,
    master_visible: bool,
    confirmation_visible: bool,
    password_visible: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct DiscoveryKey {
    dbms: crate::diagram::models::Dbms,
    host: String,
    port: String,
    database: String,
    namespace: String,
    username: String,
    windows_auth: bool,
    ca_file: String,
    trust_server_certificate: bool,
    ssl_mode: crate::diagram::models::PgSslMode,
}

impl DiscoveryKey {
    fn from_profile(profile: &Profile) -> Self {
        Self {
            dbms: profile.dbms, host: profile.host.clone(), port: profile.port.clone(),
            database: profile.database.clone(), username: profile.username.clone(), windows_auth: profile.windows_auth,
            namespace: profile.namespace.clone(),
            ca_file: profile.ca_file.clone(), trust_server_certificate: profile.trust_server_certificate,
            ssl_mode: profile.ssl_mode,
        }
    }

    fn same_server(&self, profile: &Profile) -> bool {
        let mut current = Self::from_profile(profile);
        current.database.clone_from(&self.database);
        *self == current
    }
}

impl Default for ServerState {
    fn default() -> Self {
        Self {
            worker_source: None,
            settings_open: false,
            connection_open: false,
            settings_page: SettingsPage::default(),
            initialized: false,
            vault_status: None,
            vault: None,
            master: Zeroizing::new(String::new()),
            confirmation: Zeroizing::new(String::new()),
            profile: Profile::default(),
            pending_save: false,
            auto_unlock_on_open: false,
            saved_notice: false,
            worker: None,
            database_worker: None,
            databases: Vec::new(),
            database_discovery_key: None,
            database_discovery_message: None,
            master_visible: false,
            confirmation_visible: false,
            password_visible: false,
        }
    }
}

impl ServerState {
    pub(super) fn start_import(
        worker: &mut Option<mpsc::Receiver<Result<crate::import::ImportPreview, String>>>,
        worker_source: &mut Option<crate::diagram::models::DatabaseSource>,
        profile: Profile,
        registry: std::sync::Arc<crate::dbms::Registry>,
        ctx: &egui::Context,
    ) {
        let validation = match profile.dbms {
            Dbms::LibSql => crate::dbms::libsql::validate_profile(&profile),
            Dbms::TursoRemote => crate::dbms::turso_remote::validate_profile(&profile),
            Dbms::SurrealDb => crate::dbms::surrealdb::validate_profile(&profile),
            _ => Ok(()),
        };
        if let Err(error) = validation {
            let (tx, rx) = mpsc::channel();
            let _ = tx.send(Err(error));
            *worker_source = None;
            *worker = Some(rx);
            ctx.request_repaint();
            return;
        }
        *worker_source = Some(crate::diagram::models::DatabaseSource::from_profile(&profile));
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = registry.import_profile(&profile);
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        *worker = Some(rx);
    }

    fn remember_database(&mut self, source: &crate::diagram::models::DatabaseSource, path: &std::path::Path) -> Result<(), String> {
        let Some(target) = source.connection_profile() else { return Ok(()) };
        let Some(vault) = self.vault.as_mut() else { return Ok(()) };
        let Some(index) = vault.profiles.iter().position(|saved|
            saved.dbms == target.dbms && saved.name.trim().eq_ignore_ascii_case(target.name.trim())
                && saved.host.eq_ignore_ascii_case(&target.host) && saved.port == target.port
                && (target.dbms != Dbms::SurrealDb || saved.namespace == target.namespace)
        ) else { return Ok(()) };
        let database = target.database.trim();
        if database.is_empty() || vault.profiles[index].database == database
            || vault.profiles[index].databases.iter().any(|name| name == database) {
            return Ok(());
        }
        vault.profiles[index].databases.push(database.to_owned());
        if let Err(error) = vault.save(path) {
            vault.profiles[index].databases.pop();
            return Err(error);
        }
        Ok(())
    }

    pub fn cancel_connection(&mut self) {
        self.worker = None;
        self.database_worker = None;
        self.database_discovery_key = None;
        self.database_discovery_message = None;
        self.databases.clear();
        self.worker_source = None;
        self.connection_open = false;
        self.profile = Profile::default();
        self.pending_save = false;
        self.saved_notice = false;
        self.password_visible = false;
        if !self.settings_open {
            self.clear_vault_input();
        }
    }

    pub fn clear_vault_input(&mut self) {
        self.master.zeroize();
        self.confirmation.zeroize();
        self.master_visible = false;
        self.confirmation_visible = false;
        self.auto_unlock_on_open = false;
    }

    pub fn open_vault(&mut self, path: &std::path::Path, exists: bool) -> Result<(), String> {
        let result = if exists {
            Vault::unlock(path, Some(&self.master)).and_then(|mut vault| {
                if self.auto_unlock_on_open && !vault.auto_enabled() {
                    vault.save_auto(path, true)?;
                }
                Ok(vault)
            })
        } else if self.master.len() < 12 {
            Err("Use a master password of at least 12 bytes.".into())
        } else if *self.master != *self.confirmation {
            Err("Master passwords do not match.".into())
        } else {
            Vault::create(&self.master).and_then(|mut vault| {
                if self.auto_unlock_on_open {
                    vault.set_auto(true)?;
                }
                vault.save(path)?;
                Ok(vault)
            })
        };
        self.clear_vault_input();
        self.vault = Some(result?);
        self.vault_status = Some((path.to_owned(), true));
        if self.pending_save {
            self.pending_save = false;
            self.save_profile(path)?;
        }
        Ok(())
    }

    pub fn set_dbms(&mut self, system: &dyn crate::dbms::DatabaseSystem) {
        let dbms = system.dbms();
        let profile = &mut self.profile;
        if profile.dbms != dbms {
            self.password_visible = false;
            if profile.port.trim().is_empty() || profile.port.trim() == profile.dbms.default_port() {
                profile.port = dbms.default_port().into();
            }
            profile.dbms = dbms;
            if matches!(dbms, Dbms::LibSql | Dbms::TursoRemote | Dbms::SurrealDb) {
                profile.port = dbms.default_port().into();
            }
            if !system.ssl_modes().contains(&profile.ssl_mode) {
                profile.ssl_mode = system.default_ssl_mode();
            }
        }
        if !system.capabilities().integrated_auth {
            profile.windows_auth = false;
        }
    }

    pub fn save_profile(&mut self, path: &std::path::Path) -> Result<(), String> {
        self.saved_notice = false;
        if self.profile.dbms == Dbms::LibSql {
            crate::dbms::libsql::validate_profile(&self.profile)?;
        } else if self.profile.dbms == Dbms::TursoRemote {
            crate::dbms::turso_remote::validate_profile(&self.profile)?;
        } else if self.profile.dbms == Dbms::SurrealDb {
            crate::dbms::surrealdb::validate_profile(&self.profile)?;
        }
        let name = self.profile.name.trim();
        if name.is_empty() {
            return Err("Enter a connection name.".into());
        }
        let vault = self
            .vault
            .as_mut()
            .ok_or("Unlock the credentials vault first.")?;
        let mut profile = self.profile.clone();
        profile.name = name.to_owned();
        let mut updated = vault.profiles.clone();
        if let Some(existing) = updated
            .iter_mut()
            .find(|p| same_profile_name(p, &profile))
        {
            if existing.dbms == profile.dbms && existing.host.eq_ignore_ascii_case(&profile.host) && existing.port == profile.port && (profile.dbms != Dbms::SurrealDb || existing.namespace == profile.namespace) {
                for database in &existing.databases {
                    if !profile.databases.contains(database) {
                        profile.databases.push(database.clone());
                    }
                }
                if !existing.database.trim().is_empty() && !profile.databases.contains(&existing.database) {
                    profile.databases.push(existing.database.clone());
                }
            }
            if !profile.database.trim().is_empty() && !profile.databases.contains(&profile.database) {
                profile.databases.push(profile.database.clone());
            }
            *existing = profile;
        } else {
            if !profile.database.trim().is_empty() && !profile.databases.contains(&profile.database) {
                profile.databases.push(profile.database.clone());
            }
            updated.push(profile);
        }
        let old = std::mem::replace(&mut vault.profiles, updated);
        if let Err(error) = vault.save(path) {
            vault.profiles = old;
            return Err(error);
        }
        self.profile.name = name.to_owned();
        self.saved_notice = true;
        Ok(())
    }

    pub fn request_save(&mut self, path: &std::path::Path) -> Result<(), String> {
        if self.profile.name.trim().is_empty() {
            return Err("Enter a connection name.".into());
        }
        if self.vault.is_none() {
            self.pending_save = true;
            self.saved_notice = false;
            Ok(())
        } else {
            self.save_profile(path)
        }
    }

    pub fn credentials_ui(
        &mut self,
        ui: &mut egui::Ui,
        path: &std::path::Path,
        exists: bool,
    ) -> Result<(), String> {
        let mut result = Ok(());
        if let Some(vault) = &mut self.vault {
            ui.label("Vault unlocked");
            let mut auto = vault.auto_enabled();
            if ui
                .checkbox(&mut auto, "Automatically unlock for this Windows account")
                .changed()
            {
                result = vault.save_auto(path, auto);
            }
            ui.label("Automatic unlock lets programs running as your Windows user access saved credentials.");
            if ui.button("Lock vault").clicked() {
                self.vault = None;
                self.profile = Profile::default();
                self.pending_save = false;
                self.saved_notice = false;
                self.clear_vault_input();
            }
        } else {
            ui.label(if exists {
                "Vault locked"
            } else {
                "Create a credentials vault"
            });
            ui.label("Master password:");
            password_field(ui, &mut self.master, &mut self.master_visible);
            if !exists {
                ui.label("Use at least 12 bytes; the master password cannot be recovered.");
                ui.label("Confirm master password:");
                password_field(ui, &mut self.confirmation, &mut self.confirmation_visible);
            }
            #[cfg(windows)]
            {
                ui.checkbox(
                    &mut self.auto_unlock_on_open,
                    "Automatically unlock for this Windows account",
                );
                ui.label("Automatic unlock lets programs running as your Windows user access saved credentials.");
            }
            if ui
                .button(if exists { "Unlock" } else { "Create vault" })
                .clicked()
            {
                result = self.open_vault(path, exists);
            }
        }
        result
    }
}

impl Editor {
    pub fn saved_database_sources(
        &mut self,
    ) -> Result<Vec<crate::diagram::models::DatabaseSource>, String> {
        let path = self.vault_path()?;
        self.initialize_vault(&path);
        let vault = self.server.vault.as_ref().ok_or(
            "Unlock the credentials vault in Settings to choose a saved connection.",
        )?;
        let mut sources = Vec::new();
        for profile in &vault.profiles {
            let mut databases = profile.databases.clone();
            if !profile.database.trim().is_empty() && !databases.contains(&profile.database) {
                databases.push(profile.database.clone());
            }
            for database in databases {
                if database.trim().is_empty() { continue; }
                let mut selected = profile.clone();
                selected.database = database;
                sources.push(crate::diagram::models::DatabaseSource::from_profile(&selected));
            }
        }
        Ok(sources)
    }

    pub fn explorer_connection(
        &mut self,
        source: &crate::diagram::models::DatabaseSource,
    ) -> Result<Profile, String> {
        let target = source.connection_profile().ok_or("Not a database server source.")?;
        let dbms = target.dbms;
        let mut profile = Profile::default();
        if !target.windows_auth {
            let path = self.vault_path()?;
            self.initialize_vault(&path);
            let vault = self.server.vault.as_ref().ok_or(
                "Unlock the credentials vault in File > Settings > Security / Credentials, then try again.",
            )?;
            let mut candidates = vault.profiles.iter().filter(|saved| {
                saved.dbms == dbms && !saved.windows_auth && saved.host.eq_ignore_ascii_case(&target.host)
                    && saved.port == target.port
                    && (dbms != Dbms::SurrealDb || saved.namespace == target.namespace)
                    && (target.name.is_empty() || saved.name.trim().eq_ignore_ascii_case(&target.name))
            });
            let first = candidates.next().ok_or_else(|| format!(
                "Save a matching {0} server connection (same name, host and port) in Import > {0}, then try again.",
                dbms.label()
            ))?;
            if candidates.next().is_some() {
                return Err("Multiple saved server connections match this database; choose a uniquely named connection.".into());
            }
            profile = first.clone();
        }
        profile.dbms = dbms;
        profile.host.clone_from(&target.host);
        profile.port.clone_from(&target.port);
        profile.database.clone_from(&target.database);
        profile.namespace.clone_from(&target.namespace);
        profile.windows_auth = target.windows_auth;
        profile.ca_file.clone_from(&target.ca_file);
        profile.trust_server_certificate = target.trust_server_certificate;
        if self.registry.get(dbms).capabilities().ssl_modes {
            profile.ssl_mode = target.ssl_mode;
        }

        Ok(profile)
    }

    pub fn vault_path(&self) -> Result<PathBuf, String> {
        let settings = self.settings_path.as_ref().map_err(Clone::clone)?;
        Ok(settings
            .parent()
            .ok_or("Invalid settings directory.")?
            .join("credentials.vault"))
    }

    pub fn initialize_vault(&mut self, path: &std::path::Path) {
        if self.server.initialized {
            return;
        }
        self.server.initialized = true;
        match path.try_exists() {
            Ok(false) => return,
            Ok(true) => {}
            Err(error) => {
                self.error = Some(format!("Could not check credentials vault: {error}"));
                return;
            }
        }
        match Vault::auto_is_enabled(path) {
            Ok(true) => match Vault::unlock(path, None) {
                Ok(vault) => self.server.vault = Some(vault),
                Err(error) => {
                    self.error = Some(format!(
                        "Could not automatically unlock credentials: {error}"
                    ))
                }
            },
            Ok(false) => {}
            Err(error) => self.error = Some(format!("Could not read credentials vault: {error}")),
        }
    }

    pub fn show_server_windows(&mut self, ctx: &egui::Context) {
        if !self.server.settings_open
            && !self.server.connection_open
            && self.server.worker.is_none()
        {
            self.server.vault_status = None;
            return;
        }
        let path = match self.vault_path() {
            Ok(path) => path,
            Err(error) => {
                self.error = Some(error);
                self.server.settings_open = false;
                self.server.connection_open = false;
                self.server.profile = Profile::default();
                return;
            }
        };
        let vault_exists = match self.server.vault_status.as_ref().filter(|(saved, _)| saved == &path) {
            Some((_, exists)) => Ok(*exists),
            None => path.try_exists(),
        };
        let vault_exists = match vault_exists {
            Ok(exists) => {
                self.server.vault_status = Some((path.clone(), exists));
                exists
            }
            Err(error) => {
                self.error = Some(format!("Could not check credentials vault: {error}"));
                self.server.settings_open = false;
                self.server.cancel_connection();
                return;
            }
        };
        self.initialize_vault(&path);
        if self.server.database_discovery_key.as_ref().is_some_and(|key| !key.same_server(&self.server.profile)) {
            self.server.database_worker = None;
            self.server.database_discovery_key = None;
            self.server.database_discovery_message = None;
            self.server.databases.clear();
        }
        let mut show_discovery_result = false;
        if let Some(worker) = &self.server.database_worker {
            match worker.try_recv() {
                Ok(Ok(databases)) => {
                    self.server.database_discovery_message = Some(if self.server.profile.dbms == Dbms::Firebird {
                        "Connected. The list contains configured database paths or aliases only.".into()
                    } else if databases.is_empty() {
                        "No databases are visible to this login.".into()
                    } else {
                        format!("Found {} databases. Choose one below.", databases.len())
                    });
                    self.server.databases = databases;
                    self.server.database_worker = None;
                    show_discovery_result = true;
                }
                Ok(Err(error)) => {
                    let message = format!("Could not list databases: {error}. You can still enter a database name manually.");
                    self.server.database_discovery_message = Some(message.clone());
                    self.error = Some(message);
                    self.server.database_worker = None;
                    show_discovery_result = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let message = "Database discovery worker stopped unexpectedly.".to_owned();
                    self.server.database_discovery_message = Some(message.clone());
                    self.error = Some(message);
                    self.server.database_worker = None;
                    show_discovery_result = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(worker) = &self.server.worker {
            match worker.try_recv() {
                Ok(Ok(preview)) => {
                    if let Some(source) = self.server.worker_source.clone() {
                        if let Err(error) = self.server.remember_database(&source, &path) {
                            self.error = Some(format!("The database was imported, but could not be saved under its server: {error}"));
                        }
                    }
                    self.explorer.pending_source = self.server.worker_source.take();
                    self.database_preview = Some(preview);
                    self.import_preview = None;
                    self.database_preview_is_server = true;
                    self.server.connection_open = false;
                    self.server.worker = None;
                    self.server.password_visible = false;
                    self.server.pending_save = false;
                    if !self.server.settings_open {
                        self.server.clear_vault_input();
                    }
                }
                Ok(Err(error)) => {
                    let error = if let Some(source) = &self.server.worker_source {
                        self.log_database_error("database-import", source, &error)
                    } else { error };
                    let label = self.server.worker_source.as_ref().map_or("database", |source| source.dbms().label());
                    self.error = Some(format!("Could not import {label}: {error}"));
                    self.server.worker = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let mut error = "Database import worker stopped unexpectedly.".to_owned();
                    if let Some(source) = &self.server.worker_source {
                        error = self.log_database_error("database-import", source, &error);
                    }
                    self.error = Some(error);
                    self.server.worker = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.server.settings_open {
            let mut open = true;
            egui::Window::new("Settings").open(&mut open).default_size([700.0, 420.0])
                .collapsible(false).resizable(true).show(ctx, |ui| {
                    ui.columns(2, |panels| {
                        panels[0].selectable_value(&mut self.server.settings_page, SettingsPage::Appearance, "Appearance");
                        panels[0].selectable_value(&mut self.server.settings_page, SettingsPage::Credentials, "Security / Credentials");
                        panels[0].selectable_value(&mut self.server.settings_page, SettingsPage::QueryEditor, "Query Editor");
                        let ui = &mut panels[1];
                        if self.server.settings_page == SettingsPage::Appearance {
                            ui.heading("Appearance");
                            ui.label("Key style:");
                            let mut style = self.key_style;
                            ui.radio_value(&mut style, crate::storage::KeyStyle::Text, "Text");
                            ui.radio_value(&mut style, crate::storage::KeyStyle::Icon, "Icon");
                            ui.label("Text: PK / FK. Icon: vertical gold primary key, horizontal blue foreign key; both for PK/FK.");
                            if style != self.key_style {
                                let result = self.settings_path.as_ref().map_err(Clone::clone)
                                    .and_then(|path| crate::storage::remember_key_style(path, style));
                                match result {
                                    Ok(()) => self.key_style = style,
                                    Err(error) => self.error = Some(format!("Could not save key style: {error}")),
                                }
                            }
                            ui.separator();
                            ui.label("Index folders in Model explorer:");
                            let mut placement = self.index_folder_placement;
                            use crate::storage::IndexFolderPlacement;
                            ui.radio_value(&mut placement, IndexFolderPlacement::Both, "Both locations (default)");
                            ui.radio_value(&mut placement, IndexFolderPlacement::UnderTables, "Under each table");
                            ui.radio_value(&mut placement, IndexFolderPlacement::BesideTables, "Beside Tables and Views");
                            if placement != self.index_folder_placement {
                                let result = self.settings_path.as_ref().map_err(Clone::clone)
                                    .and_then(|path| crate::storage::set_index_folder_placement(path, placement));
                                match result {
                                    Ok(()) => self.index_folder_placement = placement,
                                    Err(error) => self.error = Some(format!("Could not save index folder placement: {error}")),
                                }
                            }
                            return;
                        }
                        if self.server.settings_page == SettingsPage::QueryEditor {
                            ui.heading("Query Editor");
                            ui.label("Identifier quoting (display and generated SQL):");
                            let mut quoting = self.identifier_quoting;
                            ui.radio_value(&mut quoting, crate::ddl::identifier_quoting::IdentifierQuoting::WhenNeeded, "Only when needed (default)");
                            ui.radio_value(&mut quoting, crate::ddl::identifier_quoting::IdentifierQuoting::Always, "Always quote identifiers");
                            if quoting != self.identifier_quoting {
                                let result = self.settings_path.as_ref().map_err(Clone::clone)
                                    .and_then(|path| crate::storage::set_identifier_quoting(path, quoting));
                                match result {
                                    Ok(()) => self.identifier_quoting = quoting,
                                    Err(error) => self.error = Some(format!("Could not save identifier quoting: {error}")),
                                }
                            }
                            ui.label("Spaces, reserved words and special characters always require quoting. Existing query text is not changed.");
                            ui.separator();
                            let mut wrap = self.wrap_completion_names;
                            if ui.checkbox(&mut wrap, "Wrap names in brackets on autocomplete").changed() {
                                let result = self.settings_path.as_ref().map_err(Clone::clone)
                                    .and_then(|path| crate::storage::set_wrap_completion_names(path, wrap));
                                match result {
                                    Ok(()) => self.wrap_completion_names = wrap,
                                    Err(error) => self.error = Some(format!("Could not save query editor setting: {error}")),
                                }
                            }
                            ui.label("Names requiring brackets are always wrapped.");
                            return;
                        }
                        ui.heading("Credentials");
                        ui.label("The encrypted vault is stored in this application's settings directory.");
                        let mut restore = self.restore_connections;
                        if ui.checkbox(&mut restore, "Restore connections and query tabs on startup").changed() {
                            let result = self.settings_path.as_ref().map_err(Clone::clone)
                                .and_then(|path| crate::storage::set_restore_connections(path, restore));
                            match result {
                                Ok(()) => self.restore_connections = restore,
                                Err(error) => self.error = Some(format!("Could not save restore setting: {error}")),
                            }
                        }
                        ui.label("Query text is stored unencrypted in local settings. Credentials stay in the vault. Open transactions and results are not restored.");
                        ui.label("SQL authentication requires the vault to be unlocked, or Windows automatic unlock enabled.");
                        if let Err(error) = self.server.credentials_ui(ui, &path, vault_exists) {
                            self.error = Some(error);
                        }
                    });
                });
            self.server.settings_open = open;
            if !open {
                self.server.master_visible = false;
                self.server.confirmation_visible = false;
                if !self.server.connection_open {
                    self.server.clear_vault_input();
                }
            }
        }
        if self.server.vault.is_none() {
            self.explorer.server_discovery.clear();
            self.explorer.server_database_selection = None;
        }
        if self.server.connection_open {
            let mut open = true;
            let title = format!("Connect to {}", self.server.profile.dbms.label());
            egui::Window::new(title).id(egui::Id::unique("server_connection_window")).open(&mut open)
                .default_size([600.0, 750.0]).collapsible(false).resizable(true).show(ctx, |ui| {
                  egui::ScrollArea::vertical().max_height(650.0).show(ui, |ui| {
                    if let Some(vault) = &self.server.vault {
                        let selected_name = vault.profiles.iter()
                            .find(|saved| same_profile_name(saved, &self.server.profile))
                            .map(|saved| saved.name.as_str())
                            .unwrap_or("Choose a server");
                        egui::ComboBox::from_label("Saved servers")
                            .selected_text(selected_name)
                            .show_ui(ui, |ui| {
                                for profile in &vault.profiles {
                                    if ui.selectable_label(same_profile_name(profile, &self.server.profile), format!("{} ({})", profile.name, profile.dbms.label())).clicked() {
                                        self.server.profile = profile.clone();
                                        self.server.databases = profile.databases.clone();
                                        if !profile.database.trim().is_empty() && !self.server.databases.contains(&profile.database) {
                                            self.server.databases.push(profile.database.clone());
                                        }
                                        self.server.database_discovery_key = Some(DiscoveryKey::from_profile(profile));
                                        self.server.database_worker = None;
                                        self.server.database_discovery_message = None;
                                        self.server.password_visible = false;
                                        self.server.saved_notice = false;
                                    }
                                }
                            });
                        if vault.profiles.is_empty() {
                            ui.label("No saved servers yet.");
                        }
                    } else {
                        ui.group(|ui| {
                            ui.label("Unlock or create a vault to save and choose connections.");
                            if self.server.pending_save {
                                ui.label("Your connection will be saved after the vault is unlocked.");
                            }
                            ui.push_id("connection_credentials", |ui| {
                                if let Err(error) = self.server.credentials_ui(ui, &path, vault_exists) {
                                    self.error = Some(error);
                                }
                            });
                        });
                    }
                    let mut dbms = self.server.profile.dbms;
                    let registry = self.registry.clone();
                    let capabilities = registry.get(dbms).capabilities();
                    let profile = &mut self.server.profile;
                    egui::Grid::new("server_connection_grid").num_columns(2).show(ui, |ui| {
                        ui.label("Server type:");
                        egui::ComboBox::from_id_salt("server_dbms")
                            .selected_text(dbms.label())
                            .show_ui(ui, |ui| {
                                for system in registry.systems().filter(|system| system.capabilities().server) {
                                    ui.selectable_value(&mut dbms, system.dbms(), system.label());
                                }
                            });
                        ui.end_row();
                        ui.label("Server name:"); ui.text_edit_singleline(&mut profile.name); ui.end_row();
                        ui.label(if matches!(dbms, Dbms::LibSql | Dbms::TursoRemote) { "Database URL:" } else if dbms == Dbms::SurrealDb { "Server URL:" } else { "Server host:" }); ui.text_edit_singleline(&mut profile.host); ui.end_row();
                        if !matches!(dbms, Dbms::LibSql | Dbms::TursoRemote | Dbms::SurrealDb) {
                            ui.label("TCP port:"); ui.text_edit_singleline(&mut profile.port); ui.end_row();
                        }
                        if dbms == Dbms::SurrealDb {
                            ui.label("Namespace:"); ui.text_edit_singleline(&mut profile.namespace); ui.end_row();
                        }
                        ui.label(if dbms == Dbms::Firebird { "Database path or alias:" } else if matches!(dbms, Dbms::LibSql | Dbms::TursoRemote) { "Database display name:" } else { "Database (or discovery database):" }); ui.text_edit_singleline(&mut profile.database); ui.end_row();
                        if !capabilities.integrated_auth {
                            profile.windows_auth = false;
                        } else {
                        ui.label("Authentication:");
                        let previous_auth = profile.windows_auth;
                        egui::ComboBox::from_id_salt("server_auth")
                            .selected_text(if profile.windows_auth { "Windows (current user)".to_owned() } else { profile.dbms.label().to_owned() })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut profile.windows_auth, true, "Windows (current user)");
                                ui.selectable_value(&mut profile.windows_auth, false, profile.dbms.label());
                            });
                        if profile.windows_auth && !previous_auth {
                            profile.password.zeroize();
                        }
                        ui.end_row();
                        }
                        if capabilities.ssl_modes {
                            ui.label("SSL mode:");
                            egui::ComboBox::from_id_salt("server_ssl_mode")
                                .selected_text(profile.ssl_mode.label())
                                .show_ui(ui, |ui| {
                                    for &mode in registry.get(dbms).ssl_modes() {
                                        ui.selectable_value(&mut profile.ssl_mode, mode, mode.label());
                                    }
                                });
                            ui.end_row();
                        }
                        if !profile.windows_auth {
                            if !matches!(dbms, Dbms::LibSql | Dbms::TursoRemote) {
                                ui.label("Username:"); ui.text_edit_singleline(&mut profile.username); ui.end_row();
                            }
                            ui.label(if matches!(dbms, Dbms::LibSql | Dbms::TursoRemote) { "Auth token:" } else { "Password:" });
                            if password_field(ui, &mut profile.password, &mut self.server.password_visible).changed() {
                                self.server.database_worker = None;
                                self.server.database_discovery_key = None;
                                self.server.database_discovery_message = None;
                                self.server.databases.clear();
                            }
                            ui.end_row();
                        }
                        if !matches!(dbms, Dbms::Firebird | Dbms::LibSql | Dbms::TursoRemote | Dbms::SurrealDb) {
                            ui.label("Additional CA file:");
                            ui.add_enabled(!profile.trust_server_certificate, egui::TextEdit::singleline(&mut profile.ca_file));
                            ui.end_row();
                        }
                    });
                    let insecure = capabilities.ssl_modes
                        && profile.ssl_mode != crate::diagram::models::PgSslMode::Require;
                    if dbms == Dbms::LibSql {
                        ui.label("Use a libsql:// or https:// URL without credentials. A read-only token is recommended. HTTP is allowed only for 127.0.0.1.");
                    } else if dbms == Dbms::TursoRemote {
                        ui.label("Use a turso://, libsql:// or https:// URL without credentials. A read-only token is recommended. HTTP is allowed only for 127.0.0.1.");
                    } else if dbms == Dbms::SurrealDb {
                        ui.label("SurrealDB 4.x: enter an HTTPS URL (HTTP only for 127.0.0.1), namespace, database, and root username/password. Local embedded databases are not yet supported.");
                    } else if dbms == Dbms::Firebird {
                        ui.colored_label(ui.visuals().warn_fg_color, "Firebird uses its native wire protocol, not TLS certificate validation. Wire encryption depends on server negotiation; use a trusted network.");
                    } else {
                    ui.checkbox(&mut profile.trust_server_certificate, "Trust server certificate without validation");
                    if insecure {
                        ui.colored_label(ui.visuals().warn_fg_color, if profile.ssl_mode == crate::diagram::models::PgSslMode::Disable {
                            "Warning: TLS is disabled; the password and data travel unencrypted. Use only on a trusted local network."
                        } else {
                            "Warning: Prefer falls back to an unencrypted connection when the server does not offer TLS. Use Require for remote servers."
                        });
                    }
                    if profile.trust_server_certificate {
                        ui.colored_label(ui.visuals().warn_fg_color, "Warning: TLS remains encrypted, but the server's identity is not verified. A network attacker could impersonate the server and access credentials or data. The CA file is ignored.");
                    } else if !insecure {
                        ui.label("TLS and certificate validation are required. Supply a CA file if your server uses a private CA.");
                    }
                    }
                    ui.separator();
                    ui.heading("Databases on this server");
                    ui.label(if matches!(dbms, Dbms::LibSql | Dbms::TursoRemote) { "Each URL identifies one database; the display name is local to this connection." } else if dbms == Dbms::SurrealDb { "Enter a namespace and database above; this connection checks the configured database only." } else if dbms == Dbms::Firebird { "Enter a server-side database path or alias above. Firebird cannot discover database files; only configured entries are listed." } else { "List accessible databases or enter a name above. PostgreSQL uses the entered database for discovery, or 'postgres' if blank." });
                    if ui.add_enabled(self.server.database_worker.is_none() && self.server.worker.is_none(), egui::Button::new(if matches!(dbms, Dbms::Firebird | Dbms::LibSql | Dbms::TursoRemote | Dbms::SurrealDb) { "Check configured database" } else { "List databases" })).clicked() {
                        let (tx, rx) = mpsc::channel();
                        let discovery_profile = profile.clone();
                        self.server.database_discovery_key = Some(DiscoveryKey::from_profile(&discovery_profile));
                        self.server.database_discovery_message = None;
                        self.server.databases.clear();
                        let registry = registry.clone();
                        let ctx = ctx.clone();
                        std::thread::spawn(move || {
                            let result = registry.get(discovery_profile.dbms).list_databases(&discovery_profile);
                            let _ = tx.send(result);
                            ctx.request_repaint();
                        });
                        self.server.database_worker = Some(rx);
                    }
                    if self.server.database_worker.is_some() {
                        ui.spinner();
                        ui.label("Listing databases...");
                    }
                    if let Some(message) = &self.server.database_discovery_message {
                        let response = ui.label(message);
                        if show_discovery_result {
                            response.scroll_to_me(Some(egui::Align::Center));
                        }
                    }
                    if !self.server.databases.is_empty() {
                        egui::ComboBox::from_label("Choose database")
                            .selected_text(if profile.database.is_empty() { "Select a database" } else { &profile.database })
                            .show_ui(ui, |ui| {
                                for name in &self.server.databases {
                                    ui.selectable_value(&mut profile.database, name.clone(), name);
                                }
                            });
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(self.server.vault.as_ref().is_some_and(|vault| vault.profiles.iter().any(|saved| same_profile_name(saved, profile))), egui::Button::new("Delete saved connection")).clicked() {
                            let vault = self.server.vault.as_mut().expect("vault is unlocked");
                            let old = vault.profiles.clone();
                            vault.profiles.retain(|saved| !same_profile_name(saved, profile));
                            if let Err(error) = vault.save(&path) {
                                vault.profiles = old;
                                self.error = Some(error);
                            } else {
                                *profile = Profile::default();
                                self.server.password_visible = false;
                                self.server.saved_notice = false;
                            }
                        }
                        if ui.add_enabled(self.server.worker.is_none(), egui::Button::new("Connect and review")).clicked() {
                            let profile = profile.clone();
                            ServerState::start_import(&mut self.server.worker, &mut self.server.worker_source, profile, registry.clone(), ctx);
                        }
                        if self.server.worker.is_some() { ui.spinner(); ui.label("Connecting..."); }
                    });
                    if dbms != self.server.profile.dbms {
                        self.server.set_dbms(self.registry.get(dbms));
                    }
                    if ui.button("Save server connection").clicked() {
                        if let Err(error) = self.server.request_save(&path) {
                            self.error = Some(error);
                        }
                    }
                    if self.server.saved_notice {
                        ui.label("Connection saved to the vault.");
                    }
                  });
                });
            self.server.connection_open = open;
            if !open {
                self.server.cancel_connection();
            }
        }
    }
}
