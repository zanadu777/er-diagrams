use crate::ddl::metadata::{CatalogKind, DomainDefinition, EnumTypeDefinition};
use super::identifier_quoting::IdentifierQuoting;
use super::object_script::{ObjectScript, generate};
use crate::ddl::metadata::*;
use crate::diagram::{Column, ForeignKeyPart, Relationship, Table, models::{Dbms, Schema}};

const PG: Dbms = Dbms::PostgreSql;
const Q: IdentifierQuoting = IdentifierQuoting::WhenNeeded;

fn column(id: u64, name: &str, data_type: &str, pk: bool, nullable: bool) -> Column {
    Column { id, name: name.into(), data_type: data_type.into(), length: None, primary_key: pk, nullable }
}

fn table(id: u64, name: &str, columns: Vec<Column>) -> Table {
    Table { native: None, id, name: name.into(), x: 0.0, y: 0.0, header_color: [0; 3], columns }
}

fn index(name: &str, columns: &[&str], definition: &str) -> IndexDefinition {
    IndexDefinition {
        name: name.into(), kind: "btree".into(),
        columns: columns.iter().map(|name| (name.to_string(), false)).collect(),
        definition: Some(definition.into()), ..Default::default()
    }
}

fn pagila() -> Schema {
    let enum_type = EnumTypeDefinition { schema: "public".into(), name: "mpaa_rating".into(),
        labels: vec!["G".into(), "PG".into(), "PG-13".into(), "R".into(), "NC-17".into()] };
    let domain = DomainDefinition { schema: "public".into(), name: "year".into(), base_type: "integer".into(),
        not_null: false, default: None, collation: None,
        checks: vec![("year_check".into(), "CHECK (VALUE >= 1901 AND VALUE <= 2155)".into()),
            ("year_late".into(), "CHECK (VALUE < 3000) NOT VALID".into())] };
    let mut film = table(1, "public.film", vec![
        column(100, "film_id", "integer", true, false),
        column(101, "title", "text", false, false),
        column(102, "rating", "public.mpaa_rating", false, true),
        column(103, "release_year", "public.year", false, true),
        column(104, "fulltext", "tsvector", false, false),
        column(105, "special_features", "text[]", false, true),
        column(106, "last_update", "timestamp with time zone", false, false),
    ]);
    let mut pk = index("film_pkey", &["film_id"], "PRIMARY KEY (film_id)");
    pk.primary = true;
    pk.unique = true;
    pk.constraint = true;
    let mut lower = index("idx_lower_title", &[""], "CREATE INDEX idx_lower_title ON public.film USING btree (lower(title))");
    lower.custom = true;
    film.native = Some(TableDefinition {
        original_name: "public.film".into(),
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
        }],
        dependencies: vec![
            crate::dbms::postgres::script::catalog::guarded_type(&crate::dbms::postgres::script::catalog::enum_statement(&enum_type, Q).unwrap(), "public", Q),
            crate::dbms::postgres::script::catalog::guarded_type(&crate::dbms::postgres::script::catalog::domain_statement(&domain, Q).unwrap(), "public", Q),
        ],
        ..Default::default()
    });
    let mut payment = table(2, "public.payment", vec![
        column(110, "payment_id", "integer", true, false),
        column(111, "film_id", "integer", false, false),
        column(112, "payment_date", "timestamp with time zone", true, false),
    ]);
    let mut payment_pk = index("payment_pkey", &["payment_date", "payment_id"], "PRIMARY KEY (payment_date, payment_id)");
    payment_pk.primary = true;
    payment_pk.unique = true;
    payment_pk.constraint = true;
    payment.native = Some(TableDefinition {
        original_name: "public.payment".into(),
        original_columns: payment.columns.clone(),
        columns: [("payment_id".into(), ColumnDefinition {
            identity: Some("GENERATED BY DEFAULT AS IDENTITY (START WITH 1 INCREMENT BY 1 MINVALUE 1 MAXVALUE 2147483647 CACHE 1)".into()),
            ..Default::default() })].into(),
        indexes: vec![payment_pk],
        storage: " PARTITION BY RANGE (payment_date)".into(),
        partitions: vec![PartitionDefinition {
            name: "public.payment_p2022_01".into(), parent: None,
            bound: "FOR VALUES FROM ('2022-01-01 00:00:00+00') TO ('2022-02-01 00:00:00+00')".into(), key: None,
            statements: vec!["CREATE INDEX idx_fk_payment_p2022_01_film_id ON public.payment_p2022_01 USING btree (film_id)".into()],
        }],
        foreign_keys: [("4242".into(), ForeignKeyDefinition { name: "payment_film_id_fkey".into(),
            delete_action: "CASCADE".into(), update_action: "NO_ACTION".into(), deferrable: "DEFERRABLE INITIALLY DEFERRED".into(),
            ..Default::default() })].into(),
        ..Default::default()
    });
    let relationship = Relationship { id: 50, from_table: 2, from_column: 111, to_table: 1, to_column: 100,
        foreign_key: Some(ForeignKeyPart { group: "4242".into(), ordinal: 0, count: 1, from_table: 2, from_column: 111, to_table: 1, to_column: 100 }) };
    let mut schema = Schema { tables: vec![film, payment], relationships: vec![relationship], procedures: Vec::new(),
        functions: Vec::new(), sequences: Vec::new(), synonyms: Vec::new(), catalog: Default::default(),
        views: Vec::new(), refresh_baseline: None, island_names: vec![] };
    schema.sequences.push(crate::ddl::metadata::SequenceDefinition {
        schema: "public".into(), name: "film_film_id_seq".into(), data_type: "integer".into(), start: "1".into(),
        increment: "1".into(), minimum: "1".into(), maximum: "2147483647".into(), cycle: false, cache: Some("1".into()),
        owned_by: Some(("public.film".into(), "film_id".into())),
    });
    schema.catalog.enum_types.push(enum_type);
    schema.catalog.domains.push(domain);
    schema.functions.push(crate::ddl::metadata::UserFunction {
        schema: "public".into(), name: "group_concat".into(), kind: "PG_AGGREGATE".into(), ansi: true, quoted: true,
        sql: Some("CREATE OR REPLACE AGGREGATE public.group_concat(text) (\n    SFUNC = public._group_concat,\n    STYPE = text\n)".into()),
        unsupported: vec![],
    });
    schema
}

