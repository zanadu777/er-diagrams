use super::identifier_quoting::IdentifierQuoting;
use super::object_script::{ObjectScript, generate};
use crate::ddl::metadata::*;
use crate::ddl::metadata::{CatalogKind, DomainDefinition, EnumTypeDefinition};
use crate::diagram::{
    Column, ForeignKeyPart, Relationship, Table,
    models::{Dbms, Schema},
};

const PG: Dbms = Dbms::PostgreSql;
const Q: IdentifierQuoting = IdentifierQuoting::WhenNeeded;

fn column(id: u64, name: &str, data_type: &str, pk: bool, nullable: bool) -> Column {
    Column {
        id,
        name: name.into(),
        data_type: data_type.into(),
        length: None,
        primary_key: pk,
        nullable,
    }
}

fn table(id: u64, name: &str, columns: Vec<Column>) -> Table {
    Table {
        native: None,
        id,
        name: name.into(),
        schema_name: None,
        x: 0.0,
        y: 0.0,
        header_color: [0; 3],
        is_lookup: false,
        is_subtype: false,
        is_join: false,
        sync_key: false,
        specified_values: false,
        lookup_rows: Vec::new(),
        identity_overrides: Default::default(),
        row_version_columns: Default::default(),
        columns,
    }
}

#[test]
fn specified_lookup_values_are_escaped_and_included_in_all_table_scripts() {
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let mut lookup = table(1, "Status", vec![
        column(11, "id", "integer", true, false),
        column(12, "Label", "text", false, false),
        column(13, "note", "text", false, true),
    ]);
    lookup.schema_name = Some("odd schema".into());
    lookup.is_lookup = true;
    lookup.specified_values = true;
    lookup.lookup_rows = vec![
        vec![Some("1".into()), Some("O'Reilly\\new".into()), None],
        vec![Some("2".into()), Some(String::new()), Some("NULL".into())],
    ];
    schema.tables.push(lookup);
    let expected = "INSERT INTO \"odd schema\".\"Status\" (id, \"Label\", note) VALUES (E'1', E'O''Reilly\\\\new', NULL);";
    for sql in [
        super::generate(&schema, crate::system(PG), Q).unwrap(),
        super::script_tables(&schema, crate::system(PG), Q).unwrap(),
        generate(&schema, crate::system(PG), &ObjectScript::Table(1), Q).unwrap(),
    ] {
        assert!(sql.contains(expected), "{sql}");
        assert!(sql.contains("VALUES (E'2', E'', E'NULL');"), "{sql}");
        assert!(sql.find("CREATE TABLE").unwrap() < sql.find("INSERT INTO").unwrap());
    }
    schema.tables[0].specified_values = false;
    let sql = super::script_tables(&schema, crate::system(PG), Q).unwrap();
    assert!(!sql.contains("INSERT INTO"));
}

#[test]
fn specified_lookup_values_validate_null_nul_and_generated_columns() {
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let mut lookup = table(1, "status", vec![
        column(11, "id", "integer", true, false),
        column(12, "label", "text", false, true),
    ]);
    lookup.is_lookup = true;
    lookup.specified_values = true;
    lookup.lookup_rows = vec![vec![None, Some("ok".into())]];
    schema.tables.push(lookup);
    assert!(super::generate(&schema, crate::system(PG), Q).unwrap_err().contains("required column 'id'"));
    schema.tables[0].lookup_rows[0] = vec![Some("1".into()), Some("a\0b".into())];
    assert!(super::script_tables(&schema, crate::system(PG), Q).unwrap_err().contains("NUL"));
    schema.tables[0].lookup_rows[0][1] = None;
    schema.tables[0].native = Some(TableDefinition {
        original_name: "status".into(),
        original_columns: schema.tables[0].columns.clone(),
        columns: [("id".into(), ColumnDefinition {
            identity: Some("GENERATED ALWAYS AS IDENTITY".into()), ..Default::default()
        })].into(), ..Default::default()
    });
    let sql = super::script_tables(&schema, crate::system(PG), Q).unwrap();
    assert!(sql.contains("GENERATED ALWAYS AS IDENTITY"), "{sql}");
    assert!(sql.contains("INSERT INTO status (label) VALUES (NULL);"), "{sql}");
    let extra = schema.tables[0].native.as_mut().unwrap().columns.get_mut("id").unwrap();
    extra.identity = None;
    extra.default = Some(("id".into(), "nextval('status_id_seq'::regclass)".into()));
    assert!(super::script_tables(&schema, crate::system(PG), Q).unwrap_err().contains("sequence-backed"));
    let extra = schema.tables[0].native.as_mut().unwrap().columns.get_mut("id").unwrap();
    extra.default = None;
    extra.computed = Some("1".into());
    extra.persisted = true;
    assert!(super::script_tables(&schema, crate::system(PG), Q).unwrap_err().contains("generated"));
}

