use crate::diagram::models::{Dbms, PgSslMode};
use crate::vault::Profile;
use serde::{Deserialize, Serialize};
use std::{io::Write, path::Path};
use zeroize::{Zeroize, Zeroizing};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConnectionFile {
    #[serde(default)]
    server: Vec<FileServer>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileServer {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    host: String,
    port: u16,
    authentication: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    password: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    database: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    namespace: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    ca_file: String,
    #[serde(default)]
    trust_server_certificate: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ssl_mode: Option<String>,
}

impl Drop for FileServer {
    fn drop(&mut self) {
        self.password.zeroize();
    }
}

fn kind(dbms: Dbms) -> Result<&'static str, String> {
    match dbms {
        Dbms::SqlServer => Ok("SQL Server"),
        Dbms::PostgreSql => Ok("PostgreSQL"),
        Dbms::MySql => Ok("MySQL"),
        Dbms::MariaDb => Ok("MariaDB"),
        Dbms::ClickHouse => Ok("ClickHouse"),
        Dbms::Firebird => Ok("Firebird"),
        Dbms::LibSql => Ok("libSQL"),
        Dbms::TursoRemote => Ok("Turso (remote)"),
        Dbms::SurrealDb => Ok("SurrealDB"),
        _ => Err("File-based databases cannot be exported as server connections.".into()),
    }
}

pub fn same_identity(a: &Profile, b: &Profile) -> bool {
    a.dbms == b.dbms && a.name.trim().eq_ignore_ascii_case(b.name.trim())
}

pub fn same_profile(a: &Profile, b: &Profile) -> bool {
    a.name == b.name && a.dbms == b.dbms && a.host == b.host && a.port == b.port
        && a.database == b.database && (a.dbms != Dbms::SurrealDb || a.namespace == b.namespace) && a.username == b.username && a.password == b.password
        && a.windows_auth == b.windows_auth
        && (matches!(a.dbms, Dbms::Firebird | Dbms::LibSql | Dbms::TursoRemote | Dbms::SurrealDb) || (a.ca_file == b.ca_file && a.trust_server_certificate == b.trust_server_certificate))
        && (matches!(a.dbms, Dbms::SqlServer | Dbms::Firebird | Dbms::LibSql | Dbms::TursoRemote | Dbms::SurrealDb) || a.ssl_mode == b.ssl_mode)
}