fn position(sql: &str, needle: &str) -> usize {
    sql.find(needle).unwrap_or_else(|| panic!("missing {needle:?} in\n{sql}"))
}

#[test]
fn pagila_table_script_preserves_native_definitions_in_dependency_order() {
    let sql = super::script_tables(&pagila(), crate::system(PG), Q).unwrap();
    let enum_type = position(&sql, "CREATE TYPE public.mpaa_rating AS ENUM ('G', 'PG', 'PG-13', 'R', 'NC-17');");
    let domain = position(&sql, "CREATE DOMAIN public.year AS integer CONSTRAINT year_check CHECK (VALUE >= 1901 AND VALUE <= 2155);");
    position(&sql, "ALTER DOMAIN public.year ADD CONSTRAINT year_late CHECK (VALUE < 3000) NOT VALID;");
    position(&sql, "EXCEPTION WHEN duplicate_object THEN NULL;");
    let sequence = position(&sql, "CREATE SEQUENCE IF NOT EXISTS public.film_film_id_seq AS integer INCREMENT BY 1 MINVALUE 1 MAXVALUE 2147483647 START WITH 1 CACHE 1 NO CYCLE;");
    let film = position(&sql, "CREATE TABLE public.film (");
    assert!(enum_type < domain && domain < sequence && sequence < film, "{sql}");
    position(&sql, "    film_id integer NOT NULL DEFAULT nextval('public.film_film_id_seq'::regclass)");
    position(&sql, "    title text COLLATE pg_catalog.\"C\" NOT NULL");
    position(&sql, "    rating public.mpaa_rating NULL DEFAULT 'G'::public.mpaa_rating");
    position(&sql, "    release_year public.year NULL");
    position(&sql, "    special_features text[] NULL");
    position(&sql, "    CONSTRAINT film_pkey PRIMARY KEY (film_id)");
    position(&sql, "    payment_id integer NOT NULL GENERATED BY DEFAULT AS IDENTITY (START WITH 1");
    position(&sql, "    CONSTRAINT payment_pkey PRIMARY KEY (payment_date, payment_id)\n) PARTITION BY RANGE (payment_date);");
    let partition = position(&sql, "CREATE TABLE public.payment_p2022_01 PARTITION OF public.payment FOR VALUES FROM ('2022-01-01 00:00:00+00') TO ('2022-02-01 00:00:00+00');");
    position(&sql, "ALTER TABLE public.film ADD CONSTRAINT film_title_check CHECK ((title <> ''::text)) NOT VALID;");
    let indexes = position(&sql, "CREATE INDEX idx_title ON public.film USING btree (title);");
    position(&sql, "CREATE INDEX film_fulltext_idx ON public.film USING gist (fulltext);");
    position(&sql, "CREATE INDEX idx_lower_title ON public.film USING btree (lower(title));");
    let owner = position(&sql, "ALTER SEQUENCE public.film_film_id_seq OWNED BY public.film.film_id;");
    let key = position(&sql, "ALTER TABLE public.payment ADD CONSTRAINT payment_film_id_fkey FOREIGN KEY (film_id) REFERENCES public.film (film_id) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED;");
    let local = position(&sql, "CREATE INDEX idx_fk_payment_p2022_01_film_id ON public.payment_p2022_01 USING btree (film_id);");
    assert!(partition < indexes && indexes < owner && owner < key && key < local, "{sql}");
    assert!(!sql.contains("SET ANSI") && !sql.contains("GO\n") && !sql.contains("[public]"), "{sql}");
}

