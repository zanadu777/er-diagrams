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
    Access {
        path: PathBuf,
    },
    DuckDb {
        path: PathBuf,
    },
    GlueSql {
        path: PathBuf,
    },
    Turso {
        path: PathBuf,
    },
    FirebirdFile {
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
    ClickHouse {
        profile_name: String, host: String, port: String, database: String,
        ssl_mode: PgSslMode, ca_file: String, trust_server_certificate: bool,
    },
    Firebird { profile_name: String, host: String, port: String, database: String },
    LibSql { profile_name: String, host: String, port: String, database: String },
    TursoRemote { profile_name: String, host: String, port: String, database: String },
    SurrealDb { profile_name: String, host: String, port: String, namespace: String, database: String },
}

impl DatabaseSource {
    pub fn default_name(&self) -> String {
        match self {
            Self::Sqlite { path } | Self::Access { path } | Self::DuckDb { path } | Self::GlueSql { path } | Self::Turso { path } | Self::FirebirdFile { path } => path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
            Self::SqlServer { profile_name, database, .. } | Self::PostgreSql { profile_name, database, .. }
            | Self::MySql { profile_name, database, .. } | Self::ClickHouse { profile_name, database, .. } | Self::Firebird { profile_name, database, .. } | Self::LibSql { profile_name, database, .. } | Self::TursoRemote { profile_name, database, .. } | Self::SurrealDb { profile_name, database, .. } => {
                if profile_name.trim().is_empty() { database.clone() } else { profile_name.clone() }
            }
        }
    }

    pub fn dbms(&self) -> Dbms {
        match self {
            Self::Sqlite { .. } => Dbms::Sqlite,
            Self::Access { .. } => Dbms::Access,
            Self::DuckDb { .. } => Dbms::DuckDb,
            Self::GlueSql { .. } => Dbms::GlueSql,
            Self::Turso { .. } => Dbms::Turso,
            Self::LibSql { .. } => Dbms::LibSql,
            Self::TursoRemote { .. } => Dbms::TursoRemote,
            Self::SurrealDb { .. } => Dbms::SurrealDb,
            Self::Firebird { .. } | Self::FirebirdFile { .. } => Dbms::Firebird,
            Self::SqlServer { .. } => Dbms::SqlServer,
            Self::PostgreSql { .. } => Dbms::PostgreSql,
            Self::MySql { flavor, .. } => match flavor {
                MySqlFlavor::MySql => Dbms::MySql,
                MySqlFlavor::MariaDb => Dbms::MariaDb,
            },
            Self::ClickHouse { .. } => Dbms::ClickHouse,
        }
    }

    pub fn endpoint(&self) -> Option<String> {
        match self {
            Self::Sqlite { .. } | Self::Access { .. } | Self::DuckDb { .. } | Self::GlueSql { .. } | Self::Turso { .. } | Self::FirebirdFile { .. } => None,
            Self::SqlServer { host, port, database, .. } => Some(sql_server_endpoint(host, port, database)),
            Self::PostgreSql { host, port, database, .. } => Some(server_endpoint(host, port, "5432", database)),
            Self::MySql { host, port, database, .. } => Some(server_endpoint(host, port, "3306", database)),
            Self::ClickHouse { host, port, database, .. } => Some(server_endpoint(host, port, "8123", database)),
            Self::Firebird { host, port, database, .. } => Some(server_endpoint(host, port, "3050", database)),
            Self::LibSql { host, database, .. } | Self::TursoRemote { host, database, .. } => Some(format!("{host} / {database}")),
            Self::SurrealDb { host, namespace, database, .. } => Some(format!("{host} / {namespace} / {database}")),
        }
    }

    /// Connected database of a server source.
    pub fn database_name(&self) -> Option<&str> {
        match self {
            Self::Sqlite { .. } | Self::Access { .. } | Self::DuckDb { .. } | Self::GlueSql { .. } | Self::Turso { .. } | Self::FirebirdFile { .. } => None,
            Self::SqlServer { database, .. } | Self::PostgreSql { database, .. } | Self::MySql { database, .. } | Self::ClickHouse { database, .. } | Self::Firebird { database, .. } | Self::LibSql { database, .. } | Self::TursoRemote { database, .. } | Self::SurrealDb { database, .. } => Some(database),
        }
    }

    /// Host, port and database of a server source.
    pub fn server_address(&self) -> Option<(&str, &str, &str)> {
        match self {
            Self::Sqlite { .. } | Self::Access { .. } | Self::DuckDb { .. } | Self::GlueSql { .. } | Self::Turso { .. } | Self::FirebirdFile { .. } => None,
            Self::SqlServer { host, port, database, .. } | Self::PostgreSql { host, port, database, .. }
            | Self::MySql { host, port, database, .. } | Self::ClickHouse { host, port, database, .. } | Self::Firebird { host, port, database, .. } | Self::LibSql { host, port, database, .. } | Self::TursoRemote { host, port, database, .. } | Self::SurrealDb { host, port, database, .. } => {
                Some((host, port, database))
            }
        }
    }