#[test]
fn identity_columns_are_generated_in_postgres_scripts_and_omitted_from_lookup_rows() {
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let mut lookup = table(1, "status", vec![
        column(11, "id", "integer", true, false),
        column(12, "label", "text", false, false),
    ]);
    lookup.is_lookup = true;
    lookup.specified_values = true;
    lookup.identity_overrides.insert(11, true);
    lookup.lookup_rows = vec![vec![Some("old ID".into()), Some("active".into())]];
    schema.tables.push(lookup);
    for sql in [
        super::generate(&schema, crate::system(PG), Q).unwrap(),
        super::script_tables(&schema, crate::system(PG), Q).unwrap(),
        generate(&schema, crate::system(PG), &ObjectScript::Table(1), Q).unwrap(),
    ] {
        assert!(sql.contains("id integer NOT NULL GENERATED BY DEFAULT AS IDENTITY"), "{sql}");
        assert!(sql.contains("INSERT INTO status (label) VALUES (E'active');"), "{sql}");
        assert!(!sql.contains("old ID"), "{sql}");
    }
    schema.tables[0].columns.pop();
    schema.tables[0].lookup_rows[0].pop();
    let sql = super::generate(&schema, crate::system(PG), Q).unwrap();
    assert!(sql.contains("INSERT INTO status DEFAULT VALUES;"), "{sql}");
    schema.tables[0].specified_values = false;
    let sqlite = crate::system(Dbms::Sqlite);
    assert!(super::generate(&schema, sqlite, Q).unwrap_err().contains("identity columns"));
    assert!(super::script_tables(&schema, sqlite, Q).unwrap_err().contains("identity columns"));
    assert!(generate(&schema, sqlite, &ObjectScript::Table(1), Q).unwrap_err().contains("identity columns"));
}

#[test]
fn imported_identity_can_be_disabled_without_losing_its_stored_metadata() {
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let mut entry = table(1, "status", vec![column(11, "id", "integer", true, false)]);
    entry.native = Some(TableDefinition {
        original_name: "status".into(),
        original_columns: entry.columns.clone(),
        columns: [("id".into(), ColumnDefinition {
            identity: Some("GENERATED ALWAYS AS IDENTITY".into()), ..Default::default()
        })].into(), ..Default::default()
    });
    entry.identity_overrides.insert(11, false);
    schema.tables.push(entry);
    for sql in [
        super::generate(&schema, crate::system(PG), Q).unwrap(),
        super::script_tables(&schema, crate::system(PG), Q).unwrap(),
    ] {
        assert!(!sql.contains("IDENTITY"), "{sql}");
    }
    assert!(schema.tables[0].native.as_ref().unwrap().columns["id"].identity.is_some());
}

#[test]
fn specified_lookup_values_follow_foreign_key_order_and_reject_cycles() {
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let mut child = table(1, "child", vec![column(11, "id", "integer", true, false)]);
    let mut parent = table(2, "parent", vec![column(21, "id", "integer", true, false)]);
    for entry in [&mut child, &mut parent] {
        entry.is_lookup = true;
        entry.specified_values = true;
        entry.lookup_rows = vec![vec![Some("1".into())]];
    }
    schema.tables = vec![child, parent];
    schema.relationships.push(Relationship {
        id: 31, from_table: 1, from_column: 11, to_table: 2, to_column: 21, foreign_key: None,
    });
    let sql = super::generate(&schema, crate::system(PG), Q).unwrap();
    assert!(sql.find("INSERT INTO parent").unwrap() < sql.find("INSERT INTO child").unwrap());
    schema.relationships.push(Relationship {
        id: 32, from_table: 2, from_column: 21, to_table: 1, to_column: 11, foreign_key: None,
    });
    assert!(super::generate(&schema, crate::system(PG), Q).unwrap_err().contains("cyclic"));
}

#[test]
fn specified_lookup_values_other_dialects_reject_rows_without_blocking_unselected_tables() {
    let mut schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let mut lookup = table(1, "status", vec![column(11, "id", "integer", true, false)]);
    lookup.is_lookup = true;
    lookup.specified_values = true;
    lookup.lookup_rows = vec![vec![Some("1".into())]];
    schema.tables = vec![lookup, table(2, "other", vec![column(21, "id", "integer", true, false)])];
    let sqlite = crate::system(Dbms::Sqlite);
    assert!(super::generate(&schema, sqlite, Q).unwrap_err().contains("only for PostgreSQL"));
    assert!(super::script_tables(&schema, sqlite, Q).unwrap_err().contains("only for PostgreSQL"));
    assert!(generate(&schema, sqlite, &ObjectScript::Table(1), Q).unwrap_err().contains("only for PostgreSQL"));
    assert!(generate(&schema, sqlite, &ObjectScript::Table(2), Q).is_ok());
    schema.tables[0].specified_values = false;
    assert!(super::script_tables(&schema, sqlite, Q).is_ok());
}

fn index(name: &str, columns: &[&str], definition: &str) -> IndexDefinition {
    IndexDefinition {
        name: name.into(),
        kind: "btree".into(),
        columns: columns
            .iter()
            .map(|name| (name.to_string(), false))
            .collect(),
        definition: Some(definition.into()),
        ..Default::default()
    }
}

