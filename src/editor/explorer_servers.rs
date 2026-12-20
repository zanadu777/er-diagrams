use super::*;
use crate::diagram::models::Dbms;
use crate::vault::Profile;
use std::{sync::mpsc, time::{Duration, Instant}};

enum DiscoveryStatus {
    Loading(mpsc::Receiver<Result<Vec<String>, String>>),
    Ready(Vec<String>),
    Failed { error: String, retry_at: Option<Instant> },
}

struct DiscoveryEntry {
    profile: Profile,
    status: DiscoveryStatus,
    retries: u8,
}

#[derive(Default)]
pub struct ServerDiscovery {
    entries: Vec<Option<DiscoveryEntry>>,
}

fn same_connection(a: &Profile, b: &Profile) -> bool {
    a.name == b.name && a.dbms == b.dbms && a.host == b.host && a.port == b.port
        && a.database == b.database && a.namespace == b.namespace && a.databases == b.databases && a.username == b.username && a.password == b.password
        && a.windows_auth == b.windows_auth && a.ca_file == b.ca_file
        && a.trust_server_certificate == b.trust_server_certificate && a.ssl_mode == b.ssl_mode
}

fn database_type_icon(ui: &mut egui::Ui, dbms: Dbms) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::click());
    let p = |x: f32, y: f32| rect.min + egui::vec2(x, y) * 1.2;
    let painter = ui.painter();
    let line = |points: &[(f32, f32)], color: egui::Color32, width: f32| {
        painter.add(egui::Shape::line(points.iter().map(|&(x, y)| p(x, y)).collect(), egui::Stroke::new(width * 1.2, color)));
    };
    let fill = |points: &[(f32, f32)], color: egui::Color32| {
        painter.add(egui::Shape::convex_polygon(points.iter().map(|&(x, y)| p(x, y)).collect(), color, egui::Stroke::NONE));
    };
    let curve = |points: [(f32, f32); 4], color: egui::Color32, width: f32| {
        painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
            points.map(|(x, y)| p(x, y)), false, egui::Color32::TRANSPARENT,
            egui::Stroke::new(width * 1.2, color),
        ));
    };
    match dbms {
        Dbms::SqlServer => {
            let band = |x0: f32, x1: f32, bounds: &dyn Fn(f32) -> (f32, f32),
                        left: [u8; 3], right: [u8; 3]| {
                let mut mesh = egui::Mesh::default();
                for i in 0..=16 {
                    let t = i as f32 / 16.0;
                    let color = egui::Color32::from_rgb(
                        (left[0] as f32 * (1.0 - t) + right[0] as f32 * t) as u8,
                        (left[1] as f32 * (1.0 - t) + right[1] as f32 * t) as u8,
                        (left[2] as f32 * (1.0 - t) + right[2] as f32 * t) as u8,
                    );
                    let (top, bottom) = bounds(t);
                    for y in [top, bottom] {
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: p(x0 + (x1 - x0) * t, y), uv: egui::epaint::WHITE_UV, color,
                        });
                    }
                    if i < 16 {
                        let index = i * 2;
                        mesh.indices.extend_from_slice(&[index, index + 1, index + 2, index + 1, index + 3, index + 2]);
                    }
                }
                painter.add(egui::Shape::mesh(mesh));
            };
            band(9.0, 18.0, &|t| (8.5 + t, 12.4 + t), [8, 77, 184], [0, 147, 226]);
            band(2.0, 18.0, &|t| {
                let top = 2.4 + 2.0 * (t - 0.3).powi(2);
                (top, top + 4.7)
            }, [25, 72, 179], [0, 166, 238]);
            band(2.0, 10.0, &|t| (6.2 + 1.3 * t, 9.9 + 1.9 * t),
                [21, 107, 200], [80, 190, 240]);
            band(2.0, 18.0, &|t| {
                let top = 12.0 + 1.5 * (t - 0.7).powi(2);
                let bottom = 17.1 + 1.3 * (1.0 - (2.0 * t - 1.0).powi(2));
                (top, bottom)
            }, [0, 115, 205], [83, 196, 243]);
        }
        Dbms::PostgreSql => {
            let outline = if ui.visuals().dark_mode { egui::Color32::from_rgb(171, 201, 219) } else { egui::Color32::from_rgb(33, 48, 63) };
            let blue = egui::Color32::from_rgb(55, 111, 154);
            painter.add(egui::Shape::ellipse_filled(p(4.8, 8.5), egui::vec2(4.1, 7.0), outline));
            painter.add(egui::Shape::ellipse_filled(p(15.2, 8.5), egui::vec2(4.1, 7.0), outline));
            painter.add(egui::Shape::ellipse_filled(p(4.8, 8.3), egui::vec2(3.1, 5.9), blue));
            painter.add(egui::Shape::ellipse_filled(p(15.2, 8.3), egui::vec2(3.1, 5.9), blue));
            painter.add(egui::Shape::ellipse_filled(p(10.0, 8.3), egui::vec2(6.6, 8.1), outline));
            painter.add(egui::Shape::ellipse_filled(p(10.0, 8.2), egui::vec2(5.5, 7.0), blue));
            curve([(9.5, 10.0), (9.5, 13.0), (10.5, 15.0), (9.5, 17.0)], outline, 5.0);
            curve([(9.5, 10.0), (9.5, 13.0), (10.5, 15.0), (9.5, 17.0)], blue, 3.3);
            curve([(6.5, 12.0), (5.5, 14.0), (4.5, 14.5), (3.4, 14.1)], egui::Color32::WHITE, 1.0);
            curve([(13.5, 12.0), (14.5, 14.0), (15.5, 14.5), (16.6, 14.1)], egui::Color32::WHITE, 1.0);
            painter.circle_filled(p(7.6, 7.5), 0.8, egui::Color32::WHITE);
            painter.circle_filled(p(12.4, 7.5), 0.8, egui::Color32::WHITE);
        }
        Dbms::MySql => {
            let blue = if ui.visuals().dark_mode { egui::Color32::from_rgb(88, 189, 220) } else { egui::Color32::from_rgb(0, 113, 153) };
            curve([(3.0, 2.8), (6.5, 3.0), (8.5, 4.3), (10.7, 7.5)], blue, 1.6);
            curve([(10.7, 7.5), (13.8, 11.0), (13.3, 14.2), (17.5, 16.2)], blue, 1.6);
            curve([(17.5, 16.2), (15.5, 16.1), (14.0, 16.0), (13.1, 16.7)], blue, 1.6);
            curve([(13.1, 16.7), (15.2, 17.0), (17.0, 18.0), (18.5, 19.0)], blue, 1.6);
            curve([(3.0, 2.8), (1.0, 2.0), (2.0, 4.3), (3.8, 5.8)], blue, 1.6);
            curve([(3.8, 5.8), (4.5, 7.5), (5.0, 8.0), (5.2, 9.4)], blue, 1.6);
            curve([(5.2, 9.4), (3.5, 11.0), (3.6, 13.9), (4.6, 14.0)], blue, 1.6);
            curve([(4.6, 14.0), (5.2, 13.8), (5.5, 11.4), (6.4, 11.4)], blue, 1.6);
            curve([(6.4, 11.4), (7.5, 14.0), (9.2, 16.1), (11.2, 17.3)], blue, 1.6);
            painter.circle_filled(p(5.0, 5.1), 0.8, blue);
        }
        Dbms::MariaDb => {
            let outline = if ui.visuals().dark_mode { egui::Color32::from_rgb(181, 193, 205) } else { egui::Color32::from_rgb(38, 51, 72) };
            let brown = egui::Color32::from_rgb(180, 110, 82);
            curve([(3.0, 16.3), (7.0, 16.0), (12.0, 14.7), (14.0, 10.5)], outline, 5.8);
            curve([(3.0, 16.3), (7.0, 16.0), (12.0, 14.7), (14.0, 10.5)], brown, 4.2);
            curve([(14.0, 10.5), (14.7, 8.1), (14.4, 5.2), (16.8, 4.0)], outline, 4.6);
            curve([(14.0, 10.5), (14.7, 8.1), (14.4, 5.2), (16.8, 4.0)], brown, 3.2);
            fill(&[(1.0, 16.0), (3.5, 15.1), (6.0, 16.1), (2.2, 17.5)], brown);
            fill(&[(9.0, 15.0), (12.8, 13.7), (11.2, 18.2), (8.1, 18.5)], outline);
            fill(&[(9.2, 15.0), (11.7, 14.3), (10.8, 17.4), (8.8, 18.0)], brown);
            painter.circle_filled(p(17.0, 3.8), 0.6, outline);
        }
        Dbms::Sqlite | Dbms::Access | Dbms::DuckDb | Dbms::Firebird | Dbms::GlueSql | Dbms::Turso | Dbms::LibSql | Dbms::TursoRemote | Dbms::SurrealDb => {
            let blue = egui::Color32::from_rgb(38, 130, 178);
            fill(&[(3.0, 17.0), (5.0, 7.0), (11.0, 2.0), (17.0, 2.0), (15.0, 9.0), (10.0, 14.0)], blue);
            line(&[(3.0, 18.0), (8.0, 11.0), (14.0, 5.0)], egui::Color32::WHITE, 1.2);
        }
        Dbms::ClickHouse => {
            let yellow = egui::Color32::from_rgb(240, 192, 34);
            for (x, height) in [(3.0, 10.0), (6.0, 14.0), (9.0, 16.0), (12.0, 14.0), (15.0, 10.0)] {
                painter.rect_filled(egui::Rect::from_min_max(p(x, 10.0 - height / 2.0), p(x + 2.0, 10.0 + height / 2.0)), 0.5, yellow);
            }
        }
    }
    response
}

