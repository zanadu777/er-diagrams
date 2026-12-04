use super::*;
use crate::vault::{Profile, Vault};
use std::{path::PathBuf, sync::mpsc};
use zeroize::{Zeroize, Zeroizing};

pub(super) struct ServerState {
    worker_source: Option<crate::diagram::models::DatabaseSource>,
    pub(super) settings_open: bool,
    pub(super) connection_open: bool,
    appearance_settings: bool,
    initialized: bool,
    vault: Option<Vault>,
    master: Zeroizing<String>,
    confirmation: Zeroizing<String>,
    profile: Profile,
    pending_save: bool,
    auto_unlock_on_open: bool,
    saved_notice: bool,
    worker: Option<mpsc::Receiver<Result<crate::import::sqlite::SqlitePreview, String>>>,
}

impl Default for ServerState {
    fn default() -> Self {
        Self {
            worker_source: None,
            settings_open: false,
            connection_open: false,
            appearance_settings: false,
            initialized: false,
            vault: None,
            master: Zeroizing::new(String::new()),
            confirmation: Zeroizing::new(String::new()),
            profile: Profile::default(),
            pending_save: false,
            auto_unlock_on_open: false,
            saved_notice: false,
            worker: None,
        }
    }
}

impl ServerState {
    pub(super) fn cancel_connection(&mut self) {
        self.worker = None;
        self.worker_source = None;
        self.connection_open = false;
        self.profile = Profile::default();
        self.pending_save = false;
        self.saved_notice = false;
        if !self.settings_open {
            self.clear_vault_input();
        }
    }

    fn clear_vault_input(&mut self) {
        self.master.zeroize();
        self.confirmation.zeroize();
        self.auto_unlock_on_open = false;
    }

    fn open_vault(&mut self, path: &std::path::Path, exists: bool) -> Result<(), String> {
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
        if self.pending_save {
            self.pending_save = false;
            self.save_profile(path)?;
        }
        Ok(())
    }