pub fn parse(input: &str) -> Result<Vec<Profile>, String> {
    let file: ConnectionFile = toml::from_str(input).map_err(|error: toml::de::Error| {
        let line = error.span().map(|span| input[..span.start.min(input.len())].bytes().filter(|b| *b == b'\n').count() + 1);
        match line {
            Some(line) => format!("Invalid connection TOML near line {line}; check field names, values and quoting."),
            None => "Invalid connection TOML; check field names, values and quoting.".into(),
        }
    })?;
    let mut profiles = Vec::new();
    for (index, server) in file.server.iter().enumerate() {
        let fail = |message: &str| format!("Server entry {}: {message}", index + 1);
        let dbms = match server.kind.trim().to_ascii_lowercase().as_str() {
            "sql server" => Dbms::SqlServer, "postgresql" => Dbms::PostgreSql,
            "mysql" => Dbms::MySql, "mariadb" => Dbms::MariaDb, "clickhouse" => Dbms::ClickHouse, "firebird" => Dbms::Firebird, "libsql" => Dbms::LibSql,
            "turso (remote)" => Dbms::TursoRemote,
            "surrealdb" => Dbms::SurrealDb,
            _ => return Err(fail("Unsupported database type.")),
        };
        let windows_auth = match server.authentication.trim().to_ascii_lowercase().as_str() {
            "integrated" if dbms == Dbms::SqlServer => true,
            "token" if matches!(dbms, Dbms::LibSql | Dbms::TursoRemote) => false,
            "password" if !matches!(dbms, Dbms::LibSql | Dbms::TursoRemote) => false,
            "integrated" => return Err(fail("Integrated authentication is only supported for SQL Server.")),
            _ => return Err(fail("Authentication must match the database type: 'password', 'integrated', or 'token'.")),
        };
        if server.name.trim().is_empty() || server.host.trim().is_empty() || server.port == 0 {
            return Err(fail("Name, host and a nonzero TCP port are required."));
        }
        if !windows_auth && !matches!(dbms, Dbms::LibSql | Dbms::TursoRemote) && server.username.trim().is_empty() {
            return Err(fail("Username is required for password authentication."));
        }
        if !windows_auth && server.password.is_none() {
            return Err(fail("Password is required for password authentication; use an empty string if the password is empty."));
        }
        if dbms == Dbms::Firebird && server.database.trim().is_empty() {
            return Err(fail("Firebird requires a database path or alias."));
        }
        if matches!(dbms, Dbms::Firebird | Dbms::LibSql | Dbms::TursoRemote | Dbms::SurrealDb) && (server.ssl_mode.is_some() || !server.ca_file.is_empty() || server.trust_server_certificate) {
            return Err(fail(if dbms == Dbms::Firebird { "Firebird does not use TLS certificate settings." } else { "This database does not use custom TLS certificate settings." }));
        }
        let ssl_mode = match server.ssl_mode.as_deref() {
            None if dbms == Dbms::ClickHouse => PgSslMode::Require,
            None | Some("prefer") => PgSslMode::Prefer,
            Some("disable") => PgSslMode::Disable,
            Some("require") => PgSslMode::Require,
            _ => return Err(fail("SSL mode must be 'disable', 'prefer' or 'require'.")),
        };
        if dbms == Dbms::SqlServer && server.ssl_mode.is_some() {
            return Err(fail("SQL Server does not use ssl_mode."));
        }
        if dbms == Dbms::ClickHouse && ssl_mode == PgSslMode::Prefer {
            return Err(fail("ClickHouse requires ssl_mode 'disable' (HTTP) or 'require' (HTTPS)."));
        }
        let profile = Profile {
            name: server.name.trim().to_owned(), dbms, host: server.host.clone(),
            port: server.port.to_string(), database: server.database.clone(), namespace: server.namespace.clone(), databases: Vec::new(),
            username: server.username.clone(), password: server.password.clone().unwrap_or_default(), windows_auth,
            ca_file: server.ca_file.clone(), trust_server_certificate: server.trust_server_certificate, ssl_mode,
        };
        if dbms == Dbms::LibSql {
            crate::dbms::libsql::validate_profile(&profile).map_err(|error| fail(&error))?;
        } else if dbms == Dbms::TursoRemote {
            crate::dbms::turso_remote::validate_profile(&profile).map_err(|error| fail(&error))?;
        } else if dbms == Dbms::SurrealDb {
            crate::dbms::surrealdb::validate_profile(&profile).map_err(|error| fail(&error))?;
        } else if !profile.namespace.is_empty() {
            return Err(fail("Namespace is only supported for SurrealDB."));
        }
        if profiles.iter().any(|other| same_identity(other, &profile)) {
            return Err(fail("Duplicate database type and server name in the file."));
        }
        profiles.push(profile);
    }
    Ok(profiles)
}

