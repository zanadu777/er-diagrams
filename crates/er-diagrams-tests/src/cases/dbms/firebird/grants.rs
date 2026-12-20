use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::metadata::CatalogKind;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::Dbms;
use rsfbclient::Execute;

#[test]
fn role_memberships_round_trip() {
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
            let fixture = match version {
                "25" => {
                    Some(&include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb")[..])
                }
                "3" => {
                    Some(&include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird3.fdb")[..])
                }
                "4" => {
                    Some(&include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird4.fdb")[..])
                }
                _ => None,
            };
            if let Some(fixture) = fixture {
                std::fs::write(path, fixture).unwrap();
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
            let mut db =
                er_diagrams::test_support::dbms::firebird::embedded::connect(path).unwrap();
            db.execute("CREATE ROLE \"Mixed Role\"", ()).unwrap();
            if version == "5" {
                db.execute("CREATE ROLE OTHER_ROLE", ()).unwrap();
            }
        }
        let mut source =
            er_diagrams::test_support::dbms::firebird::embedded::connect(&paths[0]).unwrap();
        source
            .execute("GRANT \"Mixed Role\" TO USER BOB WITH ADMIN OPTION", ())
            .unwrap();
        if version == "5" {
            source
                .execute("GRANT DEFAULT \"Mixed Role\" TO USER ALICE", ())
                .unwrap();
            source
                .execute("GRANT \"Mixed Role\" TO ROLE OTHER_ROLE", ())
                .unwrap();
            source.execute("GRANT RDB$ADMIN TO USER CAROL", ()).unwrap();
            source
                .execute(
                    "GRANT \"Mixed Role\" TO USER DELEGATE WITH ADMIN OPTION",
                    (),
                )
                .unwrap();
            source
                .execute("GRANT \"Mixed Role\" TO USER EVE GRANTED BY DELEGATE", ())
                .unwrap();
        }
        drop(source);
        let preview = registry
            .read_source(&system.file_source(paths[0].clone()).unwrap(), None)
            .unwrap();
        preview.require_complete().unwrap();
        assert_eq!(
            preview.catalog.role_grants.len(),
            if version == "5" { 6 } else { 1 }
        );
        let schema =
            er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
        let selected = schema
            .catalog
            .role_grants
            .iter()
            .find(|grant| grant.grantee == "BOB")
            .unwrap()
            .display_name();
        let single = generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::RoleGrant, Some(selected)),
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap();
        assert!(single.contains("WITH ADMIN OPTION"));
        assert!(!single.contains("ALICE"));
        let script = generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::RoleGrant, None),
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
            preview.catalog.role_grants == actual.catalog.role_grants,
            "{version}: role membership changed"
        );
    }
}

#[test]
fn unknown_role_membership_metadata_blocks_scripting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.fdb");
    std::fs::write(
        &path,
        include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb"),
    )
    .unwrap();
    let mut db = er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
    db.execute("CREATE ROLE R_TEST", ()).unwrap();
    db.execute("GRANT R_TEST TO USER BOB", ()).unwrap();
    drop(db);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    let mut schema =
        er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let original = schema.catalog.role_grants[0].clone();
    for mut invalid in [
        {
            let mut grant = original.clone();
            grant.grant_option = Some(9);
            grant
        },
        {
            let mut grant = original.clone();
            grant.grantee_type = None;
            grant
        },
        {
            let mut grant = original.clone();
            grant.object_type = Some(0);
            grant
        },
        {
            let mut grant = original.clone();
            grant.field = Some("UNKNOWN".into());
            grant
        },
        {
            let mut grant = original.clone();
            grant.grantor.clear();
            grant
        },
        {
            let mut grant = original.clone();
            grant.role.push('\0');
            grant
        },
    ] {
        std::mem::swap(&mut schema.catalog.role_grants[0], &mut invalid);
        assert!(
            generate(
                &schema,
                system,
                &ObjectScript::Catalog(CatalogKind::RoleGrant, None),
                IdentifierQuoting::WhenNeeded
            )
            .is_err()
        );
    }
}