fn pagila() -> Schema {
    let enum_type = EnumTypeDefinition {
        schema: "public".into(),
        name: "mpaa_rating".into(),
        labels: vec![
            "G".into(),
            "PG".into(),
            "PG-13".into(),
            "R".into(),
            "NC-17".into(),
        ],
    };
    let domain = DomainDefinition {
        schema: "public".into(),
        name: "year".into(),
        base_type: "integer".into(),
        not_null: false,
        default: None,
        collation: None,
        checks: vec![
            (
                "year_check".into(),
                "CHECK (VALUE >= 1901 AND VALUE <= 2155)".into(),
            ),
            ("year_late".into(), "CHECK (VALUE < 3000) NOT VALID".into()),
        ],
        unsupported: Vec::new(),
    };
    let mut film = table(
        1,
        "film",
        vec![
            column(100, "film_id", "integer", true, false),
            column(101, "title", "text", false, false),
            column(102, "rating", "public.mpaa_rating", false, true),
            column(103, "release_year", "public.year", false, true),
            column(104, "fulltext", "tsvector", false, false),
            column(105, "special_features", "text[]", false, true),
            column(106, "last_update", "timestamp with time zone", false, false),
        ],
    );
    film.schema_name = Some("public".into());
    let mut pk = index("film_pkey", &["film_id"], "PRIMARY KEY (film_id)");
    pk.primary = true;
    pk.unique = true;
    pk.constraint = true;
    let mut lower = index(
        "idx_lower_title",
        &[""],
        "CREATE INDEX idx_lower_title ON public.film USING btree (lower(title))",
    );
    lower.custom = true;
    film.native = Some(TableDefinition {
        original_name: "film".into(),
        original_schema: Some("public".into()),
        original_columns: film.columns.clone(),
        columns: [
            ("film_id".into(), ColumnDefinition { default: Some(("film_id".into(), "nextval('public.film_film_id_seq'::regclass)".into())), ..Default::default() }),
            ("rating".into(), ColumnDefinition { default: Some(("rating".into(), "'G'::public.mpaa_rating".into())), ..Default::default() }),
            ("title".into(), ColumnDefinition { collation: Some("pg_catalog.\"C\"".into()), ..Default::default() }),
            ("last_update".into(), ColumnDefinition { default: Some(("last_update".into(), "now()".into())), ..Default::default() }),
        ].into(),
        indexes: vec![pk, index("idx_title", &["title"], "CREATE INDEX idx_title ON public.film USING btree (title)"),
            IndexDefinition { kind: "gist".into(), ..index("film_fulltext_idx", &["fulltext"], "CREATE INDEX film_fulltext_idx ON public.film USING gist (fulltext)") },
            lower],
        checks: vec![CheckDefinition { name: "film_title_check".into(), expression: "(title <> ''::text)".into(), untrusted: true, ..Default::default() }],
        triggers: vec![crate::ddl::metadata::TriggerDefinition {
            schema: "public".into(), name: "last_updated".into(), ansi: true, quoted: true, disabled: false,
            sql: Some("CREATE TRIGGER last_updated BEFORE UPDATE ON public.film FOR EACH ROW EXECUTE FUNCTION public.last_updated()".into()),
            orders: vec![("PG_ENABLE".into(), "ALWAYS".into())],
            mysql: None,
            unsupported: Vec::new(),
        }],
        dependencies: vec![
            crate::dbms::postgres::script::catalog::guarded_type(&crate::dbms::postgres::script::catalog::enum_statement(&enum_type, Q).unwrap(), "public", Q),
            crate::dbms::postgres::script::catalog::guarded_type(&crate::dbms::postgres::script::catalog::domain_statement(&domain, Q).unwrap(), "public", Q),
        ],
        ..Default::default()
    });
    let mut payment = table(
        2,
        "payment",
        vec![
            column(110, "payment_id", "integer", true, false),
            column(111, "film_id", "integer", false, false),
            column(112, "payment_date", "timestamp with time zone", true, false),
        ],
    );
    payment.schema_name = Some("public".into());
    let mut payment_pk = index(
        "payment_pkey",
        &["payment_date", "payment_id"],
        "PRIMARY KEY (payment_date, payment_id)",
    );
    payment_pk.primary = true;
    payment_pk.unique = true;
    payment_pk.constraint = true;
    payment.native = Some(TableDefinition {
        original_name: "payment".into(),
        original_schema: Some("public".into()),
        original_columns: payment.columns.clone(),
        columns: [("payment_id".into(), ColumnDefinition {
            identity: Some("GENERATED BY DEFAULT AS IDENTITY (START WITH 1 INCREMENT BY 1 MINVALUE 1 MAXVALUE 2147483647 CACHE 1)".into()),
            ..Default::default() })].into(),
        indexes: vec![payment_pk],
        storage: " PARTITION BY RANGE (payment_date)".into(),
        partitions: vec![PartitionDefinition {
            identity: crate::diagram::TableIdentity { schema_name: Some("public".into()), name: "payment_p2022_01".into() }, parent: None,
            bound: "FOR VALUES FROM ('2022-01-01 00:00:00+00') TO ('2022-02-01 00:00:00+00')".into(), key: None,
            statements: vec!["CREATE INDEX idx_fk_payment_p2022_01_film_id ON public.payment_p2022_01 USING btree (film_id)".into()],
        }],
        foreign_keys: [("4242".into(), ForeignKeyDefinition { name: "payment_film_id_fkey".into(),
            delete_action: "CASCADE".into(), update_action: "NO_ACTION".into(), deferrable: "DEFERRABLE INITIALLY DEFERRED".into(),
            ..Default::default() })].into(),
        ..Default::default()
    });
    let relationship = Relationship {
        id: 50,
        from_table: 2,
        from_column: 111,
        to_table: 1,
        to_column: 100,
        foreign_key: Some(ForeignKeyPart {
            group: "4242".into(),
            ordinal: 0,
            count: 1,
            from_table: 2,
            from_column: 111,
            to_table: 1,
            to_column: 100,
            show_multiple_connectors: false,
        }),
    };
    let mut schema = Schema {
        tables: vec![film, payment],
        relationships: vec![relationship],
        procedures: Vec::new(),
        functions: Vec::new(),
        sequences: Vec::new(),
        synonyms: Vec::new(),
        catalog: Default::default(),
        views: Vec::new(),
        refresh_baseline: None,
        island_names: vec![],
    };
    schema
        .sequences
        .push(crate::ddl::metadata::SequenceDefinition {
            mariadb_definition: None,
            schema: "public".into(),
            name: "film_film_id_seq".into(),
            data_type: "integer".into(),
            start: "1".into(),
            increment: "1".into(),
            current_value: None,
            minimum: "1".into(),
            maximum: "2147483647".into(),
            cycle: false,
            cache: Some("1".into()),
            unsupported: Vec::new(),
            owned_by: Some(SequenceOwner {
                table: crate::diagram::TableIdentity { schema_name: Some("public".into()), name: "film".into() },
                column: "film_id".into(),
            }),
        });
    schema.catalog.enum_types.push(enum_type);
    schema.catalog.domains.push(domain);
    schema.functions.push(crate::ddl::metadata::UserFunction {
        schema: "public".into(), name: "group_concat".into(), kind: "PG_AGGREGATE".into(), ansi: true, quoted: true,
        mysql: None,
        sql: Some("CREATE OR REPLACE AGGREGATE public.group_concat(text) (\n    SFUNC = public._group_concat,\n    STYPE = text\n)".into()),
        unsupported: vec![],
    });
    schema
}