#[test]
fn pagila_renames_rebuild_safe_objects_and_reject_unsafe_stored_sql() {
    let mut schema = pagila();
    schema.tables[0].name = "public.movie".into();
    let sql = generate(&schema, crate::system(PG), &ObjectScript::Index(1, Some("idx_title".into())), Q).unwrap();
    assert!(sql.ends_with("CREATE INDEX idx_title ON public.movie USING btree (title);"), "{sql}");
    let sql = generate(&schema, crate::system(PG), &ObjectScript::Sequence("public.film_film_id_seq".into()), Q).unwrap();
    assert!(sql.contains("ALTER SEQUENCE public.film_film_id_seq OWNED BY public.movie.film_id;"), "{sql}");
    assert!(generate(&schema, crate::system(PG), &ObjectScript::Trigger(1, "public.last_updated".into()), Q).unwrap_err().contains("renamed table"));

    schema.tables[0].columns[1].name = "name".into();
    let sql = generate(&schema, crate::system(PG), &ObjectScript::Index(1, Some("idx_title".into())), Q).unwrap();
    assert!(sql.ends_with("CREATE INDEX idx_title ON public.movie USING btree (name);"), "{sql}");
    let error = generate(&schema, crate::system(PG), &ObjectScript::Index(1, Some("idx_lower_title".into())), Q).unwrap_err();
    assert!(error.contains("expressions"), "{error}");
    assert!(generate(&schema, crate::system(PG), &ObjectScript::Check(1, "film_title_check".into()), Q).unwrap_err().contains("renamed/deleted columns"));
    assert!(super::script_tables(&schema, crate::system(PG), Q).is_err());

    schema.tables[0].columns[0].name = "movie_id".into();
    let sql = generate(&schema, crate::system(PG), &ObjectScript::Key(1, "film_pkey".into()), Q).unwrap();
    assert!(sql.ends_with("ALTER TABLE public.movie ADD CONSTRAINT film_pkey PRIMARY KEY (movie_id);"), "{sql}");
}

