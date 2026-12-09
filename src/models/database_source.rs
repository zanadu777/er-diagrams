use super::Dbms;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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
}

impl DatabaseSource {
    pub fn default_name(&self) -> String {
        match self {
            Self::Sqlite { path } => path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
            Self::SqlServer { profile_name, database, .. } => {
                if profile_name.trim().is_empty() { database.clone() } else { profile_name.clone() }
            }
        }
    }

    pub fn dbms(&self) -> Dbms {
        match self {
            Self::Sqlite { .. } => Dbms::Sqlite,
            Self::SqlServer { .. } => Dbms::SqlServer,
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
    if port.trim() == "1433" {
        format!("{host} / {database}")
    } else {
        format!("{host}:{port} / {database}")
    }
}