fn position(sql: &str, needle: &str) -> usize {
    sql.find(needle)
        .unwrap_or_else(|| panic!("missing {needle:?} in\n{sql}"))
}

#[test]
fn partition_identities_survive_storage_and_script_as_separate_identifiers() {
    use crate::diagram::TableIdentity;

    let mut schema = pagila();
    let partitions = &mut schema.tables[1].native.as_mut().unwrap().partitions;
    partitions.clear();
    partitions.push(PartitionDefinition {
        identity: TableIdentity {
            schema_name: Some("a.b".into()),
            name: "c".into(),
        },
        parent: None,
        bound: "FOR VALUES FROM (1) TO (10)".into(),
        key: Some("RANGE (payment_id)".into()),
        statements: vec![],
    });
    partitions.push(PartitionDefinition {
        identity: TableIdentity {
            schema_name: Some("a".into()),
            name: "b.c".into(),
        },
        parent: Some(TableIdentity {
            schema_name: Some("a.b".into()),
            name: "c".into(),
        }),
        bound: "FOR VALUES FROM (1) TO (5)".into(),
        key: None,
        statements: vec![],
    });
    partitions.push(PartitionDefinition {
        identity: TableIdentity {
            schema_name: Some("a\"b".into()),
            name: "c\"d".into(),
        },
        parent: Some(TableIdentity {
            schema_name: Some("a".into()),
            name: "b.c".into(),
        }),
        bound: "DEFAULT".into(),
        key: None,
        statements: vec![],
    });
    let saved: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    let sql = super::script_tables(&saved, crate::system(PG), Q).unwrap();
    position(&sql, "CREATE SCHEMA IF NOT EXISTS \"a.b\";");
    position(&sql, "CREATE SCHEMA IF NOT EXISTS \"a\"\"b\";");
    let root = position(
        &sql,
        "CREATE TABLE \"a.b\".c PARTITION OF public.payment FOR VALUES FROM (1) TO (10) PARTITION BY RANGE (payment_id);",
    );
    let child = position(
        &sql,
        "CREATE TABLE a.\"b.c\" PARTITION OF \"a.b\".c FOR VALUES FROM (1) TO (5);",
    );
    let grandchild = position(
        &sql,
        "CREATE TABLE \"a\"\"b\".\"c\"\"d\" PARTITION OF a.\"b.c\" DEFAULT;",
    );
    assert!(root < child && child < grandchild);

    let always = super::script_tables(
        &saved,
        crate::system(PG),
        IdentifierQuoting::Always,
    )
    .unwrap();
    position(
        &always,
        "CREATE TABLE \"a\".\"b.c\" PARTITION OF \"a.b\".\"c\"",
    );

    let mut invalid = saved;
    invalid.tables[1].native.as_mut().unwrap().partitions[0]
        .identity
        .name = "bad\0name".into();
    assert!(super::script_tables(&invalid, crate::system(PG), Q).is_err());
}

