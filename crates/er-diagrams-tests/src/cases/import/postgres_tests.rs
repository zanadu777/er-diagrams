use super::*;
use er_diagrams::test_support::{diagram::models::{Dbms, PgSslMode}, vault::Profile};

#[test]
fn pagila_base_types_map_to_logical_types() {
    assert_eq!(logical_type("varchar", 49, false, false), ("TEXT".into(), Some(45)));
    assert_eq!(logical_type("bpchar", 24, false, false), ("TEXT".into(), Some(20)));
    assert_eq!(logical_type("varchar", -1, false, false), ("TEXT".into(), None));
    assert_eq!(logical_type("text", -1, false, false), ("TEXT".into(), None));
    assert_eq!(logical_type("int2", -1, false, false), ("INTEGER".into(), None));
    assert_eq!(logical_type("int4", -1, false, false), ("INTEGER".into(), None));
    assert_eq!(logical_type("bool", -1, false, false), ("BOOLEAN".into(), None));
    assert_eq!(logical_type("numeric", (5 << 16 | 2) + 4, false, false), ("DECIMAL(5,2)".into(), None));
    assert_eq!(logical_type("numeric", (60 << 16) + 4, false, false), ("DECIMAL".into(), None));
    assert_eq!(logical_type("numeric", -1, false, false), ("DECIMAL".into(), None));
    assert_eq!(logical_type("timestamptz", -1, false, false), ("DATETIME".into(), None));
    assert_eq!(logical_type("date", -1, false, false), ("DATE".into(), None));
    assert_eq!(logical_type("bytea", -1, false, false), ("BINARY".into(), None));
    assert_eq!(logical_type("uuid", -1, false, false), ("UUID".into(), None));
    assert_eq!(logical_type("tsvector", -1, false, false), ("TEXT".into(), None));
    assert_eq!(logical_type("text", -1, true, false), ("TEXT".into(), None));
    assert_eq!(logical_type("mpaa_rating", -1, false, true), ("TEXT".into(), None));
}

#[test]
fn catalog_queries_cover_user_tables_keys_and_views() {
    let columns = columns_sql();
    assert!(columns.contains("relkind IN ('r', 'p')") && columns.contains("NOT c.relispartition"), "{columns}");
    assert!(columns.contains("format_type(a.atttypid, a.atttypmod)"), "{columns}");
    assert!(columns.contains("'pg_catalog', 'information_schema'"), "{columns}");
    assert!(foreign_keys_sql().contains("unnest(k.conkey, k.confkey) WITH ORDINALITY"));
    let views = views_sql();
    assert!(views.contains("relkind IN ('v', 'm')") && views.contains("pg_get_viewdef"), "{views}");
}

#[test]
fn connection_settings_are_validated_and_mapped() {
    let mut profile = Profile::default();
    profile.dbms = Dbms::PostgreSql;
    profile.host = "localhost".into();
    profile.port = "5432".into();
    profile.database = "pagila".into();
    profile.username = "postgres".into();
    profile.windows_auth = false;
    profile.ssl_mode = PgSslMode::Require;
    let settings = config(&profile).unwrap();
    assert_eq!(settings.get_dbname(), Some("pagila"));
    assert_eq!(settings.get_ports(), &[5432]);
    assert_eq!(settings.get_ssl_mode(), tokio_postgres::config::SslMode::Require);
    profile.ssl_mode = PgSslMode::Disable;
    assert_eq!(config_ssl(&profile), tokio_postgres::config::SslMode::Disable);
    profile.port = "0".into();
    assert!(config(&profile).is_err());
    profile.port = "abc".into();
    assert!(config(&profile).is_err());
    profile.port = "5432".into();
    profile.username.clear();
    assert!(config(&profile).is_err());
    profile.username = "postgres".into();
    profile.database.clear();
    assert!(config(&profile).is_err());
}

fn config_ssl(profile: &Profile) -> tokio_postgres::config::SslMode {
    config(profile).unwrap().get_ssl_mode()
}