    fn save_profile(&mut self, path: &std::path::Path) -> Result<(), String> {
        self.saved_notice = false;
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
            .find(|p| p.name.trim().eq_ignore_ascii_case(name))
        {
            *existing = profile;
        } else {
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

    fn request_save(&mut self, path: &std::path::Path) -> Result<(), String> {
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

    fn credentials_ui(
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
            ui.add(egui::TextEdit::singleline(&mut *self.master).password(true));
            if !exists {
                ui.label("Use at least 12 bytes; the master password cannot be recovered.");
                ui.label("Confirm master password:");
                ui.add(egui::TextEdit::singleline(&mut *self.confirmation).password(true));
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
    pub(super) fn saved_database_sources(
        &mut self,
    ) -> Result<Vec<crate::diagram::models::DatabaseSource>, String> {
        let path = self.vault_path()?;
        self.initialize_vault(&path);
        let vault = self.server.vault.as_ref().ok_or(
            "Unlock the credentials vault in Settings to choose a saved SQL Server connection.",
        )?;
        Ok(vault
            .profiles
            .iter()
            .map(crate::diagram::models::DatabaseSource::sql_server)
            .collect())
    }

    pub(super) fn explorer_connection(
        &mut self,
        source: &crate::diagram::models::DatabaseSource,
    ) -> Result<Profile, String> {
        let crate::diagram::models::DatabaseSource::SqlServer {
            profile_name,
            host,
            port,
            database,
            windows_auth,
            ca_file,
            trust_server_certificate,
        } = source
        else {
            return Err("Not a SQL Server source.".into());
        };
        let mut profile = Profile::default();
        if !windows_auth {
            let path = self.vault_path()?;
            self.initialize_vault(&path);
            let vault = self.server.vault.as_ref().ok_or(
                "Unlock the credentials vault in File > Settings > Security / Credentials, then try again.",
            )?;
            profile = vault.profiles.iter().find(|saved| {
                !saved.windows_auth && saved.host.eq_ignore_ascii_case(host)
                    && saved.port == *port && saved.database.eq_ignore_ascii_case(database)
                    && (profile_name.is_empty() || saved.name.trim().eq_ignore_ascii_case(profile_name))
            }).cloned().ok_or(
                "Save a matching SQL Server connection (same name, host, port and database) in Import > SQL Server, then try again.",
            )?;
        }
        profile.host = host.clone();
        profile.port = port.clone();
        profile.database = database.clone();
        profile.windows_auth = *windows_auth;
        profile.ca_file = ca_file.clone();
        profile.trust_server_certificate = *trust_server_certificate;
        Ok(profile)
    }

    fn vault_path(&self) -> Result<PathBuf, String> {
        let settings = self.settings_path.as_ref().map_err(Clone::clone)?;
        Ok(settings
            .parent()
            .ok_or("Invalid settings directory.")?
            .join("credentials.vault"))
    }

    fn initialize_vault(&mut self, path: &std::path::Path) {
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

    pub(super) fn show_server_windows(&mut self, ctx: &egui::Context) {
        if !self.server.settings_open
            && !self.server.connection_open
            && self.server.worker.is_none()
        {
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
        let vault_exists = match path.try_exists() {
            Ok(exists) => exists,
            Err(error) => {
                self.error = Some(format!("Could not check credentials vault: {error}"));
                self.server.settings_open = false;
                self.server.cancel_connection();
                return;
            }
        };
        self.initialize_vault(&path);
        if let Some(worker) = &self.server.worker {
            match worker.try_recv() {
                Ok(Ok(preview)) => {
                    self.explorer.pending_source = self.server.worker_source.take();
                    self.sqlite_preview = Some(preview);
                    self.import_preview = None;
                    self.database_preview_is_server = true;
                    self.server.connection_open = false;
                    self.server.worker = None;
                    self.server.pending_save = false;
                    if !self.server.settings_open {
                        self.server.clear_vault_input();
                    }
                }
                Ok(Err(error)) => {
                    self.error = Some(format!("Could not import SQL Server: {error}"));
                    self.server.worker = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("SQL Server import worker stopped unexpectedly.".into());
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
                        panels[0].selectable_value(&mut self.server.appearance_settings, true, "Appearance");
                        panels[0].selectable_value(&mut self.server.appearance_settings, false, "Security / Credentials");
                        let ui = &mut panels[1];
                        if self.server.appearance_settings {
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
                            return;
                        }
                        ui.heading("Credentials");
                        ui.label("The encrypted vault is stored in this application's settings directory.");
                        if let Err(error) = self.server.credentials_ui(ui, &path, vault_exists) {
                            self.error = Some(error);
                        }
                    });
                });
            self.server.settings_open = open;
            if !open && !self.server.connection_open {
                self.server.clear_vault_input();
            }
        }
        if self.server.connection_open {
            let mut open = true;
            egui::Window::new("Connect to SQL Server").open(&mut open)
                .default_size([600.0, 750.0]).collapsible(false).resizable(true).show(ctx, |ui| {
                  egui::ScrollArea::vertical().max_height(650.0).show(ui, |ui| {
                    if let Some(vault) = &self.server.vault {
                        let selected_name = vault.profiles.iter()
                            .find(|saved| saved.name.trim().eq_ignore_ascii_case(self.server.profile.name.trim()))
                            .map(|saved| saved.name.as_str())
                            .unwrap_or("Choose a connection");
                        egui::ComboBox::from_label("Saved connections")
                            .selected_text(selected_name)
                            .show_ui(ui, |ui| {
                                for profile in &vault.profiles {
                                    if ui.selectable_label(selected_name == profile.name, &profile.name).clicked() {
                                        self.server.profile = profile.clone();
                                        self.server.saved_notice = false;
                                    }
                                }
                            });
                        if vault.profiles.is_empty() {
                            ui.label("No saved connections yet.");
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
                    let profile = &mut self.server.profile;
                    egui::Grid::new("server_connection_grid").num_columns(2).show(ui, |ui| {
                        ui.label("Connection name:"); ui.text_edit_singleline(&mut profile.name); ui.end_row();
                        ui.label("Server host:"); ui.text_edit_singleline(&mut profile.host); ui.end_row();
                        ui.label("TCP port:"); ui.text_edit_singleline(&mut profile.port); ui.end_row();
                        ui.label("Database:"); ui.text_edit_singleline(&mut profile.database); ui.end_row();
                        ui.label("Authentication:");
                        let previous_auth = profile.windows_auth;
                        egui::ComboBox::from_id_salt("server_auth")
                            .selected_text(if profile.windows_auth { "Windows (current user)" } else { "SQL Server" })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut profile.windows_auth, true, "Windows (current user)");
                                ui.selectable_value(&mut profile.windows_auth, false, "SQL Server");
                            });
                        if profile.windows_auth && !previous_auth {
                            profile.password.zeroize();
                        }
                        ui.end_row();
                        if !profile.windows_auth {
                            ui.label("Username:"); ui.text_edit_singleline(&mut profile.username); ui.end_row();
                            ui.label("Password:"); ui.add(egui::TextEdit::singleline(&mut profile.password).password(true)); ui.end_row();
                        }
                        ui.label("Additional CA file:");
                        ui.add_enabled(!profile.trust_server_certificate, egui::TextEdit::singleline(&mut profile.ca_file));
                        ui.end_row();
                    });
                    ui.checkbox(&mut profile.trust_server_certificate, "Trust server certificate without validation");
                    if profile.trust_server_certificate {
                        ui.colored_label(ui.visuals().warn_fg_color, "Warning: TLS remains encrypted, but the server's identity is not verified. A network attacker could impersonate the server and access credentials or data. The CA file is ignored.");
                    } else {
                        ui.label("TLS and certificate validation are required. Supply a CA file if your server uses a private CA.");
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(self.server.vault.as_ref().is_some_and(|vault| vault.profiles.iter().any(|saved| saved.name.trim().eq_ignore_ascii_case(profile.name.trim()))), egui::Button::new("Delete saved connection")).clicked() {
                            let vault = self.server.vault.as_mut().expect("vault is unlocked");
                            let old = vault.profiles.clone();
                            vault.profiles.retain(|saved| !saved.name.trim().eq_ignore_ascii_case(profile.name.trim()));
                            if let Err(error) = vault.save(&path) {
                                vault.profiles = old;
                                self.error = Some(error);
                            } else {
                                *profile = Profile::default();
                                self.server.saved_notice = false;
                            }
                        }
                        if ui.add_enabled(self.server.worker.is_none(), egui::Button::new("Connect and review")).clicked() {
                            self.server.worker_source = Some(crate::diagram::models::DatabaseSource::sql_server(profile));
                            let (tx, rx) = mpsc::channel();
                            let profile = profile.clone();
                            let ctx = ctx.clone();
                            std::thread::spawn(move || {
                                let result = crate::import::sql_server::import(&profile);
                                let _ = tx.send(result);
                                ctx.request_repaint();
                            });
                            self.server.worker = Some(rx);
                        }
                        if self.server.worker.is_some() { ui.spinner(); ui.label("Connecting..."); }
                    });
                    if ui.button("Save connection").clicked() {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_refresh_resolves_credentials_only_from_matching_vault_profile() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        fill_profile(&mut editor.server);
        let source = crate::diagram::models::DatabaseSource::sql_server(&editor.server.profile);
        assert!(editor.explorer_connection(&source).is_err());
        let mut vault = Vault::create("test master password").unwrap();
        vault.profiles.push(editor.server.profile.clone());
        editor.server.vault = Some(vault);
        let profile = editor.explorer_connection(&source).unwrap();
        assert_eq!(profile.password, "test_password");
        assert_eq!(profile.host, "db.example.test");
        editor.server.vault.as_mut().unwrap().profiles[0].host = "different.example.test".into();
        assert!(editor.explorer_connection(&source).is_err());
    }

    #[test]
    fn attaching_saved_connection_preserves_credentials_in_vault() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        fill_profile(&mut editor.server);
        assert!(editor.saved_database_sources().is_err());
        let mut vault = Vault::create("test master password").unwrap();
        vault.profiles.push(editor.server.profile.clone());
        editor.server.vault = Some(vault);
        let sources = editor.saved_database_sources().unwrap();
        assert_eq!(sources.len(), 1);
        let json = serde_json::to_string(&sources[0]).unwrap();
        assert!(!json.contains("test_user"));
        assert!(!json.contains("test_password"));
        assert_eq!(
            editor.explorer_connection(&sources[0]).unwrap().password,
            "test_password"
        );
    }

    #[test]
    fn existing_model_connect_button_attaches_selected_profile() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.diagram.add_table();
        let schema = crate::diagram::models::Schema {
            tables: editor.diagram.tables.clone(),
            relationships: vec![],
            island_names: vec![],
        };
        editor
            .diagram
            .models
            .push(crate::diagram::models::ImportedModels {
                name: "Existing model".into(),
                logical: schema.clone(),
                physical: schema,
                physical_dbms: None,
                source: None,
            });
        fill_profile(&mut editor.server);
        let mut vault = Vault::create("test master password").unwrap();
        vault.profiles.push(editor.server.profile.clone());
        editor.server.vault = Some(vault);
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| {
            crate::editor::test_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
                    events,
                    ..Default::default()
                },
                |root| editor.show_explorer(root),
            )
        };
        fn text(shape: &egui::Shape, label: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.pos + t.galley.size() / 2.0)
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| text(s, label)),
                _ => None,
            }
        }
        let click = |editor: &mut Editor, pos| {
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let _ = frame(editor, vec![egui::Event::PointerMoved(pos), button(true)]);
            frame(editor, vec![button(false)])
        };
        let output = frame(&mut editor, vec![]);
        let connect = output
            .shapes
            .iter()
            .find_map(|s| text(&s.shape, "Connect to database..."))
            .unwrap();
        let _ = click(&mut editor, connect);
        let output = frame(&mut editor, vec![]);
        let saved = output
            .shapes
            .iter()
            .find_map(|s| text(&s.shape, "Test server — db.example.test:1433 / app"))
            .expect("saved connection in picker");
        let _ = click(&mut editor, saved);
        let output = frame(&mut editor, vec![]);
        assert_eq!(
            editor.diagram.models[0].source.as_ref(),
            Some(&crate::diagram::models::DatabaseSource::sql_server(
                &editor.server.profile
            ))
        );
        assert!(
            output
                .shapes
                .iter()
                .any(|s| text(&s.shape, "Actual database").is_some())
        );
        assert!(
            output
                .shapes
                .iter()
                .any(|s| text(&s.shape, "Refresh / Connect").is_some())
        );
        let path = dir.path().join("diagram.json");
        editor.save_diagram(&path).unwrap();
        let file = std::fs::read_to_string(path).unwrap();
        assert!(!file.contains("test_user") && !file.contains("test_password"));
    }

    fn fill_profile(state: &mut ServerState) {
        state.profile.name = " Test server ".into();
        state.profile.host = "db.example.test".into();
        state.profile.database = "app".into();
        state.profile.windows_auth = false;
        state.profile.username = "test_user".into();
        state.profile.password = "test_password".into();
        state.profile.trust_server_certificate = true;
    }

    #[test]
    fn save_request_creates_vault_and_persists_connection() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("credentials.vault");
        let mut state = ServerState::default();
        fill_profile(&mut state);
        state.request_save(&path).unwrap();
        assert!(state.pending_save);
        assert!(!path.exists());
        state.master.push_str("test master password");
        state.confirmation.push_str("test master password");
        state.open_vault(&path, false).unwrap();
        assert!(!state.pending_save);
        assert!(state.saved_notice);
        assert!(state.master.is_empty());
        assert!(state.confirmation.is_empty());
        assert_eq!(state.profile.name, "Test server");
        let restored = Vault::unlock(&path, Some("test master password")).unwrap();
        let profile = &restored.profiles[0];
        assert_eq!(profile.name, "Test server");
        assert_eq!(profile.host, "db.example.test");
        assert_eq!(profile.database, "app");
        assert_eq!(profile.username, "test_user");
        assert_eq!(profile.password, "test_password");
        assert!(!profile.windows_auth);
        assert!(profile.trust_server_certificate);
        assert!(
            !std::fs::read_to_string(path)
                .unwrap()
                .contains("test_password")
        );
    }

    #[test]
    fn unlocking_to_save_keeps_entered_connection_and_updates_existing_profile() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("credentials.vault");
        let mut state = ServerState::default();
        state.master.push_str("test master password");
        state.confirmation.push_str("test master password");
        state.open_vault(&path, false).unwrap();
        fill_profile(&mut state);
        state.request_save(&path).unwrap();
        state.vault.as_mut().unwrap().profiles[0].name = " Test server ".into();
        state.vault.as_ref().unwrap().save(&path).unwrap();
        state.vault = None;
        state.profile.name = "test SERVER".into();
        state.profile.password = "updated_password".into();
        state.request_save(&path).unwrap();
        state.master.push_str("wrong password");
        assert!(state.open_vault(&path, true).is_err());
        assert!(state.pending_save);
        assert_eq!(state.profile.password, "updated_password");
        state.master.push_str("test master password");
        state.open_vault(&path, true).unwrap();
        let restored = Vault::unlock(&path, Some("test master password")).unwrap();
        assert_eq!(restored.profiles.len(), 1);
        assert_eq!(restored.profiles[0].name, "test SERVER");
        assert_eq!(restored.profiles[0].password, "updated_password");
    }