impl ServerDiscovery {
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    fn sync_profiles(&mut self, profiles: &[Profile], settings: &Result<std::path::PathBuf, String>) {
        self.entries.truncate(profiles.len());
        self.entries.resize_with(profiles.len(), || None);
        for (entry, profile) in self.entries.iter_mut().zip(profiles) {
            if entry.as_ref().is_some_and(|entry| !same_connection(&entry.profile, profile)) {
                *entry = None;
            }
            if let Some(entry) = entry {
                if let DiscoveryStatus::Loading(receiver) = &entry.status {
                    match receiver.try_recv() {
                        Ok(Ok(databases)) => entry.status = DiscoveryStatus::Ready(databases),
                        Ok(Err(error)) => {
                            let target = format!("{} {}:{}", entry.profile.dbms.label(), entry.profile.host.trim(), entry.profile.port.trim());
                            let error = super::error_logging::record(settings, "server-database-discovery", &target, &error);
                            let retry_at = match entry.retries {
                                0 => Some(Instant::now() + Duration::from_secs(2)),
                                1 => Some(Instant::now() + Duration::from_secs(5)),
                                _ => None,
                            };
                            entry.status = DiscoveryStatus::Failed { error, retry_at };
                        }
                        Err(mpsc::TryRecvError::Disconnected) => {
                            let target = format!("{} {}:{}", entry.profile.dbms.label(), entry.profile.host.trim(), entry.profile.port.trim());
                            let error = super::error_logging::record(settings, "server-database-discovery", &target, "Database discovery worker stopped unexpectedly.");
                            entry.status = DiscoveryStatus::Failed { error, retry_at: None };
                        }
                        Err(mpsc::TryRecvError::Empty) => {}
                    }
                }
            }
        }
    }

