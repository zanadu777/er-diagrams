use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::metadata::CatalogKind;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::Execute;

#[test]
fn role_definitions_and_system_privileges_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    for version in ["25", "3", "4", "5"] {
        let paths =
            ["source", "replay"].map(|part| dir.path().join(format!("{version}-{part}.fdb")));
        for path in &paths {
            if version == "25" {
                std::fs::write(
                    path,
                    include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb"),
                )
                .unwrap();
            } else if version == "3" {
                std::fs::write(
                    path,
                    include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird3.fdb"),
                )
                .unwrap();
            } else if version == "4" {
                std::fs::write(
                    path,
                    include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird4.fdb"),
                )
                .unwrap();
            } else {
                drop(
                    rsfbclient::builder_native()
                        .with_dyn_load(library.to_str().unwrap())
                        .with_embedded()
                        .user("SYSDBA")
                        .db_name(path.to_str().unwrap())
                        .create_database()
                        .unwrap(),
                );
            }
        }
        let mut source =
            er_diagrams::test_support::dbms::firebird::embedded::connect(&paths[0]).unwrap();
        for ddl in ["CREATE ROLE ROLE_EMPTY", "CREATE ROLE \"Mixed Role\""] {
            source
                .execute(ddl, ())
                .unwrap_or_else(|error| panic!("{version}: {ddl}: {error}"));
        }
        if version == "4" || version == "5" {
            source.execute("CREATE ROLE ROLE_PRIV SET SYSTEM PRIVILEGES TO USER_MANAGEMENT, READ_RAW_PAGES, SELECT_ANY_OBJECT_IN_DATABASE", ()).unwrap();
            if version == "5" {
                source
                    .execute(
                        "CREATE ROLE ROLE_NEW SET SYSTEM PRIVILEGES TO PROFILE_ANY_ATTACHMENT",
                        (),
                    )
                    .unwrap();
            }
        }
        drop(source);
        let preview = registry
            .read_source(&system.file_source(paths[0].clone()).unwrap(), None)
            .unwrap();
        preview.require_complete().unwrap();
        if version == "4" || version == "5" {
            let role = preview
                .catalog
                .roles
                .iter()
                .find(|role| role.name == "ROLE_PRIV")
                .unwrap();
            assert_eq!(
                role.system_privileges,
                [
                    "USER_MANAGEMENT",
                    "READ_RAW_PAGES",
                    "SELECT_ANY_OBJECT_IN_DATABASE",
                ]
            );
            if version == "5" {
                assert_eq!(
                    preview
                        .catalog
                        .roles
                        .iter()
                        .find(|role| role.name == "ROLE_NEW")
                        .unwrap()
                        .system_privileges,
                    ["PROFILE_ANY_ATTACHMENT"]
                );
            }
        }
        let schema =
            er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
        let script = generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::Role, None),
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap();
        let mut replay =
            er_diagrams::test_support::dbms::firebird::embedded::connect(&paths[1]).unwrap();
        for statement in script.split(";\n") {
            let ddl = statement
                .lines()
                .filter(|line| !line.starts_with("--"))
                .collect::<Vec<_>>()
                .join("\n");
            let ddl = ddl.trim().trim_end_matches(';').trim();
            if !ddl.is_empty() {
                replay
                    .execute(ddl, ())
                    .unwrap_or_else(|error| panic!("{version}: {ddl}: {error}"));
            }
        }
        drop(replay);
        let actual = registry
            .read_source(&system.file_source(paths[1].clone()).unwrap(), None)
            .unwrap();
        assert!(
            preview.catalog.roles == actual.catalog.roles,
            "{version}: roles changed after replay"
        );
    }
}

#[test]
fn each_documented_system_privilege_maps_to_its_bit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("all-privileges.fdb");
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let mut source = rsfbclient::builder_native()
        .with_dyn_load(library.to_str().unwrap())
        .with_embedded()
        .user("SYSDBA")
        .db_name(path.to_str().unwrap())
        .create_database()
        .unwrap();
    let privileges = [
        "USER_MANAGEMENT",
        "READ_RAW_PAGES",
        "CREATE_USER_TYPES",
        "USE_NBACKUP_UTILITY",
        "CHANGE_SHUTDOWN_MODE",
        "TRACE_ANY_ATTACHMENT",
        "MONITOR_ANY_ATTACHMENT",
        "ACCESS_SHUTDOWN_DATABASE",
        "CREATE_DATABASE",
        "DROP_DATABASE",
        "USE_GBAK_UTILITY",
        "USE_GSTAT_UTILITY",
        "USE_GFIX_UTILITY",
        "IGNORE_DB_TRIGGERS",
        "CHANGE_HEADER_SETTINGS",
        "SELECT_ANY_OBJECT_IN_DATABASE",
        "ACCESS_ANY_OBJECT_IN_DATABASE",
        "MODIFY_ANY_OBJECT_IN_DATABASE",
        "CHANGE_MAPPING_RULES",
        "USE_GRANTED_BY_CLAUSE",
        "GRANT_REVOKE_ON_ANY_OBJECT",
        "GRANT_REVOKE_ANY_DDL_RIGHT",
        "CREATE_PRIVILEGED_ROLES",
        "GET_DBCRYPT_INFO",
        "MODIFY_EXT_CONN_POOL",
        "REPLICATE_INTO_DATABASE",
        "PROFILE_ANY_ATTACHMENT",
    ];
    for (index, privilege) in privileges.iter().enumerate() {
        let ddl = format!("CREATE ROLE ROLE_{index} SET SYSTEM PRIVILEGES TO {privilege}");
        source
            .execute(&ddl, ())
            .unwrap_or_else(|error| panic!("{ddl}: {error}"));
    }
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    preview.require_complete().unwrap();
    for (index, privilege) in privileges.iter().enumerate() {
        let role = preview
            .catalog
            .roles
            .iter()
            .find(|role| role.name == format!("ROLE_{index}"))
            .unwrap();
        assert_eq!(role.system_privileges, [*privilege]);
    }
}

#[test]
fn invalid_role_privileges_block_scripting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("roles.fdb");
    std::fs::write(
        &path,
        include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb"),
    )
    .unwrap();
    let mut source = er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
    source.execute("CREATE ROLE ROLE_TEST", ()).unwrap();
    drop(source);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    let mut schema =
        er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    schema.catalog.roles[0]
        .system_privileges
        .push("USER_MANAGEMENT; DROP TABLE T".into());
    assert!(
        generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::Role, None),
            IdentifierQuoting::WhenNeeded
        )
        .is_err()
    );
    schema.catalog.roles[0].system_privileges.clear();
    schema.catalog.roles[0]
        .unsupported
        .push("unknown system privilege bit 63".into());
    assert!(
        generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::Role, None),
            IdentifierQuoting::WhenNeeded
        )
        .is_err()
    );
}
