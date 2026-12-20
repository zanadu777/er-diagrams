#[cfg(all(windows, target_arch = "x86_64"))]
use super::table;
use er_diagrams::test_support::ddl::identifier_quoting::IdentifierQuoting;
use er_diagrams::test_support::ddl::object_script::{ObjectScript, generate};
use er_diagrams::test_support::diagram::models::Dbms;

#[test]
#[cfg(all(windows, target_arch = "x86_64"))]
fn firebird_domains_arrays_and_packaged_routines() {
    use rsfbclient::Execute;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("firebird-domains.fdb");
    let library = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("firebird")
        .join("5")
        .join("fbclient.dll");
    let mut connection = rsfbclient::builder_native()
        .with_dyn_load(library.to_str().unwrap())
        .with_embedded()
        .user("SYSDBA")
        .db_name(path.to_str().unwrap())
        .create_database()
        .unwrap();
    connection
        .execute(
            "CREATE DOMAIN COLLATE_DOMAIN AS VARCHAR(40) CHARACTER SET UTF8 COLLATE UNICODE_CI",
            (),
        )
        .unwrap();
    drop(connection);
    let registry = er_diagrams::test_support::dbms::Registry::builtin();
    let source = registry
        .get(Dbms::Firebird)
        .file_source(path.clone())
        .unwrap();
    let mut connection = rsfbclient::builder_native()
        .with_dyn_load(library.to_str().unwrap())
        .with_embedded()
        .user("SYSDBA")
        .db_name(path.to_str().unwrap())
        .connect()
        .unwrap();
    connection
        .execute(
            "CREATE DOMAIN POSITIVE_INT AS INTEGER CHECK (VALUE > 0)",
            (),
        )
        .unwrap();
    connection
        .execute(
            "CREATE DOMAIN REQUIRED_TEXT AS VARCHAR(12) DEFAULT 'X' NOT NULL",
            (),
        )
        .unwrap();
    connection
        .execute("CREATE TABLE ARRAY_TABLE (ARRAY_VALUE INTEGER[1:5])", ())
        .unwrap();
    connection
        .execute("CREATE DOMAIN INT_ARRAY AS INTEGER[1:4]", ())
        .unwrap();
    connection
        .execute(
            "CREATE TABLE DOMAIN_ARRAY_TABLE (ARRAY_VALUE INT_ARRAY)",
            (),
        )
        .unwrap();
    connection
        .execute("CREATE TABLE DOMAIN_TABLE (ID POSITIVE_INT)", ())
        .unwrap();
    connection
        .execute(
            "CREATE TABLE REQUIRED_TABLE (REQUIRED_VALUE REQUIRED_TEXT)",
            (),
        )
        .unwrap();
    connection
        .execute(
            "CREATE TABLE OVERRIDE_TABLE (OVERRIDE_VALUE REQUIRED_TEXT DEFAULT 'Y')",
            (),
        )
        .unwrap();
    connection
        .execute(
            "CREATE TABLE DOMAIN_COLLATION_TABLE (OVERRIDE_VALUE COLLATE_DOMAIN COLLATE UNICODE)",
            (),
        )
        .unwrap();
    connection
        .execute(
            "CREATE PROCEDURE P_DOMAIN (X POSITIVE_INT) AS BEGIN EXIT; END",
            (),
        )
        .unwrap();
    connection
        .execute(
            "CREATE FUNCTION F_DOMAIN (X POSITIVE_INT) RETURNS POSITIVE_INT AS BEGIN RETURN X; END",
            (),
        )
        .unwrap();
    connection
        .execute(
            "CREATE PACKAGE PKG_SAMPLE AS BEGIN PROCEDURE P_PACKAGED (X INTEGER); END",
            (),
        )
        .unwrap();
    connection
        .execute(
            "CREATE PACKAGE BODY PKG_SAMPLE AS BEGIN PROCEDURE P_PACKAGED (X INTEGER) AS BEGIN EXIT; END END",
            (),
        )
        .unwrap();
    drop(connection);
    let incomplete = registry.read_source(&source, None).unwrap();
    let domain = incomplete
        .catalog
        .domains
        .iter()
        .find(|domain| domain.name == "POSITIVE_INT")
        .unwrap();
    assert_eq!(domain.base_type, "INTEGER");
    assert_eq!(domain.checks, vec![(String::new(), "VALUE > 0".into())]);
    assert!(domain.unsupported.is_empty(), "{:?}", domain.unsupported);
    let default_domain = incomplete
        .catalog
        .domains
        .iter()
        .find(|domain| domain.name == "REQUIRED_TEXT")
        .unwrap();
    assert_eq!(default_domain.default.as_deref(), Some("'X'"));
    assert!(default_domain.not_null);
    let domain_table_index = incomplete
        .tables
        .iter()
        .position(|table| table.name == "DOMAIN_TABLE")
        .unwrap();
    assert_eq!(
        incomplete.native_types[domain_table_index],
        ["\"POSITIVE_INT\""]
    );
    let imported =
        er_diagrams::test_support::editor::explorer::physical_schema(&incomplete).unwrap();
    let required_table = imported
        .tables
        .iter()
        .find(|table| table.name == "REQUIRED_TABLE")
        .unwrap();
    let required_table_script = registry
        .get(Dbms::Firebird)
        .script_tables(&imported, Some(required_table.id), Default::default())
        .unwrap();
    assert!(
        required_table_script.contains(
            "CREATE DOMAIN REQUIRED_TEXT AS VARCHAR(12) CHARACTER SET \"NONE\" DEFAULT 'X' NOT NULL;"
        ),
        "{required_table_script}"
    );
    assert!(
        required_table_script.contains("REQUIRED_VALUE REQUIRED_TEXT"),
        "{required_table_script}"
    );
    assert!(
        !required_table_script.contains("REQUIRED_VALUE REQUIRED_TEXT DEFAULT 'X'"),
        "{required_table_script}"
    );
    let override_table = imported
        .tables
        .iter()
        .find(|table| table.name == "OVERRIDE_TABLE")
        .unwrap();
    let override_table_script = registry
        .get(Dbms::Firebird)
        .script_tables(&imported, Some(override_table.id), Default::default())
        .unwrap();
    assert!(
        override_table_script.contains("OVERRIDE_VALUE REQUIRED_TEXT DEFAULT 'Y'"),
        "{override_table_script}"
    );
    assert_eq!(
        table(&imported, "DOMAIN_TABLE").columns[0].data_type,
        "\"POSITIVE_INT\""
    );
    let domain_script = generate(
        &imported,
        registry.get(Dbms::Firebird),
        &ObjectScript::Catalog(
            er_diagrams::test_support::ddl::metadata::CatalogKind::Domain,
            Some("POSITIVE_INT".into()),
        ),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        domain_script.contains("CREATE DOMAIN POSITIVE_INT AS INTEGER CHECK (VALUE > 0);"),
        "{domain_script}"
    );
    let required_domain_script = generate(
        &imported,
        registry.get(Dbms::Firebird),
        &ObjectScript::Catalog(
            er_diagrams::test_support::ddl::metadata::CatalogKind::Domain,
            Some("REQUIRED_TEXT".into()),
        ),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        required_domain_script
            .contains(
                "CREATE DOMAIN REQUIRED_TEXT AS VARCHAR(12) CHARACTER SET \"NONE\" DEFAULT 'X' NOT NULL;"
            ),
        "{required_domain_script}"
    );
    let domain_script_path = dir.path().join("firebird-domain-scripted.fdb");
    let mut domain_replay = rsfbclient::builder_native()
        .with_dyn_load(library.to_str().unwrap())
        .with_embedded()
        .user("SYSDBA")
        .db_name(domain_script_path.to_str().unwrap())
        .create_database()
        .unwrap();
    domain_replay
        .execute(domain_script.split_once("\n\n").unwrap().1, ())
        .unwrap();
    domain_replay
        .execute("CREATE TABLE DOMAIN_TABLE (ID POSITIVE_INT)", ())
        .unwrap();
    for statement in required_table_script
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n")
        .split(';')
        .map(str::trim)
        .filter(|statement| !statement.is_empty())
    {
        domain_replay
            .execute(statement, ())
            .unwrap_or_else(|error| {
                panic!("Could not execute generated domain table DDL:\n{statement}\n{error}")
            });
    }
    let override_script_path = dir.path().join("firebird-domain-default-override.fdb");
    let mut override_replay = rsfbclient::builder_native()
        .with_dyn_load(library.to_str().unwrap())
        .with_embedded()
        .user("SYSDBA")
        .db_name(override_script_path.to_str().unwrap())
        .create_database()
        .unwrap();
    for statement in override_table_script
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n")
        .split(';')
        .map(str::trim)
        .filter(|statement| !statement.is_empty())
    {
        override_replay
            .execute(statement, ())
            .unwrap_or_else(|error| {
                panic!("Could not execute generated override DDL:\n{statement}\n{error}")
            });
    }
    drop(override_replay);
    let override_source = registry
        .get(Dbms::Firebird)
        .file_source(override_script_path)
        .unwrap();
    let override_preview = registry.read_source(&override_source, None).unwrap();
    let override_metadata = override_preview
        .table_definitions
        .iter()
        .find(|table| table.original_name == "OVERRIDE_TABLE")
        .unwrap();
    assert_eq!(
        override_metadata
            .columns
            .get("OVERRIDE_VALUE")
            .and_then(|column| column.default.as_ref())
            .map(|(_, default)| default.as_str()),
        Some("'Y'")
    );
    let collation_table = imported
        .tables
        .iter()
        .find(|table| table.name == "DOMAIN_COLLATION_TABLE")
        .unwrap();
    let collation_metadata = incomplete
        .table_definitions
        .iter()
        .find(|table| table.original_name == "DOMAIN_COLLATION_TABLE")
        .unwrap();
    assert_eq!(
        collation_metadata
            .columns
            .get("OVERRIDE_VALUE")
            .and_then(|column| column.collation.as_deref()),
        Some("UNICODE")
    );
    let collation_script = registry
        .get(Dbms::Firebird)
        .script_tables(&imported, Some(collation_table.id), Default::default())
        .unwrap();
    assert!(
        collation_script.contains("OVERRIDE_VALUE COLLATE_DOMAIN COLLATE UNICODE"),
        "{collation_script}"
    );
    let collation_replay_path = dir.path().join("firebird-domain-collation-override.fdb");
    let mut collation_replay = rsfbclient::builder_native()
        .with_dyn_load(library.to_str().unwrap())
        .with_embedded()
        .user("SYSDBA")
        .db_name(collation_replay_path.to_str().unwrap())
        .create_database()
        .unwrap();
    for statement in collation_script
        .lines()
        .filter(|line| !line.starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n")
        .split(';')
        .map(str::trim)
        .filter(|statement| !statement.is_empty())
    {
        collation_replay
            .execute(statement, ())
            .unwrap_or_else(|error| {
                panic!("Could not execute generated collation DDL:\n{statement}\n{error}")
            });
    }
    drop(collation_replay);
    let collation_source = registry
        .get(Dbms::Firebird)
        .file_source(collation_replay_path)
        .unwrap();
    let collation_preview = registry.read_source(&collation_source, None).unwrap();
    let replayed_domain_collation = collation_preview
        .table_definitions
        .iter()
        .find(|table| table.original_name == "DOMAIN_COLLATION_TABLE")
        .and_then(|table| table.columns.get("OVERRIDE_VALUE"))
        .and_then(|column| column.collation.as_deref());
    assert_eq!(
        replayed_domain_collation,
        Some("UNICODE"),
        "Table script did not preserve the domain collation override."
    );
    let procedure = imported
        .procedures
        .iter()
        .find(|procedure| procedure.name == "P_DOMAIN")
        .unwrap();
    assert!(
        procedure.unsupported.is_empty(),
        "{:?}",
        procedure.unsupported
    );
    let procedure_script = generate(
        &imported,
        registry.get(Dbms::Firebird),
        &ObjectScript::Procedure("P_DOMAIN".into()),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        procedure_script.contains("CREATE PROCEDURE \"P_DOMAIN\" (\"X\" \"POSITIVE_INT\")"),
        "{procedure_script}"
    );
    domain_replay
        .execute(procedure_script.split_once("\n\n").unwrap().1, ())
        .unwrap();
    let function_script = generate(
        &imported,
        registry.get(Dbms::Firebird),
        &ObjectScript::Function("F_DOMAIN".into()),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap();
    assert!(
        function_script.contains(
            "CREATE FUNCTION \"F_DOMAIN\" (\"X\" \"POSITIVE_INT\") RETURNS \"POSITIVE_INT\""
        ),
        "{function_script}"
    );
    domain_replay
        .execute(function_script.split_once("\n\n").unwrap().1, ())
        .unwrap();
    drop(domain_replay);
    let domain_source = registry
        .get(Dbms::Firebird)
        .file_source(domain_script_path)
        .unwrap();
    let domain_replay_preview = registry.read_source(&domain_source, None).unwrap();
    assert!(
        domain_replay_preview
            .catalog
            .domains
            .iter()
            .any(|domain| domain.name == "POSITIVE_INT")
    );
    assert!(
        domain_replay_preview
            .tables
            .iter()
            .any(|table| table.name == "DOMAIN_TABLE")
    );
    assert!(
        !incomplete
            .warnings
            .iter()
            .any(|warning| warning.contains("procedure 'P_DOMAIN'")),
        "{:?}",
        incomplete.warnings
    );
    let domain_table = incomplete
        .table_definitions
        .iter()
        .find(|table| table.original_name == "DOMAIN_TABLE")
        .unwrap();
    assert!(
        domain_table.unsupported.is_empty(),
        "{:?}",
        domain_table.unsupported
    );
    let array_table = imported
        .tables
        .iter()
        .find(|table| table.name == "ARRAY_TABLE")
        .unwrap();
    let array_table_metadata = incomplete
        .table_definitions
        .iter()
        .find(|table| table.original_name == "ARRAY_TABLE")
        .unwrap();
    assert!(array_table_metadata.unsupported.is_empty());
    let array_script = registry
        .get(Dbms::Firebird)
        .script_tables(&imported, Some(array_table.id), Default::default())
        .unwrap();
    assert!(array_script.contains("INTEGER[1:5]"), "{array_script}");
    let array_domain = incomplete
        .catalog
        .domains
        .iter()
        .find(|domain| domain.name == "INT_ARRAY")
        .unwrap();
    assert!(array_domain.unsupported.is_empty());
    assert_eq!(array_domain.base_type, "INTEGER[1:4]");
    let domain_array_table = imported
        .tables
        .iter()
        .find(|table| table.name == "DOMAIN_ARRAY_TABLE")
        .unwrap();
    let domain_array_script = registry
        .get(Dbms::Firebird)
        .script_tables(&imported, Some(domain_array_table.id), Default::default())
        .unwrap();
    assert!(
        domain_array_script.contains("CREATE DOMAIN INT_ARRAY AS INTEGER[1:4]"),
        "{domain_array_script}"
    );
    incomplete.require_complete().unwrap();
    let packaged = incomplete
        .procedures
        .iter()
        .find(|procedure| procedure.qualified_name() == "PKG_SAMPLE.P_PACKAGED")
        .unwrap();
    assert!(
        packaged
            .unsupported
            .iter()
            .any(|issue| issue.contains("packaged Firebird procedures")),
        "{:?}",
        packaged.unsupported
    );
    assert!(
        incomplete
            .catalog
            .packages
            .iter()
            .any(|package| package.name == "PKG_SAMPLE")
    );
    let script_error = generate(
        &imported,
        registry.get(Dbms::Firebird),
        &ObjectScript::Procedure("PKG_SAMPLE.P_PACKAGED".into()),
        IdentifierQuoting::WhenNeeded,
    )
    .unwrap_err();
    assert!(
        script_error.contains("packaged Firebird procedures"),
        "{script_error}"
    );
}