    fn start(&mut self, index: usize, profile: &Profile, registry: std::sync::Arc<crate::dbms::Registry>, ctx: &egui::Context, retries: u8) {
        let profile = profile.clone();
        let worker_profile = profile.clone();
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = registry.get(worker_profile.dbms).list_databases(&worker_profile);
            let _ = sender.send(result);
            ctx.request_repaint();
        });
        self.entries[index] = Some(DiscoveryEntry { profile, status: DiscoveryStatus::Loading(receiver), retries });
    }

    #[cfg(feature = "test-support")]
    pub fn set_result(&mut self, index: usize, profile: &Profile, result: Result<Vec<String>, String>) {
        self.entries.resize_with(index + 1, || None);
        self.entries[index] = Some(DiscoveryEntry {
            profile: profile.clone(),
            status: match result { Ok(names) => DiscoveryStatus::Ready(names), Err(error) => DiscoveryStatus::Failed { error, retry_at: None } },
            retries: 0,
        });
    }

    #[cfg(feature = "test-support")]
    pub fn make_retry_due(&mut self, index: usize) {
        if let Some(DiscoveryEntry { status: DiscoveryStatus::Failed { retry_at, .. }, .. }) = &mut self.entries[index] {
            *retry_at = Some(Instant::now());
        }
    }

    #[cfg(feature = "test-support")]
    pub fn retry_count(&self, index: usize) -> u8 {
        self.entries[index].as_ref().map_or(0, |entry| entry.retries)
    }
}

