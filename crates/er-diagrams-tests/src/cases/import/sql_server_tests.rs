use super::*;

#[test]
fn cross_database_catalog_names_are_escaped() {
    assert_eq!(database_catalog_prefix("odd]name"), "[odd]]name].");
}

#[test]
fn foreign_key_catalog_ordinals_are_preserved_and_validated() {
    let part = foreign_key_part(42, 2, 3).unwrap();
    assert_eq!(
        (part.group.as_str(), part.ordinal, part.count),
        ("42", 1, 3)
    );
    for (ordinal, count) in [(0, 1), (-1, 1), (2, 1), (1, 0), (i32::MIN, 1)] {
        assert!(foreign_key_part(42, ordinal, count).is_err());
    }
}

#[test]
fn physical_types_preserve_database_lengths_precision_and_scale() {
    assert_eq!(native_type("nvarchar", 80, 0, 0), "nvarchar(40)");
    assert_eq!(native_type("varchar", -1, 0, 0), "varchar(max)");
    assert_eq!(native_type("varbinary", 64, 0, 0), "varbinary(64)");
    assert_eq!(native_type("decimal", 0, 18, 4), "decimal(18,4)");
    assert_eq!(native_type("datetime2", 0, 0, 7), "datetime2(7)");
    assert_eq!(native_type("int", 4, 10, 0), "int");
}

#[test]
fn tls_validation_is_default_and_bypass_is_explicit() {
    let mut profile = Profile::default();
    let mut config = Config::new();
    configure_tls(&mut config, &profile);
    assert!(format!("{config:?}").contains("trust: Default"));
    assert!(format!("{config:?}").contains("encryption: Required"));

    profile.ca_file = "private-ca.pem".into();
    let mut config = Config::new();
    configure_tls(&mut config, &profile);
    assert!(format!("{config:?}").contains("CaCertificateLocation"));

    profile.trust_server_certificate = true;
    let mut config = Config::new();
    configure_tls(&mut config, &profile);
    assert!(format!("{config:?}").contains("trust: TrustAll"));
    assert!(format!("{config:?}").contains("encryption: Required"));

    profile.trust_server_certificate = false;
    let mut config = Config::new();
    configure_tls(&mut config, &profile);
    assert!(format!("{config:?}").contains("CaCertificateLocation"));
}

#[test]
fn maps_declared_character_and_binary_lengths() {
    assert_eq!(
        logical_type("nvarchar", 100, 0, 0),
        ("TEXT".into(), Some(50))
    );
    assert_eq!(logical_type("varchar", -1, 0, 0), ("TEXT".into(), None));
    assert_eq!(
        logical_type("varbinary", 64, 0, 0),
        ("BINARY".into(), Some(64))
    );
    assert_eq!(
        logical_type("decimal", 9, 18, 2),
        ("DECIMAL(18,2)".into(), None)
    );
    assert_eq!(
        logical_type("custom_type", 20, 0, 0),
        ("custom_type".into(), None)
    );
}

#[test]
fn logical_mapping_uses_database_independent_type_names() {
    for (native, bytes, precision, scale, expected) in [
        ("nvarchar", 100, 0, 0, ("TEXT", Some(50))),
        ("numeric", 9, 18, 2, ("DECIMAL(18,2)", None)),
        ("money", 8, 19, 4, ("DECIMAL(19,4)", None)),
        ("smallmoney", 4, 10, 4, ("DECIMAL(10,4)", None)),
        ("rowversion", 8, 0, 0, ("BINARY", Some(8))),
        ("image", 16, 0, 0, ("BINARY", None)),
    ] {
        let (name, length) = logical_type(native, bytes, precision, scale);
        assert_eq!((name.as_str(), length), expected);
        er_diagrams::test_support::logical_types::validate_definition(&name, length).unwrap();
    }
}

#[test]
fn rejects_incomplete_connection_without_network_access() {
    let mut profile = Profile::default();
    assert!(import(&profile).is_err());
    profile.host = "localhost".into();
    profile.database = "test".into();
    profile.port = "invalid".into();
    assert!(import(&profile).is_err());
    profile.port = "1433".into();
    profile.windows_auth = false;
    assert!(import(&profile).is_err());
}

#[test]
fn connection_errors_identify_the_endpoint_without_credentials() {
    let mut profile = Profile::default();
    profile.host = "Laurelin".into();
    profile.database = "AdventureWorks2025".into();
    profile.username = "private_user".into();
    profile.password = "private_password".into();
    let lookup = connection_error(&profile, &std::io::Error::from_raw_os_error(11001));
    assert!(lookup.contains("Laurelin"));
    assert!(lookup.contains("AdventureWorks2025"));
    assert!(lookup.contains("Changing credentials will not fix"));
    let refused = connection_error(
        &profile,
        &std::io::Error::from(std::io::ErrorKind::ConnectionRefused),
    );
    assert!(refused.contains("Laurelin:1433 / AdventureWorks2025"));
    for error in [lookup, refused] {
        assert!(!error.contains("private_user"));
        assert!(!error.contains("private_password"));
    }
}

#[test]
fn reports_a_connection_that_drops_during_login() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        drop(socket);
    });
    let mut profile = Profile::default();
    profile.host = "127.0.0.1".into();
    profile.port = port.to_string();
    profile.database = "test".into();
    profile.windows_auth = false;
    profile.username = "user".into();
    profile.password = "password".into();
    let error = import(&profile).err().unwrap();
    assert!(error.contains("SQL Server login failed"), "{error}");
    assert!(!error.contains("password"));
    server.join().unwrap();
}