    #[test]
    fn invalid_or_failed_save_does_not_replace_saved_connection() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("credentials.vault");
        let mut state = ServerState::default();
        assert!(state.request_save(&path).is_err());
        assert!(!state.pending_save);
        state.master.push_str("test master password");
        state.confirmation.push_str("test master password");
        state.open_vault(&path, false).unwrap();
        fill_profile(&mut state);
        state.save_profile(&path).unwrap();
        state.profile.password = "new_password".into();
        let invalid_path = dir.path().join("credentials.vault").join("vault");
        assert!(state.save_profile(&invalid_path).is_err());
        assert!(!state.saved_notice);
        assert_eq!(
            state.vault.as_ref().unwrap().profiles[0].password,
            "test_password"
        );
        assert_eq!(
            Vault::unlock(&path, Some("test master password"))
                .unwrap()
                .profiles[0]
                .password,
            "test_password"
        );
    }

    #[test]
    fn cancelling_connection_clears_pending_save_and_vault_input() {
        let mut state = ServerState::default();
        state.pending_save = true;
        state.master.push_str("test master password");
        state.confirmation.push_str("test master password");
        state.cancel_connection();
        assert!(!state.pending_save);
        assert!(state.master.is_empty());
        assert!(state.confirmation.is_empty());
    }

    #[test]
    fn successful_connection_cancels_pending_save_and_clears_vault_input() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.server.connection_open = true;
        editor.server.pending_save = true;
        editor.server.master.push_str("test master password");
        let (sender, receiver) = mpsc::channel();
        sender
            .send(Ok(crate::import::sqlite::SqlitePreview {
                native_types: vec![],
                tables: vec![],
                selected: vec![],
                links: vec![],
                layout: Default::default(),
            }))
            .unwrap();
        editor.server.worker = Some(receiver);
        let ctx = egui::Context::default();
        let _ = crate::editor::test_frame(&ctx, egui::RawInput::default(), |root| {
            editor.show_server_windows(root.ctx())
        });
        assert!(editor.sqlite_preview.is_some());
        assert!(!editor.server.pending_save);
        assert!(editor.server.master.is_empty());
        assert!(!editor.server.connection_open);
    }

    #[test]
    fn connection_window_saves_and_selects_a_profile() {
        fn text_position(shapes: &[egui::epaint::ClippedShape], text: &str) -> Pos2 {
            fn find(shape: &egui::Shape, text: &str) -> Option<Pos2> {
                match shape {
                    egui::Shape::Text(shape) if shape.galley.job.text == text => {
                        Some(shape.pos + shape.galley.size() / 2.0)
                    }
                    egui::Shape::Vec(shapes) => shapes.iter().rev().find_map(|s| find(s, text)),
                    _ => None,
                }
            }
            shapes
                .iter()
                .rev()
                .find_map(|s| find(&s.shape, text))
                .unwrap_or_else(|| panic!("Could not find {text:?}"))
        }
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.server.connection_open = true;
        fill_profile(&mut editor.server);
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, events| {
            crate::editor::test_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
                    events,
                    ..Default::default()
                },
                |root| editor.show_server_windows(root.ctx()),
            )
        };
        let click = |editor: &mut Editor, pos| {
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(editor, vec![egui::Event::PointerMoved(pos), button(true)]);
            frame(editor, vec![button(false)])
        };
        frame(&mut editor, vec![]);
        let output = frame(&mut editor, vec![]);
        let pos = text_position(&output.shapes, "Save connection");
        click(&mut editor, pos);
        assert!(editor.server.pending_save);
        editor.server.master.push_str("test master password");
        editor.server.confirmation.push_str("test master password");
        let output = frame(&mut editor, vec![]);
        let pos = text_position(&output.shapes, "Create vault");
        click(&mut editor, pos);
        assert!(editor.server.saved_notice, "{:?}", editor.error);
        editor.server.profile = Profile::default();
        let output = frame(&mut editor, vec![]);
        let pos = text_position(&output.shapes, "Choose a connection");
        click(&mut editor, pos);
        let output = frame(&mut editor, vec![]);
        let pos = text_position(&output.shapes, "Test server");
        click(&mut editor, pos);
        assert_eq!(editor.server.profile.host, "db.example.test");
        assert_eq!(editor.server.profile.password, "test_password");
        assert!(editor.error.is_none());
    }

    #[test]
    fn settings_and_connection_windows_are_available_without_a_vault() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.server.settings_open = true;
        editor.server.connection_open = true;
        let ctx = egui::Context::default();
        let _ = crate::editor::test_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
                ..Default::default()
            },
            |root| editor.show_server_windows(root.ctx()),
        );
        assert!(editor.server.settings_open);
        assert!(editor.server.connection_open);
        assert!(editor.server.vault.is_none());
        assert!(editor.error.is_none());
    }

    #[cfg(windows)]
    #[test]
    fn saved_vault_unlocks_automatically_only_when_enabled() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("credentials.vault");
        let mut vault = Vault::create("a sufficiently long password").unwrap();
        vault.save(&path).unwrap();
        let mut editor = Editor::new(Ok(dir.path().join("settings.json")));
        editor.initialize_vault(&path);
        assert!(editor.server.vault.is_none());
        vault.save_auto(&path, true).unwrap();
        let mut restarted = Editor::new(Ok(dir.path().join("settings.json")));
        restarted.initialize_vault(&path);
        assert!(restarted.server.vault.is_some());
        assert!(restarted.error.is_none());
    }

    #[cfg(windows)]
    #[test]
    fn inline_setup_can_enable_automatic_unlock_and_restore_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("credentials.vault");
        let mut state = ServerState::default();
        fill_profile(&mut state);
        state.request_save(&path).unwrap();
        state.master.push_str("test master password");
        state.confirmation.push_str("test master password");
        state.auto_unlock_on_open = true;
        state.open_vault(&path, false).unwrap();
        let mut restarted = Editor::new(Ok(dir.path().join("settings.json")));
        restarted.initialize_vault(&path);
        let profile = &restarted.server.vault.as_ref().unwrap().profiles[0];
        assert_eq!(profile.name, "Test server");
        assert_eq!(profile.password, "test_password");
    }
}
