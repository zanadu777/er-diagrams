use super::Dbms;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PgSslMode {
    Disable,
    #[default]
    Prefer,
    Require,
}

impl PgSslMode {
    pub const ALL: [Self; 3] = [Self::Require, Self::Prefer, Self::Disable];

    pub fn label(self) -> &'static str {
        match self {
            Self::Disable => "Disable (no TLS)",
            Self::Prefer => "Prefer (TLS when the server offers it)",
            Self::Require => "Require (TLS with certificate validation)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MySqlFlavor {
    MySql,
    MariaDb,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DatabaseSource {
    Sqlite {
        path: PathBuf,
    },
    SqlServer {
        profile_name: String,
        host: String,
        port: String,
        database: String,
        windows_auth: bool,
        ca_file: String,
        trust_server_certificate: bool,
    },
    PostgreSql {
        profile_name: String,
        host: String,
        port: String,
        database: String,
        ssl_mode: PgSslMode,
        ca_file: String,
        trust_server_certificate: bool,
    },
    MySql {
        flavor: MySqlFlavor,
        profile_name: String,
        host: String,
        port: String,
        database: String,
        ssl_mode: PgSslMode,
        ca_file: String,
        trust_server_certificate: bool,
    },
}

impl DatabaseSource {
    pub fn default_name(&self) -> String {
        match self {
            Self::Sqlite { path } => path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
            Self::SqlServer { profile_name, database, .. } | Self::PostgreSql { profile_name, database, .. }
            | Self::MySql { profile_name, database, .. } => {
                if profile_name.trim().is_empty() { database.clone() } else { profile_name.clone() }
            }
        }
    }

    pub fn dbms(&self) -> Dbms {
        match self {
            Self::Sqlite { .. } => Dbms::Sqlite,
            Self::SqlServer { .. } => Dbms::SqlServer,
            Self::PostgreSql { .. } => Dbms::PostgreSql,
            Self::MySql { flavor, .. } => match flavor {
                MySqlFlavor::MySql => Dbms::MySql,
                MySqlFlavor::MariaDb => Dbms::MariaDb,
            },
        }
    }

    pub fn endpoint(&self) -> Option<String> {
        match self {
            Self::Sqlite { .. } => None,
            Self::SqlServer { host, port, database, .. } => Some(sql_server_endpoint(host, port, database)),
            Self::PostgreSql { host, port, database, .. } => Some(server_endpoint(host, port, "5432", database)),
            Self::MySql { host, port, database, .. } => Some(server_endpoint(host, port, "3306", database)),
        }
    }

    /// Connected database of a server source.
    pub fn database_name(&self) -> Option<&str> {
        match self {
            Self::Sqlite { .. } => None,
            Self::SqlServer { database, .. } | Self::PostgreSql { database, .. } | Self::MySql { database, .. } => Some(database),
        }
    }

    /// Host, port and database of a server source.
    pub fn server_address(&self) -> Option<(&str, &str, &str)> {
        match self {
            Self::Sqlite { .. } => None,
            Self::SqlServer { host, port, database, .. } | Self::PostgreSql { host, port, database, .. }
            | Self::MySql { host, port, database, .. } => {
                Some((host, port, database))
            }
        }
    }

    /// Database file of a file-based source.
    pub fn file_path(&self) -> Option<&std::path::Path> {
        match self {
            Self::Sqlite { path } => Some(path),
            Self::SqlServer { .. } | Self::PostgreSql { .. } | Self::MySql { .. } => None,
        }
    }

    /// Saved connection name of a server source.
    pub fn profile_name(&self) -> Option<&str> {
        match self {
            Self::Sqlite { .. } => None,
            Self::SqlServer { profile_name, .. } | Self::PostgreSql { profile_name, .. } | Self::MySql { profile_name, .. } => Some(profile_name),
        }
    }

    /// Connection settings of a server source, without credentials; the
    /// inverse of [`Self::from_profile`].
    pub fn connection_profile(&self) -> Option<crate::vault::Profile> {
        let mut profile = crate::vault::Profile::default();
        profile.dbms = self.dbms();
        match self {
            Self::Sqlite { .. } => return None,
            Self::SqlServer { profile_name, host, port, database, windows_auth, ca_file, trust_server_certificate } => {
                (profile.name, profile.host, profile.port, profile.database) = (profile_name.clone(), host.clone(), port.clone(), database.clone());
                profile.windows_auth = *windows_auth;
                profile.ca_file = ca_file.clone();
                profile.trust_server_certificate = *trust_server_certificate;
            }
            Self::PostgreSql { profile_name, host, port, database, ssl_mode, ca_file, trust_server_certificate }
            | Self::MySql { profile_name, host, port, database, ssl_mode, ca_file, trust_server_certificate, .. } => {
                (profile.name, profile.host, profile.port, profile.database) = (profile_name.clone(), host.clone(), port.clone(), database.clone());
                profile.ssl_mode = *ssl_mode;
                profile.ca_file = ca_file.clone();
                profile.trust_server_certificate = *trust_server_certificate;
            }
        }
        Some(profile)
    }

    pub fn from_profile(profile: &crate::vault::Profile) -> Self {
        match profile.dbms {
            Dbms::MySql | Dbms::MariaDb => Self::MySql {
                flavor: if profile.dbms == Dbms::MySql { MySqlFlavor::MySql } else { MySqlFlavor::MariaDb },
                profile_name: profile.name.trim().to_owned(),
                host: profile.host.clone(),
                port: profile.port.clone(),
                database: profile.database.clone(),
                ssl_mode: profile.ssl_mode,
                ca_file: profile.ca_file.clone(),
                trust_server_certificate: profile.trust_server_certificate,
            },
            Dbms::PostgreSql => Self::PostgreSql {
                profile_name: profile.name.trim().to_owned(),
                host: profile.host.clone(),
                port: profile.port.clone(),
                database: profile.database.clone(),
                ssl_mode: profile.ssl_mode,
                ca_file: profile.ca_file.clone(),
                trust_server_certificate: profile.trust_server_certificate,
            },
            _ => Self::sql_server(profile),
        }
    }

    pub fn sql_server(profile: &crate::vault::Profile) -> Self {
        Self::SqlServer {
            profile_name: profile.name.trim().to_owned(),
            host: profile.host.clone(),
            port: profile.port.clone(),
            database: profile.database.clone(),
            windows_auth: profile.windows_auth,
            ca_file: profile.ca_file.clone(),
            trust_server_certificate: profile.trust_server_certificate,
        }
    }
}

pub fn sql_server_endpoint(host: &str, port: &str, database: &str) -> String {
    server_endpoint(host, port, "1433", database)
}

pub fn server_endpoint(host: &str, port: &str, default_port: &str, database: &str) -> String {
    if port.trim() == default_port {
        format!("{host} / {database}")
    } else {
        format!("{host}:{port} / {database}")
    }
}