#[test]
fn table_and_view_privileges_round_trip() {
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
            let fixture = match version {
                "25" => {
                    Some(&include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb")[..])
                }

                "3" => {
                    Some(&include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird3.fdb")[..])
                }
                "4" => {
                    Some(&include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird4.fdb")[..])
                }
                _ => None,
            };
            if let Some(fixture) = fixture {
                std::fs::write(path, fixture).unwrap();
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
            let mut db =
                er_diagrams::test_support::dbms::firebird::embedded::connect(path).unwrap();
            for ddl in [
                "CREATE TABLE GRANT_T (ID INTEGER, VAL INTEGER)",
                "CREATE VIEW GRANT_V AS SELECT ID, VAL FROM GRANT_T",
                "CREATE ROLE GRANT_R",
                "CREATE PROCEDURE GRANT_P AS BEGIN EXIT; END",
            ] {
                db.execute(ddl, ())
                    .unwrap_or_else(|error| panic!("{version}: {ddl}: {error}"));
            }
        }
        let mut source =
            er_diagrams::test_support::dbms::firebird::embedded::connect(&paths[0]).unwrap();
        for ddl in [
            "GRANT SELECT, INSERT, DELETE ON GRANT_T TO ROLE GRANT_R",
            "GRANT UPDATE (VAL) ON GRANT_T TO USER BOB WITH GRANT OPTION",
            "GRANT REFERENCES (ID) ON GRANT_T TO USER BOB",
            "GRANT SELECT ON GRANT_V TO USER PUBLIC",
            "GRANT SELECT ON GRANT_T TO PROCEDURE GRANT_P",
            "GRANT SELECT ON GRANT_T TO USER ALICE GRANTED BY BOB",
        ] {
            source
                .execute(ddl, ())
                .unwrap_or_else(|error| panic!("{version}: {ddl}: {error}"));
        }
        drop(source);
        let preview = registry
            .read_source(&system.file_source(paths[0].clone()).unwrap(), None)
            .unwrap();
        preview.require_complete().unwrap();
        let grants = preview
            .catalog
            .relation_grants
            .iter()
            .filter(|grant| grant.relation == "GRANT_T" || grant.relation == "GRANT_V")
            .collect::<Vec<_>>();
        assert_eq!(grants.len(), 8, "{version}");
        assert!(grants.iter().any(|grant| grant.grantor == "BOB"));
        let schema =
            er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
        let mut replay =
            er_diagrams::test_support::dbms::firebird::embedded::connect(&paths[1]).unwrap();
        let single = generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::RelationGrant, Some(grants[0].display_name())),
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap();
        assert_eq!(single.matches("GRANT ").count(), 1);
        let script = generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::RelationGrant, None),
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap();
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
        let replayed = actual
            .catalog
            .relation_grants
            .iter()
            .filter(|grant| grant.relation == "GRANT_T" || grant.relation == "GRANT_V")
            .collect::<Vec<_>>();
        assert!(grants == replayed, "{version}: grants changed after replay");
    }
}

#[test]
fn malformed_table_privileges_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid-relation-grant.fdb");
    std::fs::write(
        &path,
        include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb"),
    )
    .unwrap();
    let mut db = er_diagrams::test_support::dbms::firebird::embedded::connect(&path).unwrap();
    db.execute("CREATE TABLE GRANT_T (VAL INTEGER)", ())
        .unwrap();
    db.execute("GRANT UPDATE (VAL) ON GRANT_T TO USER BOB", ())
        .unwrap();
    drop(db);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let system = registry.get(Dbms::Firebird);
    let preview = registry
        .read_source(&system.file_source(path).unwrap(), None)
        .unwrap();
    let mut schema =
        er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
    let index = schema
        .catalog
        .relation_grants
        .iter()
        .position(|grant| grant.relation == "GRANT_T")
        .unwrap();
    let original = schema.catalog.relation_grants[index].clone();
    for invalid in [
        {
            let mut grant = original.clone();
            grant.privilege = "S".into();
            grant
        },
        {
            let mut grant = original.clone();
            grant.grantee_type = Some(999);
            grant
        },
        {
            let mut grant = original.clone();
            grant.grant_option = None;
            grant
        },
        {
            let mut grant = original.clone();
            grant.grantor.clear();
            grant
        },
        {
            let mut grant = original.clone();
            grant.field = Some("VAL\0X".into());
            grant
        },
        {
            let mut grant = original.clone();
            grant.privilege = "U); DROP TABLE X".into();
            grant
        },
    ] {
        schema.catalog.relation_grants[index] = invalid;
        assert!(
            generate(
                &schema,
                system,
                &ObjectScript::Catalog(CatalogKind::RelationGrant, None),
                IdentifierQuoting::WhenNeeded
            )
            .is_err()
        );
    }
}

