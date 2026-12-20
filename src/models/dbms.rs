use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Dbms {
    Sqlite,
    #[default]
    SqlServer,
    PostgreSql,
    MySql,
    MariaDb,
    ClickHouse,
    Access,
    DuckDb,
    Firebird,
    GlueSql,
    Turso,
    LibSql,
    TursoRemote,
    SurrealDb,
}

impl Dbms {
    pub const ALL: [Self; 14] = [Self::Sqlite, Self::SqlServer, Self::PostgreSql, Self::MySql, Self::MariaDb, Self::ClickHouse, Self::Access, Self::DuckDb, Self::Firebird, Self::GlueSql, Self::Turso, Self::LibSql, Self::TursoRemote, Self::SurrealDb];

    pub fn label(self) -> &'static str {
        match self {
            Self::Sqlite => "SQLite",
            Self::SqlServer => "SQL Server",
            Self::PostgreSql => "PostgreSQL",
            Self::MySql => "MySQL",
            Self::MariaDb => "MariaDB",
            Self::ClickHouse => "ClickHouse",
            Self::Access => "Microsoft Access",
            Self::DuckDb => "DuckDB",
            Self::Firebird => "Firebird",
            Self::GlueSql => "GlueSQL (Redb)",
            Self::Turso => "Turso (local)",
            Self::LibSql => "libSQL (remote)",
            Self::TursoRemote => "Turso (remote)",
            Self::SurrealDb => "SurrealDB (server)",
        }
    }

    pub fn default_port(self) -> &'static str {
        match self {
            Self::Sqlite | Self::Access | Self::DuckDb | Self::GlueSql | Self::Turso => "",
            Self::SqlServer => "1433",
            Self::PostgreSql => "5432",
            Self::MySql | Self::MariaDb => "3306",
            Self::ClickHouse => "8123",
            Self::Firebird => "3050",
            Self::LibSql | Self::TursoRemote => "443",
            Self::SurrealDb => "8000",
        }
    }
}