#[test]
fn postgres_table_and_sequence_identities_are_unambiguous_and_survive_renames() {
    let mut schema = pagila();
    {
        let table = &mut schema.tables[0];
        table.schema_name = Some("a.b".into());
        table.name = "c".into();
        let native = table.native.as_mut().unwrap();
        native.original_schema = Some("a.b".into());
        native.original_name = "c".into();
        native.indexes.clear();
        native.checks.clear();
        native.triggers.clear();
        native.dependencies.clear();
    }
    {
        let table = &mut schema.tables[1];
        table.schema_name = Some("a".into());
        table.name = "b.c".into();
        let native = table.native.as_mut().unwrap();
        native.original_schema = Some("a".into());
        native.original_name = "b.c".into();
        native.indexes.clear();
        native.partitions.clear();
        native.storage.clear();
    }
    let owner = schema.sequences[0].owned_by.as_mut().unwrap();
    owner.table.schema_name = Some("a.b".into());
    owner.table.name = "c".into();
    let saved: Schema = serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
    let sql = super::script_tables(&saved, crate::system(PG), Q).unwrap();
    position(&sql, "CREATE TABLE \"a.b\".c (");
    position(&sql, "CREATE TABLE a.\"b.c\" (");
    position(&sql, "ALTER SEQUENCE public.film_film_id_seq OWNED BY \"a.b\".c.film_id;");
    position(&sql, "ALTER TABLE a.\"b.c\" ADD CONSTRAINT payment_film_id_fkey FOREIGN KEY (film_id) REFERENCES \"a.b\".c (film_id)");

    let mut moved = saved.clone();
    moved.tables[0].schema_name = Some("new.schema".into());
    moved.tables[0].name = "new\"table".into();
    let sql = super::script_tables(&moved, crate::system(PG), Q).unwrap();
    position(&sql, "OWNED BY \"new.schema\".\"new\"\"table\".film_id;");
    position(&sql, "REFERENCES \"new.schema\".\"new\"\"table\" (film_id)");

    let mut duplicate = moved.tables[0].clone();
    duplicate.id = 900;
    moved.tables.push(duplicate);
    let error = crate::dbms::postgres::script::sequence::sequence_owner(
        &moved, &moved.sequences[0], Q,
    ).unwrap_err();
    assert!(error.contains("ambiguous"), "{error}");
}

#[test]
fn postgres_schema_moves_rewrite_indexes_and_refuse_stale_trigger_sql() {
    let mut schema = pagila();
    schema.tables[0].schema_name = Some("new.schema".into());
    let sql = generate(&schema, crate::system(PG), &ObjectScript::Index(1, Some("idx_title".into())), Q).unwrap();
    assert!(sql.contains("CREATE INDEX idx_title ON \"new.schema\".film USING btree (title);"), "{sql}");
    let error = generate(&schema, crate::system(PG), &ObjectScript::Trigger(1, "public.last_updated".into()), Q).unwrap_err();
    assert!(error.contains("renamed table"), "{error}");
}

#[test]
fn postgres_model_scripts_distinguish_quoted_and_case_sensitive_names() {
    let mut schema = pagila();
    schema.tables.clear();
    schema.relationships.clear();
    schema.sequences.clear();
    let mut qualified = table(1, "item", vec![column(11, "id", "integer", true, false)]);
    qualified.schema_name = Some("public".into());
    let unqualified = table(2, "public.item", vec![column(21, "id", "integer", true, false)]);
    let mut mixed = table(3, "Item", vec![column(31, "id", "integer", true, false), column(32, "ID", "integer", false, false)]);
    mixed.schema_name = Some("public".into());
    schema.tables.extend([qualified, unqualified, mixed]);
    for sql in [
        super::generate(&schema, crate::system(PG), Q).unwrap(),
        super::script_tables(&schema, crate::system(PG), Q).unwrap(),
    ] {
        position(&sql, "CREATE TABLE public.item (");
        position(&sql, "CREATE TABLE \"public.item\" (");
        position(&sql, "CREATE TABLE public.\"Item\" (");
        position(&sql, "\"ID\" integer NOT NULL");
    }
}

#[test]
fn postgres_database_creation_escapes_options_and_rejects_unsupported_content() {
    let system = crate::system(PG);
    let schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let options = [("lc_collate".into(), "C'\\test".into())].into_iter().collect();
    let sql = system.database_creation_script("data\"base", &options, &schema, "CREATE TABLE t (x int);\rSELECT 1;")
        .unwrap().unwrap();
    assert!(sql.contains("CREATE DATABASE \"data\"\"base\" WITH TEMPLATE template0 LC_COLLATE = E'C''\\\\test';"), "{sql}");
    assert!(sql.contains("-- CREATE TABLE t (x int);\n-- SELECT 1;"), "{sql}");
    assert!(sql.contains("-- CREATE TABLE t (x int);"));
    let invalid = [("encoding".into(), "UTF\0".into())].into_iter().collect();
    assert!(system.database_creation_script("test", &invalid, &schema, "").is_err());
    let unknown = [("unknown".into(), "value".into())].into_iter().collect();
    assert!(system.database_creation_script("test", &unknown, &schema, "").is_err());
    assert!(system.database_creation_script("bad\0name", &Default::default(), &schema, "").is_err());
    assert!(system.database_creation_script("test", &Default::default(), &pagila(), "").is_err());
}

