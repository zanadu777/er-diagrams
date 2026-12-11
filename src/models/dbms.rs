use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Dbms {
    Sqlite,
    #[default]
    SqlServer,
    PostgreSql,
    MySql,
    MariaDb,
}

impl Dbms {
    pub const ALL: [Self; 5] = [Self::Sqlite, Self::SqlServer, Self::PostgreSql, Self::MySql, Self::MariaDb];

    pub fn label(self) -> &'static str {
        match self {
            Self::Sqlite => "SQLite",
            Self::SqlServer => "SQL Server",
            Self::PostgreSql => "PostgreSQL",
            Self::MySql => "MySQL",
            Self::MariaDb => "MariaDB",
        }
    }

    pub fn default_port(self) -> &'static str {
        match self {
            Self::Sqlite => "",
            Self::SqlServer => "1433",
            Self::PostgreSql => "5432",
            Self::MySql | Self::MariaDb => "3306",
        }
    }
}