#[test]
fn object_grants_round_trip() {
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
            let fixture = match version {
                "25" => {
                    Some(&include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird25.fdb")[..])
                }
                "3" => {
                    Some(&include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird3.fdb")[..])
                }
                "4" => {
                    Some(&include_bytes!("..\\..\\..\\..\\fixtures\\firebird\\firebird4.fdb")[..])
                }
                _ => None,
            };
            if let Some(fixture) = fixture {
                std::fs::write(path, fixture).unwrap();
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
            let mut db =
                er_diagrams::test_support::dbms::firebird::embedded::connect(path).unwrap();
            for ddl in [
                "CREATE PROCEDURE \"Test Proc\" AS BEGIN EXIT; END",
                "CREATE PROCEDURE OTHER_PROC AS BEGIN EXIT; END",
                "CREATE SEQUENCE TEST_SEQ",
                "CREATE EXCEPTION TEST_EX 'test'",
                "CREATE ROLE TEST_ROLE",
            ] {
                db.execute(ddl, ())
                    .unwrap_or_else(|e| panic!("{version}: {ddl}: {e}"));
            }
            if version != "25" {
                for ddl in [
                    "CREATE FUNCTION TEST_FUNC RETURNS INTEGER AS BEGIN RETURN 1; END",
                    "CREATE PACKAGE TEST_PACK AS BEGIN PROCEDURE P; END",
                ] {
                    db.execute(ddl, ())
                        .unwrap_or_else(|e| panic!("{version}: {ddl}: {e}"));
                }
            }
        }
        let mut source =
            er_diagrams::test_support::dbms::firebird::embedded::connect(&paths[0]).unwrap();
        for ddl in [
            "GRANT EXECUTE ON PROCEDURE \"Test Proc\" TO USER BOB WITH GRANT OPTION",
            "GRANT EXECUTE ON PROCEDURE \"Test Proc\" TO PROCEDURE OTHER_PROC",
            "GRANT EXECUTE ON PROCEDURE \"Test Proc\" TO USER ALICE GRANTED BY BOB",
        ] {
            source
                .execute(ddl, ())
                .unwrap_or_else(|e| panic!("{version}: {ddl}: {e}"));
        }
        if version != "25" {
            for ddl in [
                "GRANT EXECUTE ON FUNCTION TEST_FUNC TO ROLE TEST_ROLE",
                "GRANT EXECUTE ON PACKAGE TEST_PACK TO USER BOB",
                "GRANT USAGE ON SEQUENCE TEST_SEQ TO USER BOB WITH GRANT OPTION",
                "GRANT USAGE ON EXCEPTION TEST_EX TO PROCEDURE OTHER_PROC",
            ] {
                source
                    .execute(ddl, ())
                    .unwrap_or_else(|e| panic!("{version}: {ddl}: {e}"));
            }
        }
        drop(source);
        let preview = registry
            .read_source(&system.file_source(paths[0].clone()).unwrap(), None)
            .unwrap();
        preview.require_complete().unwrap();
        let grants = &preview.catalog.object_grants;
        assert_eq!(
            grants.len(),
            if version == "25" { 3 } else { 7 },
            "{version}"
        );
        assert!(grants.iter().any(|g| g.grantor == "BOB"));
        let mut schema =
            er_diagrams::test_support::editor::explorer::physical_schema(&preview).unwrap();
        let single = generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::ObjectGrant, Some(grants[0].display_name())),
            IdentifierQuoting::WhenNeeded,
        )
        .unwrap();
        assert_eq!(
            single
                .lines()
                .filter(|line| line.starts_with("GRANT "))
                .count(),
            1
        );
        let script = generate(
            &schema,
            system,
            &ObjectScript::Catalog(CatalogKind::ObjectGrant, None),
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
                    .unwrap_or_else(|e| panic!("{version}: {ddl}: {e}"));
            }
        }
        drop(replay);
        let actual = registry
            .read_source(&system.file_source(paths[1].clone()).unwrap(), None)
            .unwrap();
        assert!(
            grants == &actual.catalog.object_grants,
            "{version}: object privileges changed after replay"
        );
        let original = schema.catalog.object_grants[0].clone();
        for invalid in [
            {
                let mut g = original.clone();
                g.object_type = 999;
                g
            },
            {
                let mut g = original.clone();
                g.privilege = "INVALID".into();
                g
            },
            {
                let mut g = original.clone();
                g.grantee_type = None;
                g
            },
            {
                let mut g = original.clone();
                g.grant_option = None;
                g
            },
            {
                let mut g = original.clone();
                g.field = Some("X".into());
                g
            },
            {
                let mut g = original.clone();
                g.grantor.clear();
                g
            },
            {
                let mut g = original.clone();
                g.object.push('\0');
                g
            },
        ] {
            schema.catalog.object_grants[0] = invalid;
            assert!(
                generate(
                    &schema,
                    system,
                    &ObjectScript::Catalog(CatalogKind::ObjectGrant, None),
                    IdentifierQuoting::WhenNeeded
                )
                .is_err()
            );
        }
    }
}