#[test]
fn postgres_database_creation_preserves_locale_providers_and_rules() {
    let system = crate::system(PG);
    let schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
    let options = [
        ("locale_provider".into(), "icu".into()),
        ("provider_locale".into(), "en-US".into()),
        ("icu_rules".into(), " &a < 'b'\\c\r\n\t &d < e ".into()),
    ].into_iter().collect();
    let sql = system.database_creation_script("test", &options, &schema, "").unwrap().unwrap();
    assert!(sql.contains("PostgreSQL 16 or later"), "{sql}");
    assert!(sql.contains("LOCALE_PROVIDER = icu ICU_LOCALE = E'en-US' ICU_RULES = E' &a < ''b''\\\\c\\r\\n\\t &d < e '"), "{sql}");
    for option in ["LOCALE_PROVIDER =", "ICU_LOCALE =", "ICU_RULES ="] {
        assert_eq!(sql.matches(option).count(), 1, "{sql}");
    }
    let builtin = [("locale_provider".into(), "builtin".into()), ("provider_locale".into(), "C.UTF-8".into())].into_iter().collect();
    let sql = system.database_creation_script("test", &builtin, &schema, "").unwrap().unwrap();
    assert!(sql.contains("PostgreSQL 17 or later"), "{sql}");
    assert!(sql.contains("LOCALE_PROVIDER = builtin BUILTIN_LOCALE = E'C.UTF-8'"), "{sql}");
    let libc = [("locale_provider".into(), "libc".into())].into_iter().collect();
    let sql = system.database_creation_script("test", &libc, &schema, "").unwrap().unwrap();
    assert!(sql.contains("PostgreSQL 15 or later"), "{sql}");
    for invalid in [
        vec![("locale_provider", "icu")],
        vec![("provider_locale", "en-US")],
        vec![("locale_provider", "libc"), ("provider_locale", "en-US")],
        vec![("locale_provider", "builtin"), ("provider_locale", "C"), ("icu_rules", "&a<b")],
        vec![("locale_provider", "unknown")],
        vec![("locale_provider", "icu"), ("provider_locale", "en-US"), ("icu_rules", "\0")],
    ] {
        let invalid = invalid.into_iter().map(|(key, value)| (key.into(), value.into())).collect();
        assert!(system.database_creation_script("test", &invalid, &schema, "").is_err());
    }
}