impl Editor {
    pub(super) fn show_server_explorer(&mut self, root: &mut egui::Ui) {
        match self.vault_path() {
            Ok(path) => self.initialize_vault(&path),
            Err(error) => self.error = Some(error),
        }
        if let Some(worker) = &self.explorer.connection_import_worker {
            match worker.try_recv() {
                Ok(result) => {
                    self.explorer.connection_import_worker = None;
                    let mut messages = result.messages;
                    if result.changed {
                        let saved = self.vault_path().and_then(|path| {
                            let vault = self.server.vault.as_mut().ok_or("The vault was locked during import.")?;
                            if vault.profiles.len() != result.original.len() || vault.profiles.iter().zip(&result.original)
                                .any(|(current, original)| !super::connection_file::same_profile(current, original)
                                    || current.databases != original.databases) {
                                return Err("Saved connections changed during import; import the file again.".into());
                            }
                            let old = std::mem::replace(&mut vault.profiles, result.updated);
                            if let Err(error) = vault.save(&path) {
                                vault.profiles = old;
                                return Err(error);
                            }
                            Ok(())
                        });
                        match saved {
                            Ok(()) => {
                                self.explorer.server_discovery.clear();
                                self.explorer.server_database_selection = None;
                            }
                            Err(error) => {
                                messages.clear();
                                messages.push(format!("No changes were saved: {error}"));
                            }
                        }
                    }
                    if messages.is_empty() { messages.push("The file contains no server connections.".into()); }
                    self.explorer.connection_import_report = Some(messages);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.explorer.connection_import_worker = None;
                    self.error = Some("Connection import worker stopped unexpectedly; no changes were saved.".into());
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(vault) = &self.server.vault {
            self.explorer.server_discovery.sync_profiles(&vault.profiles, &self.settings_path);
        } else {
            self.explorer.server_discovery.clear();
            self.explorer.server_database_selection = None;
            self.explorer.server_removal = None;
        }

        let mut create_diagram = None;
        let mut new_server = false;
        let mut unlock = false;
        let mut import_connections = false;
        let panel = egui::Panel::left("model_explorer")
            .default_size(self.explorer.width)
            .min_size(160.0)
            .show(root, |ui| {
                super::explorer::sidebar_tabs(ui, &mut self.explorer.sidebar_tab);
                ui.horizontal(|ui| {
                    ui.heading("Server explorer");
                    if ui.button("<").on_hover_text("Collapse explorer").clicked() {
                        self.explorer.open = false;
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button("New server connection...").clicked() {
                        new_server = true;
                    }
                    let enabled = self.server.vault.is_some() && self.explorer.connection_import_worker.is_none();
                    if ui.add_enabled(enabled, egui::Button::new("Export connections..."))
                        .on_disabled_hover_text("Unlock the vault and wait for any import to finish.").clicked() {
                        self.explorer.connection_export_confirmation = true;
                    }
                    if ui.add_enabled(enabled, egui::Button::new("Import connections..."))
                        .on_disabled_hover_text("Unlock the vault and wait for any import to finish.").clicked() {
                        import_connections = true;
                    }
                    if ui.checkbox(&mut self.explorer.show_system_databases, "Show system databases").changed()
                        && !self.explorer.show_system_databases
                        && self.explorer.server_database_selection.as_ref().is_some_and(|source| {
                            source.database_name().is_some_and(|name| self.registry.get(source.dbms()).is_system_database(name))
                        })
                    {
                        self.explorer.server_database_selection = None;
                    }
                });
                if self.explorer.connection_import_worker.is_some() {
                    ui.horizontal(|ui| { ui.spinner(); ui.label("Validating imported connections..."); });
                }
                if self.server.worker.is_some() && !self.server.connection_open {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Reading database for diagram...");
                    });
                }
                ui.separator();
                let Some(vault) = self.server.vault.as_ref() else {
                    ui.label("Unlock the credentials vault to see saved servers.");
                    if ui.button("Open credential settings").clicked() {
                        unlock = true;
                    }
                    return;
                };
                if vault.profiles.is_empty() {
                    ui.label("No saved server connections.");
                }
                egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                    for dbms in Dbms::ALL {
                        if !vault.profiles.iter().any(|profile| profile.dbms == dbms) {
                            continue;
                        }
                        let mut clicked = false;
                        let mut header = egui::collapsing_header::CollapsingState::load_with_default_open(
                            ui.ctx(), ui.make_persistent_id(("server_explorer_dbms", dbms)), true,
                        ).show_header(ui, |ui| {
                            let icon = database_type_icon(ui, dbms);
                            let label = ui.add(egui::Label::new(dbms.label()).sense(egui::Sense::click()));
                            clicked = icon.clicked() || label.clicked();
                        });
                        if clicked { header.toggle(); }
                        header.body(|ui| {
                                for (index, profile) in vault.profiles.iter().enumerate().filter(|(_, profile)| profile.dbms == dbms) {
                                    let name = if profile.name.trim().is_empty() { profile.host.as_str() } else { profile.name.trim() };
                                    let header = egui::CollapsingHeader::new(name)
                                        .id_salt(("server_explorer_server", index))
                                        .default_open(true)
                                        .show(ui, |ui| {
                                            ui.small(if matches!(dbms, Dbms::LibSql | Dbms::TursoRemote | Dbms::SurrealDb) { profile.host.clone() } else { format!("{}:{}", profile.host, profile.port) });
                                            let retry = self.explorer.server_discovery.entries[index].as_ref().and_then(|entry| {
                                                if let DiscoveryStatus::Failed { retry_at: Some(at), .. } = &entry.status {
                                                    if *at <= Instant::now() { return Some(entry.retries + 1); }
                                                    ui.ctx().request_repaint_after(at.saturating_duration_since(Instant::now()));
                                                }
                                                None
                                            });
                                            if self.explorer.server_discovery.entries[index].is_none() || retry.is_some() {
                                                let active = self.explorer.server_discovery.entries.iter().flatten()
                                                    .filter(|entry| matches!(entry.status, DiscoveryStatus::Loading(_))).count();
                                                if active < 4 {
                                                    self.explorer.server_discovery.start(index, profile, self.registry.clone(), ui.ctx(), retry.unwrap_or(0));
                                                } else if retry.is_none() {
                                                    ui.small("Waiting to load databases...");
                                                    return;
                                                }
                                            }
                                            let Some(entry) = &self.explorer.server_discovery.entries[index] else { return };
                                            let databases = match &entry.status {
                                                DiscoveryStatus::Loading(_) => {
                                                    ui.horizontal(|ui| { ui.spinner(); ui.small("Loading databases..."); });
                                                    return;
                                                }
                                                DiscoveryStatus::Failed { error, retry_at } => {
                                                    ui.colored_label(ui.visuals().error_fg_color, format!("Could not list databases: {error}"));
                                                    ui.small(if retry_at.is_some() { "Retrying automatically..." } else { "Right-click the server and choose Refresh databases to retry." });
                                                    return;
                                                }
                                                DiscoveryStatus::Ready(databases) => databases,
                                            };
                                            if databases.is_empty() {
                                                ui.small("No databases visible to this login.");
                                            } else if !self.explorer.show_system_databases
                                                && databases.iter().all(|database| self.registry.get(dbms).is_system_database(database)) {
                                                ui.small("No user databases visible to this login.");
                                            }
                                            for database in databases.iter().filter(|database|
                                                self.explorer.show_system_databases || !self.registry.get(dbms).is_system_database(database)
                                            ) {
                                                let mut database_profile = profile.clone();
                                                database_profile.database = database.clone();
                                                let source = crate::diagram::models::DatabaseSource::from_profile(&database_profile);
                                                let response = ui.selectable_label(self.explorer.server_database_selection.as_ref() == Some(&source), database);
                                                if response.clicked() || response.secondary_clicked() {
                                                    self.explorer.server_database_selection = Some(source);
                                                }
                                                response.context_menu(|ui| {
                                                    if ui.button("Create diagram").clicked() {
                                                        create_diagram = Some((index, database.clone()));
                                                        ui.close();
                                                    }
                                                });
                                            }
                                        });
                                    header.header_response.context_menu(|ui| {
                                        if ui.button("Refresh databases").clicked() {
                                            self.explorer.server_discovery.start(index, profile, self.registry.clone(), ui.ctx(), 0);
                                            self.explorer.server_database_selection = None;
                                            ui.close();
                                        }
                                        if ui.button("Remove server connection").clicked() {
                                            self.explorer.server_removal = Some((index, profile.clone()));
                                            ui.close();
                                        }
                                    });
                                }
                            });
                    }
                });
            });
        self.explorer.width = panel.response.rect.width();
        if self.explorer.connection_export_confirmation {
            let response = egui::Modal::new(egui::Id::unique("export_connections_confirmation")).show(root.ctx(), |ui| {
                ui.heading("Export passwords?");
                ui.label("The TOML file will contain passwords in plaintext. Anyone who can read the file can use them. Store it privately.");
                ui.horizontal(|ui| (ui.button("Export").clicked(), ui.button("Cancel").clicked())).inner
            });
            if response.inner.0 {
                self.explorer.connection_export_confirmation = false;
                if let Some(path) = rfd::FileDialog::new().add_filter("TOML", &["toml"])
                    .set_file_name("server-connections.toml").save_file() {
                    let result = self.server.vault.as_ref().ok_or("Unlock the credentials vault first.".to_owned())
                        .and_then(|vault| super::connection_file::export(&vault.profiles, &path));
                    if let Err(error) = result { self.error = Some(error); }
                }
            } else if response.inner.1 || response.should_close() {
                self.explorer.connection_export_confirmation = false;
            }
        }
        if import_connections {
            if let Some(path) = rfd::FileDialog::new().add_filter("TOML", &["toml"]).pick_file() {
                let result = std::fs::read_to_string(&path)
                    .map(zeroize::Zeroizing::new)
                    .map_err(|error| format!("Could not read connection file: {error}"))
                    .and_then(|text| super::connection_file::parse(&text));
                match result {
                    Ok(incoming) => {
                        if let Some(vault) = &self.server.vault {
                            let original = vault.profiles.clone();
                            let registry = self.registry.clone();
                            let ctx = root.ctx().clone();
                            let (tx, rx) = mpsc::channel();
                            std::thread::spawn(move || {
                                let result = super::connection_file::prepare_import(original, incoming,
                                    |profile| registry.get(profile.dbms).list_databases(profile));
                                let _ = tx.send(result);
                                ctx.request_repaint();
                            });
                            self.explorer.connection_import_worker = Some(rx);
                        } else {
                            self.error = Some("Unlock the credentials vault first.".into());
                        }
                    }
                    Err(error) => self.error = Some(error),
                }
            }
        }
        if let Some(messages) = &self.explorer.connection_import_report {
            let response = egui::Modal::new(egui::Id::unique("connection_import_report")).show(root.ctx(), |ui| {
                ui.heading("Connection import results");
                egui::ScrollArea::vertical().max_height(350.0).show(ui, |ui| {
                    for message in messages { ui.label(message); }
                });
                ui.button("OK").clicked()
            });
            if response.inner || response.should_close() { self.explorer.connection_import_report = None; }
        }
        if let Some((index, profile)) = self.explorer.server_removal.clone() {
            let response = egui::Modal::new(egui::Id::unique("remove_server_confirmation")).show(root.ctx(), |ui| {
                ui.heading(format!("Remove {}?", profile.name.trim()));
                ui.label("This removes the saved connection and its credentials, not the server, databases, or diagrams. Diagrams using this connection may need credentials again.");
                ui.horizontal(|ui| (ui.button("Remove connection").clicked(), ui.button("Cancel").clicked())).inner
            });
            if response.inner.0 {
                let result = self.vault_path().and_then(|path| {
                    let vault = self.server.vault.as_mut().ok_or("Unlock the credentials vault first.")?;
                    if !vault.profiles.get(index).is_some_and(|saved| same_connection(saved, &profile)) {
                        return Err("The saved server connection changed; select it again.".into());
                    }
                    let removed = vault.profiles.remove(index);
                    if let Err(error) = vault.save(&path) {
                        vault.profiles.insert(index, removed);
                        return Err(error);
                    }
                    Ok(())
                });
                match result {
                    Ok(()) => {
                        self.explorer.server_discovery.clear();
                        self.explorer.server_database_selection = None;
                    }
                    Err(error) => self.error = Some(error),
                }
                self.explorer.server_removal = None;
            } else if response.inner.1 || response.should_close() {
                self.explorer.server_removal = None;
            }
        }
        if unlock {
            self.server.settings_open = true;
        }
        if let Some((index, database)) = create_diagram {
            if self.server.worker.is_some() || self.database_preview.is_some() || self.import_preview.is_some() || self.server.connection_open {
                self.error = Some("Finish the current import or close the connection window before creating another diagram.".into());
                return;
            }
            let Some(mut profile) = self.server.vault.as_ref().and_then(|vault| vault.profiles.get(index)).cloned() else {
                self.error = Some("The saved server connection is no longer available.".into());
                return;
            };
            profile.database = database;
            super::server::ServerState::start_import(
                &mut self.server.worker, &mut self.server.worker_source, profile, self.registry.clone(), root.ctx(),
            );
        }
        if new_server {
            if self.server.worker.is_some() {
                self.error = Some("Wait for the current database import to finish before opening another connection.".into());
                return;
            }
            self.server.cancel_connection();
            self.server.connection_open = true;
        }
    }
}