#[test]
fn pagila_object_scripts_use_postgresql_syntax() {
    let schema = pagila();
    let trigger = generate(&schema, crate::system(PG), &ObjectScript::Triggers(Some(1)), Q).unwrap();
    assert!(trigger.contains("CREATE TRIGGER last_updated BEFORE UPDATE ON public.film FOR EACH ROW EXECUTE FUNCTION public.last_updated();"), "{trigger}");
    assert!(trigger.contains("ALTER TABLE public.film ENABLE ALWAYS TRIGGER last_updated;"), "{trigger}");
    let defaults = generate(&schema, crate::system(PG), &ObjectScript::Defaults(Some(1)), Q).unwrap();
    assert!(defaults.contains("ALTER TABLE public.film ALTER COLUMN rating SET DEFAULT 'G'::public.mpaa_rating;"), "{defaults}");
    let keys = generate(&schema, crate::system(PG), &ObjectScript::Keys(None), Q).unwrap();
    assert!(keys.contains("ALTER TABLE public.payment ADD CONSTRAINT payment_pkey PRIMARY KEY (payment_date, payment_id);"), "{keys}");
    assert!(!keys.contains("idx_title"), "{keys}");
    let foreign = generate(&schema, crate::system(PG), &ObjectScript::ForeignKeys(None), Q).unwrap();
    assert!(foreign.contains("REFERENCES public.film (film_id) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED;"), "{foreign}");
    let aggregate = generate(&schema, crate::system(PG), &ObjectScript::Function("public.group_concat".into()), Q).unwrap();
    assert!(aggregate.contains("CREATE OR REPLACE AGGREGATE public.group_concat(text) (\n    SFUNC = public._group_concat,\n    STYPE = text\n);"), "{aggregate}");
    let enums = generate(&schema, crate::system(PG), &ObjectScript::Catalog(CatalogKind::EnumType, None), Q).unwrap();
    assert!(enums.contains("CREATE TYPE public.mpaa_rating AS ENUM"), "{enums}");
    let domains = generate(&schema, crate::system(PG), &ObjectScript::Catalog(CatalogKind::Domain, Some("public.year".into())), Q).unwrap();
    assert!(domains.contains("CREATE DOMAIN public.year AS integer"), "{domains}");
    for script in [&trigger, &defaults, &keys, &foreign, &aggregate, &enums, &domains] {
        assert!(!script.contains("SET ANSI") && !script.contains("\nGO") && !script.contains("[public]"), "{script}");
    }
    assert!(generate(&schema, crate::system(Dbms::SqlServer), &ObjectScript::Catalog(CatalogKind::EnumType, None), Q).is_err());
    assert!(generate(&schema, crate::system(PG), &ObjectScript::Catalog(CatalogKind::DataType, None), Q).is_err());
    assert!(generate(&schema, crate::system(PG), &ObjectScript::Synonyms, Q).is_err());
}

#[test]
fn pg_index_rebuild_detects_custom_definitions() {
    let plain = index("idx_title", &["title"], "CREATE INDEX idx_title ON public.film USING btree (title)");
    assert!(!crate::dbms::postgres::script::index::is_custom(&plain, "public.film"));
    let mut descending = index("idx_desc", &["title"], "CREATE UNIQUE INDEX idx_desc ON public.film USING btree (title DESC) INCLUDE (rating)");
    descending.columns[0].1 = true;
    descending.unique = true;
    descending.included = vec!["rating".into()];
    assert!(!crate::dbms::postgres::script::index::is_custom(&descending, "public.film"));
    let operator_class = index("idx_ops", &["title"], "CREATE INDEX idx_ops ON public.film USING btree (title text_pattern_ops)");
    assert!(crate::dbms::postgres::script::index::is_custom(&operator_class, "public.film"));
    let expression = index("idx_expr", &[""], "CREATE INDEX idx_expr ON public.film USING btree (lower(title))");
    assert!(crate::dbms::postgres::script::index::is_custom(&expression, "public.film"));
    let mut unique = index("film_title_key", &["title"], "UNIQUE (title)");
    unique.constraint = true;
    unique.unique = true;
    assert!(!crate::dbms::postgres::script::index::is_custom(&unique, "public.film"));
    let mut nulls = index("film_title_key", &["title"], "UNIQUE NULLS NOT DISTINCT (title)");
    nulls.constraint = true;
    nulls.unique = true;
    assert!(crate::dbms::postgres::script::index::is_custom(&nulls, "public.film"));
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