#[test]
fn postgres_import_conversion_preserves_provider_with_legacy_compatibility() {
    let system = crate::system(PG);
    for (supported, expect_provider) in [(Some("false"), false), (Some("true"), true), (None, true)] {
        let mut observed = [("observed_locale_provider".into(), "libc".into())].into_iter().collect::<std::collections::BTreeMap<String, String>>();
        if let Some(supported) = supported { observed.insert("observed_has_locale_provider".into(), supported.into()); }
        let options = system.database_creation_from_observed(Some(&observed)).unwrap();
        assert_eq!(options.contains_key("locale_provider"), expect_provider);
        assert!(!options.contains_key("observed_has_locale_provider"));
        if !expect_provider {
            let mut options = options;
            options.insert("lc_collate".into(), "C".into());
            let schema: Schema = serde_json::from_str(r#"{"tables":[],"relationships":[]}"#).unwrap();
            let sql = system.database_creation_script("test", &options, &schema, "").unwrap().unwrap();
            assert!(sql.contains("locale provider follows the target template"), "{sql}");
            assert!(!sql.contains("LOCALE_PROVIDER ="), "{sql}");
        }
    }
    let missing_locale = [("observed_locale_provider".into(), "ICU".into())].into_iter().collect();
    assert!(system.database_creation_from_observed(Some(&missing_locale)).is_err());
}

#[test]
fn postgres_model_script_preserves_imported_table_indexes() {
    let sql = super::generate(&pagila(), crate::system(PG), Q).unwrap();
    assert!(sql.contains("CREATE INDEX idx_title ON public.film USING btree (title);"), "{sql}");
    assert!(sql.contains("CREATE INDEX idx_fk_payment_p2022_01_film_id"), "{sql}");
}

#[test]
fn pagila_table_script_preserves_native_definitions_in_dependency_order() {
    let sql = super::script_tables(&pagila(), crate::system(PG), Q).unwrap();
    let enum_type = position(
        &sql,
        "CREATE TYPE public.mpaa_rating AS ENUM ('G', 'PG', 'PG-13', 'R', 'NC-17');",
    );
    let domain = position(
        &sql,
        "CREATE DOMAIN public.year AS integer CONSTRAINT year_check CHECK (VALUE >= 1901 AND VALUE <= 2155);",
    );
    position(
        &sql,
        "ALTER DOMAIN public.year ADD CONSTRAINT year_late CHECK (VALUE < 3000) NOT VALID;",
    );
    position(&sql, "EXCEPTION WHEN duplicate_object THEN NULL;");
    let sequence = position(
        &sql,
        "CREATE SEQUENCE IF NOT EXISTS public.film_film_id_seq AS integer INCREMENT BY 1 MINVALUE 1 MAXVALUE 2147483647 START WITH 1 CACHE 1 NO CYCLE;",
    );
    let film = position(&sql, "CREATE TABLE public.film (");
    assert!(
        enum_type < domain && domain < sequence && sequence < film,
        "{sql}"
    );
    position(
        &sql,
        "    film_id integer NOT NULL DEFAULT nextval('public.film_film_id_seq'::regclass)",
    );
    position(&sql, "    title text COLLATE pg_catalog.\"C\" NOT NULL");
    position(
        &sql,
        "    rating public.mpaa_rating NULL DEFAULT 'G'::public.mpaa_rating",
    );
    position(&sql, "    release_year public.year NULL");
    position(&sql, "    special_features text[] NULL");
    position(&sql, "    CONSTRAINT film_pkey PRIMARY KEY (film_id)");
    position(
        &sql,
        "    payment_id integer NOT NULL GENERATED BY DEFAULT AS IDENTITY (START WITH 1",
    );
    position(
        &sql,
        "    CONSTRAINT payment_pkey PRIMARY KEY (payment_date, payment_id)\n) PARTITION BY RANGE (payment_date);",
    );
    let partition = position(
        &sql,
        "CREATE TABLE public.payment_p2022_01 PARTITION OF public.payment FOR VALUES FROM ('2022-01-01 00:00:00+00') TO ('2022-02-01 00:00:00+00');",
    );
    position(
        &sql,
        "ALTER TABLE public.film ADD CONSTRAINT film_title_check CHECK ((title <> ''::text)) NOT VALID;",
    );
    let indexes = position(
        &sql,
        "CREATE INDEX idx_title ON public.film USING btree (title);",
    );
    position(
        &sql,
        "CREATE INDEX film_fulltext_idx ON public.film USING gist (fulltext);",
    );
    position(
        &sql,
        "CREATE INDEX idx_lower_title ON public.film USING btree (lower(title));",
    );
    let owner = position(
        &sql,
        "ALTER SEQUENCE public.film_film_id_seq OWNED BY public.film.film_id;",
    );
    let key = position(
        &sql,
        "ALTER TABLE public.payment ADD CONSTRAINT payment_film_id_fkey FOREIGN KEY (film_id) REFERENCES public.film (film_id) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED;",
    );
    let local = position(
        &sql,
        "CREATE INDEX idx_fk_payment_p2022_01_film_id ON public.payment_p2022_01 USING btree (film_id);",
    );
    assert!(
        partition < indexes && indexes < owner && owner < key && key < local,
        "{sql}"
    );
    assert!(
        !sql.contains("SET ANSI") && !sql.contains("GO\n") && !sql.contains("[public]"),
        "{sql}"
    );
}

#[test]
fn pagila_renames_rebuild_safe_objects_and_reject_unsafe_stored_sql() {
    let mut schema = pagila();
    schema.tables[0].name = "movie".into();
    let sql = generate(
        &schema,
        crate::system(PG),
        &ObjectScript::Index(1, Some("idx_title".into())),
        Q,
    )
    .unwrap();
    assert!(
        sql.ends_with("CREATE INDEX idx_title ON public.movie USING btree (title);"),
        "{sql}"
    );
    let sql = generate(
        &schema,
        crate::system(PG),
        &ObjectScript::Sequence("public.film_film_id_seq".into()),
        Q,
    )
    .unwrap();
    assert!(
        sql.contains("ALTER SEQUENCE public.film_film_id_seq OWNED BY public.movie.film_id;"),
        "{sql}"
    );
    assert!(
        generate(
            &schema,
            crate::system(PG),
            &ObjectScript::Trigger(1, "public.last_updated".into()),
            Q
        )
        .unwrap_err()
        .contains("renamed table")
    );

    schema.tables[0].columns[1].name = "name".into();
    let sql = generate(
        &schema,
        crate::system(PG),
        &ObjectScript::Index(1, Some("idx_title".into())),
        Q,
    )
    .unwrap();
    assert!(
        sql.ends_with("CREATE INDEX idx_title ON public.movie USING btree (name);"),
        "{sql}"
    );
    let error = generate(
        &schema,
        crate::system(PG),
        &ObjectScript::Index(1, Some("idx_lower_title".into())),
        Q,
    )
    .unwrap_err();
    assert!(error.contains("expressions"), "{error}");
    assert!(
        generate(
            &schema,
            crate::system(PG),
            &ObjectScript::Check(1, "film_title_check".into()),
            Q
        )
        .unwrap_err()
        .contains("renamed/deleted columns")
    );
    assert!(super::script_tables(&schema, crate::system(PG), Q).is_err());

    schema.tables[0].columns[0].name = "movie_id".into();
    let sql = generate(
        &schema,
        crate::system(PG),
        &ObjectScript::Key(1, "film_pkey".into()),
        Q,
    )
    .unwrap();
    assert!(
        sql.ends_with("ALTER TABLE public.movie ADD CONSTRAINT film_pkey PRIMARY KEY (movie_id);"),
        "{sql}"
    );
}

#[test]
fn synchronized_key_rename_preserves_native_metadata_and_rejects_unsafe_sql() {
    use er_diagrams::test_support::editor::table_details::TableEdit;
    let mut schema = pagila();
    let original = schema.tables[0].native.clone();
    TableEdit::SetLookup(true).apply_to_schema(&mut schema, 1, "text").unwrap();
    TableEdit::SetSyncKey(true).apply_to_schema(&mut schema, 1, "text").unwrap();
    assert_eq!(schema.tables[0].columns[0].name, "film_Id");
    assert!(schema.tables[0].native == original);
    let error = generate(&schema, crate::system(PG),
        &ObjectScript::Check(1, "film_title_check".into()), Q).unwrap_err();
    assert!(error.contains("renamed/deleted columns"), "{error}");
}

#[test]
fn pagila_object_scripts_use_postgresql_syntax() {
    let schema = pagila();
    let trigger = generate(
        &schema,
        crate::system(PG),
        &ObjectScript::Triggers(Some(1)),
        Q,
    )
    .unwrap();
    assert!(trigger.contains("CREATE TRIGGER last_updated BEFORE UPDATE ON public.film FOR EACH ROW EXECUTE FUNCTION public.last_updated();"), "{trigger}");
    assert!(
        trigger.contains("ALTER TABLE public.film ENABLE ALWAYS TRIGGER last_updated;"),
        "{trigger}"
    );
    let defaults = generate(
        &schema,
        crate::system(PG),
        &ObjectScript::Defaults(Some(1)),
        Q,
    )
    .unwrap();
    assert!(
        defaults.contains(
            "ALTER TABLE public.film ALTER COLUMN rating SET DEFAULT 'G'::public.mpaa_rating;"
        ),
        "{defaults}"
    );
    let keys = generate(&schema, crate::system(PG), &ObjectScript::Keys(None), Q).unwrap();
    assert!(keys.contains("ALTER TABLE public.payment ADD CONSTRAINT payment_pkey PRIMARY KEY (payment_date, payment_id);"), "{keys}");
    assert!(!keys.contains("idx_title"), "{keys}");
    let foreign = generate(
        &schema,
        crate::system(PG),
        &ObjectScript::ForeignKeys(None),
        Q,
    )
    .unwrap();
    assert!(
        foreign.contains(
            "REFERENCES public.film (film_id) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED;"
        ),
        "{foreign}"
    );
    let aggregate = generate(
        &schema,
        crate::system(PG),
        &ObjectScript::Function("public.group_concat".into()),
        Q,
    )
    .unwrap();
    assert!(aggregate.contains("CREATE OR REPLACE AGGREGATE public.group_concat(text) (\n    SFUNC = public._group_concat,\n    STYPE = text\n);"), "{aggregate}");
    let enums = generate(
        &schema,
        crate::system(PG),
        &ObjectScript::Catalog(CatalogKind::EnumType, None),
        Q,
    )
    .unwrap();
    assert!(
        enums.contains("CREATE TYPE public.mpaa_rating AS ENUM"),
        "{enums}"
    );
    let domains = generate(
        &schema,
        crate::system(PG),
        &ObjectScript::Catalog(CatalogKind::Domain, Some("public.year".into())),
        Q,
    )
    .unwrap();
    assert!(
        domains.contains("CREATE DOMAIN public.year AS integer"),
        "{domains}"
    );
    for script in [
        &trigger, &defaults, &keys, &foreign, &aggregate, &enums, &domains,
    ] {
        assert!(
            !script.contains("SET ANSI")
                && !script.contains("\nGO")
                && !script.contains("[public]"),
            "{script}"
        );
    }
    assert!(
        generate(
            &schema,
            crate::system(Dbms::SqlServer),
            &ObjectScript::Catalog(CatalogKind::EnumType, None),
            Q
        )
        .is_err()
    );
    assert!(
        generate(
            &schema,
            crate::system(PG),
            &ObjectScript::Catalog(CatalogKind::DataType, None),
            Q
        )
        .is_err()
    );
    assert!(generate(&schema, crate::system(PG), &ObjectScript::Synonyms, Q).is_err());
}

#[test]
fn pg_index_rebuild_detects_custom_definitions() {
    let plain = index(
        "idx_title",
        &["title"],
        "CREATE INDEX idx_title ON public.film USING btree (title)",
    );
    assert!(!crate::dbms::postgres::script::index::is_custom(
        &plain,
        Some("public"), "film"
    ));
    let mut descending = index(
        "idx_desc",
        &["title"],
        "CREATE UNIQUE INDEX idx_desc ON public.film USING btree (title DESC) INCLUDE (rating)",
    );
    descending.columns[0].1 = true;
    descending.unique = true;
    descending.included = vec!["rating".into()];
    assert!(!crate::dbms::postgres::script::index::is_custom(
        &descending,
        Some("public"), "film"
    ));
    let operator_class = index(
        "idx_ops",
        &["title"],
        "CREATE INDEX idx_ops ON public.film USING btree (title text_pattern_ops)",
    );
    assert!(crate::dbms::postgres::script::index::is_custom(
        &operator_class,
        Some("public"), "film"
    ));
    let expression = index(
        "idx_expr",
        &[""],
        "CREATE INDEX idx_expr ON public.film USING btree (lower(title))",
    );
    assert!(crate::dbms::postgres::script::index::is_custom(
        &expression,
        Some("public"), "film"
    ));
    let mut unique = index("film_title_key", &["title"], "UNIQUE (title)");
    unique.constraint = true;
    unique.unique = true;
    assert!(!crate::dbms::postgres::script::index::is_custom(
        &unique,
        Some("public"), "film"
    ));
    let mut nulls = index(
        "film_title_key",
        &["title"],
        "UNIQUE NULLS NOT DISTINCT (title)",
    );
    nulls.constraint = true;
    nulls.unique = true;
    assert!(crate::dbms::postgres::script::index::is_custom(
        &nulls,
        Some("public"), "film"
    ));
}

#[test]
fn pg_metadata_round_trips_through_serialization() {
    let schema = pagila();
    let json = serde_json::to_string(&schema.tables[1].native).unwrap();
    let restored: Option<TableDefinition> = serde_json::from_str(&json).unwrap();
    assert!(restored == schema.tables[1].native);
    let legacy: IndexDefinition = serde_json::from_str(r#"{"name":"IX","kind":"NONCLUSTERED","primary":false,"constraint":false,"unique":false,"columns":[],"included":[],"filter":null,"options":"","storage":"","disabled":false,"xml_parent":null}"#).unwrap();
    assert!(legacy.definition.is_none() && !legacy.custom);
}