pub fn export(profiles: &[Profile], path: &Path) -> Result<(), String> {
    let mut servers = Vec::with_capacity(profiles.len());
    for profile in profiles {
        if profile.dbms == Dbms::LibSql {
            crate::dbms::libsql::validate_profile(profile)?;
        } else if profile.dbms == Dbms::TursoRemote {
            crate::dbms::turso_remote::validate_profile(profile)?;
        } else if profile.dbms == Dbms::SurrealDb {
            crate::dbms::surrealdb::validate_profile(profile)?;
        }
        let port = profile.port.trim().parse::<u16>().ok().filter(|port| *port != 0)
            .ok_or_else(|| format!("Cannot export {}: invalid TCP port.", profile.name))?;
        servers.push(FileServer {
            name: profile.name.clone(), kind: kind(profile.dbms)?.into(), host: profile.host.clone(), port,
            authentication: if matches!(profile.dbms, Dbms::LibSql | Dbms::TursoRemote) { "token" } else if profile.windows_auth { "integrated" } else { "password" }.into(),
            username: profile.username.clone(),
            password: if profile.windows_auth && profile.password.is_empty() { None } else { Some(profile.password.clone()) },
            database: profile.database.clone(),
            namespace: if profile.dbms == Dbms::SurrealDb { profile.namespace.clone() } else { String::new() },
            ca_file: if matches!(profile.dbms, Dbms::Firebird | Dbms::LibSql | Dbms::TursoRemote | Dbms::SurrealDb) { String::new() } else { profile.ca_file.clone() },
            trust_server_certificate: !matches!(profile.dbms, Dbms::Firebird | Dbms::LibSql | Dbms::TursoRemote | Dbms::SurrealDb) && profile.trust_server_certificate,
            ssl_mode: if matches!(profile.dbms, Dbms::SqlServer | Dbms::Firebird | Dbms::LibSql | Dbms::TursoRemote | Dbms::SurrealDb) { None } else {
                Some(match profile.ssl_mode { PgSslMode::Disable => "disable", PgSslMode::Prefer => "prefer", PgSslMode::Require => "require" }.into())
            },
        });
    }
    let text = Zeroizing::new(toml::to_string_pretty(&ConnectionFile { server: servers })
        .map_err(|_| "Could not serialize connections.".to_owned())?);
    let parent = path.parent().ok_or("Invalid export path.")?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| format!("Could not create export file: {e}"))?;
    temp.write_all(b"# Contains plaintext passwords. Keep this file private.\n")
        .and_then(|_| temp.write_all(text.as_bytes()))
        .and_then(|_| temp.flush())
        .map_err(|e| format!("Could not write export file: {e}"))?;
    temp.persist(path).map_err(|e| format!("Could not save export file: {}", e.error))?;
    Ok(())
}

pub struct ImportResult {
    pub original: Vec<Profile>,
    pub updated: Vec<Profile>,
    pub messages: Vec<String>,
    pub changed: bool,
}

pub fn prepare_import(
    original: Vec<Profile>,
    incoming: Vec<Profile>,
    discover: impl Fn(&Profile) -> Result<Vec<String>, String>,
) -> ImportResult {
    let mut updated = original.clone();
    let mut messages = Vec::new();
    let mut changed = false;
    for mut profile in incoming {
        let label = format!("{} / {}", profile.dbms.label(), profile.name);
        let matches: Vec<_> = original.iter().enumerate().filter(|(_, old)| same_identity(old, &profile)).collect();
        if matches.len() > 1 {
            messages.push(format!("{label}: skipped; multiple saved connections have this name and type."));
            continue;
        }
        let old = matches.first().map(|(_, old)| *old);
        if old.is_some_and(|old| same_profile(old, &profile)) {
            messages.push(format!("{label}: unchanged."));
            continue;
        }
        if old.is_none() {
            updated.push(profile);
            messages.push(format!("{label}: added."));
            changed = true;
            continue;
        }
        let redact = |error: String| {
            let mut error = error;
            for password in [Some(profile.password.as_str()), old.map(|item| item.password.as_str())].into_iter().flatten() {
                if !password.is_empty() { error = error.replace(password, "[redacted]"); }
            }
            error
        };
        let new_databases = match discover(&profile) {
            Ok(databases) => databases,
            Err(error) => {
                messages.push(format!("{label}: not imported; new connection failed: {}", redact(error)));
                continue;
            }
        };
        if let Some(old) = old {
            let same_namespace = old.dbms != Dbms::SurrealDb || old.namespace == profile.namespace;
            if same_namespace {
                match discover(old) {
                    Ok(old_databases) => {
                        let missing: Vec<_> = old_databases.iter().filter(|name| !new_databases.contains(name)).collect();
                        if !missing.is_empty() {
                            messages.push(format!("{label}: not updated; new connection cannot see: {}.",
                                missing.iter().map(|name| name.as_str()).collect::<Vec<_>>().join(", ")));
                            continue;
                        }
                    }
                    Err(error) => messages.push(format!("{label}: old connection failed ({}); new connection succeeded.", redact(error))),
                }
                profile.databases.clone_from(&old.databases);
                if !old.database.trim().is_empty() && !profile.databases.contains(&old.database) {
                    profile.databases.push(old.database.clone());
                }
            } else {
                profile.databases.clear();
            }
            if old.dbms == Dbms::SqlServer { profile.ssl_mode = old.ssl_mode; }
            let index = matches[0].0;
            updated[index] = profile;
            messages.push(format!("{label}: updated."));
        }
        changed = true;
    }
    ImportResult { original, updated, messages, changed }
}