    /// Database file of a file-based source.
    pub fn file_path(&self) -> Option<&std::path::Path> {
        match self {
            Self::Sqlite { path } | Self::Access { path } | Self::DuckDb { path } | Self::GlueSql { path } | Self::Turso { path } | Self::FirebirdFile { path } => Some(path),
            Self::SqlServer { .. } | Self::PostgreSql { .. } | Self::MySql { .. } | Self::ClickHouse { .. } | Self::Firebird { .. } | Self::LibSql { .. } | Self::TursoRemote { .. } | Self::SurrealDb { .. } => None,
        }
    }

    /// Saved connection name of a server source.
    pub fn profile_name(&self) -> Option<&str> {
        match self {
            Self::Sqlite { .. } | Self::Access { .. } | Self::DuckDb { .. } | Self::GlueSql { .. } | Self::Turso { .. } | Self::FirebirdFile { .. } => None,
            Self::SqlServer { profile_name, .. } | Self::PostgreSql { profile_name, .. } | Self::MySql { profile_name, .. } | Self::ClickHouse { profile_name, .. } | Self::Firebird { profile_name, .. } | Self::LibSql { profile_name, .. } | Self::TursoRemote { profile_name, .. } | Self::SurrealDb { profile_name, .. } => Some(profile_name),
        }
    }

    /// Connection settings of a server source, without credentials; the
    /// inverse of [`Self::from_profile`].
    pub fn connection_profile(&self) -> Option<crate::vault::Profile> {
        let mut profile = crate::vault::Profile::default();
        profile.dbms = self.dbms();
        match self {
            Self::Sqlite { .. } | Self::Access { .. } | Self::DuckDb { .. } | Self::GlueSql { .. } | Self::Turso { .. } | Self::FirebirdFile { .. } => return None,
            Self::Firebird { profile_name, host, port, database } | Self::LibSql { profile_name, host, port, database } | Self::TursoRemote { profile_name, host, port, database } => {
                (profile.name, profile.host, profile.port, profile.database) = (profile_name.clone(), host.clone(), port.clone(), database.clone());
                profile.windows_auth = false;
            }
            Self::SurrealDb { profile_name, host, port, namespace, database } => {
                (profile.name, profile.host, profile.port, profile.namespace, profile.database) = (profile_name.clone(), host.clone(), port.clone(), namespace.clone(), database.clone());
                profile.windows_auth = false;
            }
            Self::SqlServer { profile_name, host, port, database, windows_auth, ca_file, trust_server_certificate } => {
                (profile.name, profile.host, profile.port, profile.database) = (profile_name.clone(), host.clone(), port.clone(), database.clone());
                profile.windows_auth = *windows_auth;
                profile.ca_file = ca_file.clone();
                profile.trust_server_certificate = *trust_server_certificate;
            }
            Self::PostgreSql { profile_name, host, port, database, ssl_mode, ca_file, trust_server_certificate }
            | Self::MySql { profile_name, host, port, database, ssl_mode, ca_file, trust_server_certificate, .. }
            | Self::ClickHouse { profile_name, host, port, database, ssl_mode, ca_file, trust_server_certificate } => {
                (profile.name, profile.host, profile.port, profile.database) = (profile_name.clone(), host.clone(), port.clone(), database.clone());
                profile.windows_auth = false;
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
            Dbms::ClickHouse => Self::ClickHouse {
                profile_name: profile.name.trim().to_owned(), host: profile.host.clone(),
                port: profile.port.clone(), database: profile.database.clone(),
                ssl_mode: profile.ssl_mode, ca_file: profile.ca_file.clone(),
                trust_server_certificate: profile.trust_server_certificate,
            },
            Dbms::Firebird => Self::Firebird { profile_name: profile.name.trim().to_owned(), host: profile.host.clone(), port: profile.port.clone(), database: profile.database.clone() },
            Dbms::LibSql => Self::LibSql { profile_name: profile.name.trim().to_owned(), host: profile.host.clone(), port: profile.port.clone(), database: profile.database.clone() },
            Dbms::TursoRemote => Self::TursoRemote { profile_name: profile.name.trim().to_owned(), host: profile.host.clone(), port: profile.port.clone(), database: profile.database.clone() },
            Dbms::SurrealDb => Self::SurrealDb { profile_name: profile.name.trim().to_owned(), host: profile.host.clone(), port: profile.port.clone(), namespace: profile.namespace.clone(), database: profile.database.clone() },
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
