//! Native PostgreSQL metadata used to script physical models faithfully.

pub mod indexes;

use crate::dbms::postgres::POSTGRES;

use super::{USER_SCHEMAS, get, query};
use crate::dbms::postgres::script::catalog;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::metadata::ProcedureDefinition;
use crate::ddl::metadata::TriggerDefinition;
use crate::ddl::metadata::UserFunction;
use crate::ddl::metadata::{
    CheckDefinition, ColumnDefinition, ForeignKeyDefinition, PartitionDefinition, TableDefinition,
};
use crate::ddl::metadata::{
    CompositeTypeDefinition, DatabaseCatalog, DomainDefinition, EnumTypeDefinition,
    ExtensionDefinition, SchemaDefinition,
};
use crate::ddl::metadata::{SequenceDefinition, SequenceOwner};
use crate::import::csv::InferredTable;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct Metadata {
    pub table_definitions: Vec<TableDefinition>,
    pub sequences: Vec<SequenceDefinition>,
    pub functions: Vec<UserFunction>,
    pub procedures: Vec<ProcedureDefinition>,
    pub catalog: DatabaseCatalog,
}

pub(super) fn tables_filter() -> String {
    format!("c.relkind IN ('r', 'p') AND NOT c.relispartition AND {USER_SCHEMAS}")
}

fn not_extension_member(catalog: &str, alias: &str) -> String {
    format!(
        "NOT EXISTS (SELECT 1 FROM pg_depend x WHERE x.classid = '{catalog}'::regclass \
        AND x.objid = {alias}.oid AND x.deptype = 'e')"
    )
}

/// Element type for arrays, otherwise the type itself.
const ELEMENT: &str =
    "CASE WHEN t.typcategory = 'A' AND t.typelem <> 0 THEN t.typelem ELSE t.oid END";

pub fn column_extras_sql() -> String {
    format!(
        "SELECT a.attrelid::int8, a.attname::text, pg_get_expr(d.adbin, d.adrelid), a.attidentity::text, \
        a.attgenerated::text, \
        CASE WHEN a.attcollation <> 0 AND a.attcollation <> t.typcollation \
            THEN quote_ident(cn.nspname) || '.' || quote_ident(co.collname) END, \
        s.seqstart::text, s.seqincrement::text, s.seqmin::text, s.seqmax::text, s.seqcache::text, s.seqcycle, \
        ({ELEMENT})::int8 \
        FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid JOIN pg_namespace n ON n.oid = c.relnamespace \
        JOIN pg_type t ON t.oid = a.atttypid \
        LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum \
        LEFT JOIN pg_collation co ON co.oid = a.attcollation LEFT JOIN pg_namespace cn ON cn.oid = co.collnamespace \
        LEFT JOIN LATERAL (SELECT q.* FROM pg_depend dp JOIN pg_sequence q ON q.seqrelid = dp.objid \
            WHERE dp.classid = 'pg_class'::regclass AND dp.refobjid = a.attrelid AND dp.refobjsubid = a.attnum \
            AND dp.deptype = 'i' LIMIT 1) s ON true \
        WHERE a.attnum > 0 AND NOT a.attisdropped AND {} ORDER BY 1, a.attnum",
        tables_filter()
    )
}

pub fn table_info_sql() -> String {
    format!(
        "SELECT c.oid::int8, CASE WHEN c.relkind = 'p' THEN pg_get_partkeydef(c.oid) END, \
        c.relpersistence::text, c.reloftype <> 0, EXISTS (SELECT 1 FROM pg_inherits i WHERE i.inhrelid = c.oid), \
        c.relrowsecurity, array_to_string(c.reloptions, ', '), \
        (SELECT am.amname::text FROM pg_am am WHERE am.oid = c.relam) \
        FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE {}",
        tables_filter()
    )
}

pub fn partitions_sql() -> String {
    "WITH RECURSIVE tree AS ( \
        SELECT i.inhparent AS root, i.inhrelid AS child, i.inhparent AS parent, 1 AS depth \
        FROM pg_inherits i JOIN pg_class p ON p.oid = i.inhparent WHERE p.relkind = 'p' AND NOT p.relispartition \
        UNION ALL \
        SELECT t.root, i.inhrelid, i.inhparent, t.depth + 1 FROM tree t JOIN pg_inherits i ON i.inhparent = t.child) \
        SELECT t.root::int8, t.child::int8, n.nspname::text, c.relname::text, t.depth::int4, pn.nspname::text, \
        pc.relname::text, pg_get_expr(c.relpartbound, c.oid), CASE WHEN c.relkind = 'p' THEN pg_get_partkeydef(c.oid) END \
        FROM tree t JOIN pg_class c ON c.oid = t.child JOIN pg_namespace n ON n.oid = c.relnamespace \
        JOIN pg_class pc ON pc.oid = t.parent JOIN pg_namespace pn ON pn.oid = pc.relnamespace \
        WHERE c.relispartition ORDER BY 1, 5, 3, 4".into()
}

/// Indexes, constraints and triggers that exist only on a partition, not on its parent.
pub fn partition_objects_sql() -> String {
    "SELECT i.indrelid::int8, 1::int4, pg_get_indexdef(i.indexrelid) \
        FROM pg_index i JOIN pg_class c ON c.oid = i.indrelid \
        WHERE c.relispartition AND NOT EXISTS (SELECT 1 FROM pg_inherits h WHERE h.inhrelid = i.indexrelid) \
        AND NOT EXISTS (SELECT 1 FROM pg_constraint k WHERE k.conindid = i.indexrelid AND k.conrelid = i.indrelid) \
        UNION ALL \
        SELECT k.conrelid::int8, CASE k.contype WHEN 'f' THEN 2 ELSE 0 END::int4, \
        'ALTER TABLE ' || k.conrelid::regclass::text || ' ADD CONSTRAINT ' || quote_ident(k.conname) || ' ' \
            || pg_get_constraintdef(k.oid) \
        FROM pg_constraint k JOIN pg_class c ON c.oid = k.conrelid \
        WHERE c.relispartition AND k.conislocal AND k.coninhcount = 0 AND k.conparentid = 0 \
        AND k.contype IN ('p', 'u', 'f', 'c', 'x') \
        UNION ALL \
        SELECT t.tgrelid::int8, 3::int4, pg_get_triggerdef(t.oid) FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid \
        WHERE c.relispartition AND NOT t.tgisinternal AND t.tgparentid = 0 \
        ORDER BY 1, 2, 3".into()
}

pub fn checks_sql() -> String {
    format!(
        "SELECT k.conrelid::int8, k.conname::text, pg_get_expr(k.conbin, k.conrelid), k.convalidated, k.connoinherit \
        FROM pg_constraint k JOIN pg_class c ON c.oid = k.conrelid JOIN pg_namespace n ON n.oid = c.relnamespace \
        WHERE k.contype = 'c' AND k.conislocal AND {} ORDER BY 1, 2",
        tables_filter()
    )
}

pub fn foreign_key_extras_sql() -> String {
    "SELECT k.oid::int8, k.conrelid::int8, k.conname::text, k.confdeltype::text, k.confupdtype::text, \
        k.confmatchtype::text, k.condeferrable, k.condeferred, k.convalidated \
        FROM pg_constraint k WHERE k.contype = 'f' AND k.conparentid = 0 ORDER BY 1".into()
}

pub fn triggers_sql() -> String {
    format!(
        "SELECT t.tgrelid::int8, n.nspname::text, t.tgname::text, pg_get_triggerdef(t.oid), t.tgenabled::text \
        FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid JOIN pg_namespace n ON n.oid = c.relnamespace \
        WHERE NOT t.tgisinternal AND {} ORDER BY 1, 3",
        tables_filter()
    )
}

pub fn sequences_sql() -> String {
    format!(
        "SELECT n.nspname::text, c.relname::text, format_type(s.seqtypid, NULL), s.seqstart::text, \
        s.seqincrement::text, s.seqmin::text, s.seqmax::text, s.seqcache::text, s.seqcycle, \
        tn.nspname::text, tc.relname::text, a.attname::text \
        FROM pg_sequence s JOIN pg_class c ON c.oid = s.seqrelid JOIN pg_namespace n ON n.oid = c.relnamespace \
        LEFT JOIN pg_depend d ON d.classid = 'pg_class'::regclass AND d.objid = c.oid \
            AND d.refclassid = 'pg_class'::regclass AND d.deptype = 'a' AND d.refobjsubid > 0 \
        LEFT JOIN pg_attribute a ON a.attrelid = d.refobjid AND a.attnum = d.refobjsubid \
        LEFT JOIN pg_class tc ON tc.oid = d.refobjid LEFT JOIN pg_namespace tn ON tn.oid = tc.relnamespace \
        WHERE {USER_SCHEMAS} AND NOT EXISTS (SELECT 1 FROM pg_depend x WHERE x.classid = 'pg_class'::regclass \
            AND x.objid = c.oid AND x.deptype IN ('i', 'e')) \
        ORDER BY 1, 2"
    )
}

pub fn routines_sql() -> String {
    format!(
        "SELECT n.nspname::text, p.proname::text, pg_get_function_identity_arguments(p.oid), p.prokind::text, \
        CASE WHEN p.prokind <> 'a' THEN pg_get_functiondef(p.oid) END, \
        (count(*) OVER (PARTITION BY p.pronamespace, p.proname))::int4, \
        quote_ident(n.nspname) || '.' || quote_ident(p.proname), \
        CASE WHEN g.aggfnoid IS NOT NULL THEN g.aggtransfn::regproc::text END, \
        format_type(g.aggtranstype, NULL), \
        CASE WHEN g.aggfinalfn::oid <> 0 THEN g.aggfinalfn::regproc::text END, \
        CASE WHEN g.aggcombinefn::oid <> 0 THEN g.aggcombinefn::regproc::text END, \
        g.agginitval, (SELECT o.oprname::text FROM pg_operator o WHERE o.oid = g.aggsortop), p.proparallel::text, \
        COALESCE(g.aggkind::text, 'n'), COALESCE(g.aggmtransfn::oid <> 0 OR g.aggserialfn::oid <> 0 \
            OR g.aggtransspace <> 0 OR g.aggfinalextra OR g.aggfinalmodify <> 'r', false) \
        FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace LEFT JOIN pg_aggregate g ON g.aggfnoid = p.oid \
        WHERE {USER_SCHEMAS} AND {} ORDER BY 1, 2, 3",
        not_extension_member("pg_proc", "p")
    )
}

pub fn schemas_sql() -> String {
    format!(
        "SELECT n.nspname::text, pg_get_userbyid(n.nspowner)::text FROM pg_namespace n \
        WHERE {USER_SCHEMAS} AND {} ORDER BY 1",
        not_extension_member("pg_namespace", "n")
    )
}

pub fn enums_sql() -> String {
    format!(
        "SELECT t.oid::int8, n.nspname::text, t.typname::text, \
        ARRAY(SELECT e.enumlabel::text FROM pg_enum e WHERE e.enumtypid = t.oid ORDER BY e.enumsortorder) \
        FROM pg_type t JOIN pg_namespace n ON n.oid = t.typnamespace \
        WHERE t.typtype = 'e' AND {USER_SCHEMAS} AND {} ORDER BY 2, 3",
        not_extension_member("pg_type", "t")
    )
}

pub fn domains_sql() -> String {
    format!(
        "SELECT t.oid::int8, n.nspname::text, t.typname::text, format_type(t.typbasetype, t.typtypmod), \
        t.typnotnull, t.typdefault, \
        CASE WHEN t.typcollation <> 0 AND t.typcollation <> b.typcollation \
            THEN quote_ident(cn.nspname) || '.' || quote_ident(co.collname) END, \
        ARRAY(SELECT k.conname::text FROM pg_constraint k WHERE k.contypid = t.oid AND k.contype = 'c' ORDER BY k.conname), \
        ARRAY(SELECT pg_get_constraintdef(k.oid) FROM pg_constraint k WHERE k.contypid = t.oid AND k.contype = 'c' ORDER BY k.conname), \
        (CASE WHEN b.typcategory = 'A' AND b.typelem <> 0 THEN b.typelem ELSE b.oid END)::int8 \
        FROM pg_type t JOIN pg_namespace n ON n.oid = t.typnamespace JOIN pg_type b ON b.oid = t.typbasetype \
        LEFT JOIN pg_collation co ON co.oid = t.typcollation LEFT JOIN pg_namespace cn ON cn.oid = co.collnamespace \
        WHERE t.typtype = 'd' AND {USER_SCHEMAS} AND {} ORDER BY 2, 3",
        not_extension_member("pg_type", "t")
    )
}

pub fn composites_sql() -> String {
    format!(
        "SELECT t.oid::int8, n.nspname::text, t.typname::text, \
        ARRAY(SELECT a.attname::text FROM pg_attribute a WHERE a.attrelid = t.typrelid AND a.attnum > 0 \
            AND NOT a.attisdropped ORDER BY a.attnum), \
        ARRAY(SELECT format_type(a.atttypid, a.atttypmod) || CASE WHEN a.attcollation <> 0 AND a.attcollation <> at.typcollation \
            THEN ' COLLATE ' || quote_ident(cn.nspname) || '.' || quote_ident(co.collname) ELSE '' END \
            FROM pg_attribute a JOIN pg_type at ON at.oid = a.atttypid \
            LEFT JOIN pg_collation co ON co.oid = a.attcollation LEFT JOIN pg_namespace cn ON cn.oid = co.collnamespace \
            WHERE a.attrelid = t.typrelid AND a.attnum > 0 AND NOT a.attisdropped ORDER BY a.attnum), \
        ARRAY(SELECT (CASE WHEN at.typcategory = 'A' AND at.typelem <> 0 THEN at.typelem ELSE at.oid END)::int8 \
            FROM pg_attribute a JOIN pg_type at ON at.oid = a.atttypid \
            WHERE a.attrelid = t.typrelid AND a.attnum > 0 AND NOT a.attisdropped ORDER BY a.attnum) \
        FROM pg_type t JOIN pg_namespace n ON n.oid = t.typnamespace JOIN pg_class r ON r.oid = t.typrelid \
        WHERE t.typtype = 'c' AND r.relkind = 'c' AND {USER_SCHEMAS} AND {} ORDER BY 2, 3",
        not_extension_member("pg_type", "t")
    )
}

pub fn extensions_sql() -> String {
    "SELECT e.oid::int8, e.extname::text, n.nspname::text, e.extversion FROM pg_extension e \
        JOIN pg_namespace n ON n.oid = e.extnamespace WHERE e.extname <> 'plpgsql' ORDER BY 2"
        .into()
}

pub fn extension_types_sql() -> String {
    "SELECT d.objid::int8, d.refobjid::int8 FROM pg_depend d WHERE d.classid = 'pg_type'::regclass \
        AND d.refclassid = 'pg_extension'::regclass AND d.deptype = 'e'"
        .into()
}

pub fn action(code: &str) -> &'static str {
    match code {
        "r" => "RESTRICT",
        "c" => "CASCADE",
        "n" => "SET_NULL",
        "d" => "SET_DEFAULT",
        _ => "NO_ACTION",
    }
}

pub fn identity_clause(mode: &str, options: Option<[&str; 5]>, cycle: bool) -> Option<String> {
    let mode = match mode {
        "a" => "ALWAYS",
        "d" => "BY DEFAULT",
        _ => return None,
    };
    Some(match options {
        Some([start, increment, minimum, maximum, cache]) => format!(
            "GENERATED {mode} AS IDENTITY (START WITH {start} INCREMENT BY {increment} MINVALUE {minimum} MAXVALUE {maximum} CACHE {cache}{})",
            if cycle { " CYCLE" } else { "" }
        ),
        None => format!("GENERATED {mode} AS IDENTITY"),
    })
}

pub struct Aggregate<'a> {
    pub name: &'a str,
    pub arguments: &'a str,
    pub transition: &'a str,
    pub state_type: &'a str,
    pub final_function: Option<&'a str>,
    pub combine: Option<&'a str>,
    pub initial: Option<&'a str>,
    pub sort_operator: Option<&'a str>,
    pub parallel: &'a str,
}

pub fn aggregate_sql(aggregate: &Aggregate<'_>) -> String {
    let mut options = vec![
        format!("SFUNC = {}", aggregate.transition),
        format!("STYPE = {}", aggregate.state_type),
    ];
    if let Some(function) = aggregate.final_function {
        options.push(format!("FINALFUNC = {function}"));
    }
    if let Some(function) = aggregate.combine {
        options.push(format!("COMBINEFUNC = {function}"));
    }
    if let Some(initial) = aggregate.initial {
        options.push(format!(
            "INITCOND = {}",
            crate::dbms::postgres::script::literal(initial)
        ));
    }
    if let Some(operator) = aggregate.sort_operator {
        options.push(format!("SORTOP = {operator}"));
    }
    match aggregate.parallel {
        "s" => options.push("PARALLEL = SAFE".into()),
        "r" => options.push("PARALLEL = RESTRICTED".into()),
        _ => {}
    }
    format!(
        "CREATE OR REPLACE AGGREGATE {}({}) (\n    {}\n)",
        aggregate.name,
        if aggregate.arguments.is_empty() {
            "*"
        } else {
            aggregate.arguments
        },
        options.join(",\n    ")
    )
}

enum CatalogType {
    Enum(EnumTypeDefinition),
    Domain(DomainDefinition, Vec<i64>),
    Composite(CompositeTypeDefinition, Vec<i64>),
}

/// Creation statements for a user type and the user types it depends on, dependencies first.
fn type_dependencies(
    oid: i64,
    types: &HashMap<i64, CatalogType>,
    extensions: &HashMap<i64, String>,
    seen: &mut HashSet<i64>,
    out: &mut Vec<String>,
) -> Result<(), String> {
    if !seen.insert(oid) {
        return Ok(());
    }
    let quoting = IdentifierQuoting::WhenNeeded;
    if let Some(statement) = extensions.get(&oid) {
        if !out.contains(statement) {
            out.push(statement.clone());
        }
        return Ok(());
    }
    let (statement, schema) = match types.get(&oid) {
        None => return Ok(()),
        Some(CatalogType::Enum(item)) => (catalog::enum_statement(item, quoting)?, &item.schema),
        Some(CatalogType::Domain(item, base)) => {
            for dependency in base {
                type_dependencies(*dependency, types, extensions, seen, out)?;
            }
            (catalog::domain_statement(item, quoting)?, &item.schema)
        }
        Some(CatalogType::Composite(item, attributes)) => {
            for dependency in attributes {
                type_dependencies(*dependency, types, extensions, seen, out)?;
            }
            (catalog::composite_statement(item, quoting)?, &item.schema)
        }
    };
    let guarded = catalog::guarded_type(&statement, schema, quoting);
    if !out.contains(&guarded) {
        out.push(guarded);
    }
    Ok(())
}

pub async fn read(
    client: &tokio_postgres::Client,
    table_ids: &HashMap<i64, usize>,
    tables: &[InferredTable],
    native_types: &[Vec<String>],
) -> Result<Metadata, String> {
    let mut metadata = Metadata::default();
    let quoting = IdentifierQuoting::WhenNeeded;

    for row in query(client, "schemas", &schemas_sql()).await? {
        metadata.catalog.schemas.push(SchemaDefinition {
            name: get(&row, 0)?,
            owner: get(&row, 1)?,
        });
    }
    let mut types = HashMap::new();
    for row in query(client, "enum types", &enums_sql()).await? {
        let item = EnumTypeDefinition {
            schema: get(&row, 1)?,
            name: get(&row, 2)?,
            labels: get(&row, 3)?,
        };
        metadata.catalog.enum_types.push(item.clone());
        types.insert(get::<i64>(&row, 0)?, CatalogType::Enum(item));
    }
    for row in query(client, "domains", &domains_sql()).await? {
        let names: Vec<String> = get(&row, 7)?;
        let definitions: Vec<String> = get(&row, 8)?;
        let item = DomainDefinition {
            schema: get(&row, 1)?,
            name: get(&row, 2)?,
            base_type: get(&row, 3)?,
            not_null: get(&row, 4)?,
            default: get(&row, 5)?,
            collation: get(&row, 6)?,
            checks: names.into_iter().zip(definitions).collect(),
            unsupported: Vec::new(),
        };
        metadata.catalog.domains.push(item.clone());
        types.insert(
            get::<i64>(&row, 0)?,
            CatalogType::Domain(item, vec![get(&row, 9)?]),
        );
    }
    for row in query(client, "composite types", &composites_sql()).await? {
        let names: Vec<String> = get(&row, 3)?;
        let declarations: Vec<String> = get(&row, 4)?;
        let item = CompositeTypeDefinition {
            schema: get(&row, 1)?,
            name: get(&row, 2)?,
            attributes: names.into_iter().zip(declarations).collect(),
        };
        metadata.catalog.composite_types.push(item.clone());
        types.insert(
            get::<i64>(&row, 0)?,
            CatalogType::Composite(item, get(&row, 5)?),
        );
    }
    let mut extension_statements = HashMap::new();
    for row in query(client, "extensions", &extensions_sql()).await? {
        let item = ExtensionDefinition {
            name: get(&row, 1)?,
            schema: get(&row, 2)?,
            version: get(&row, 3)?,
        };
        extension_statements.insert(
            get::<i64>(&row, 0)?,
            catalog::extension_statement(&item, quoting)?,
        );
        metadata.catalog.extensions.push(item);
    }
    let mut extension_types = HashMap::new();
    for row in query(client, "extension types", &extension_types_sql()).await? {
        if let Some(statement) = extension_statements.get(&get::<i64>(&row, 1)?) {
            extension_types.insert(get::<i64>(&row, 0)?, statement.clone());
        }
    }

    metadata.table_definitions = tables
        .iter()
        .enumerate()
        .map(|(index, table)| TableDefinition {
            original_name: table.name.clone(),
            original_schema: table.schema_name.clone(),
            original_columns: table
                .columns
                .iter()
                .enumerate()
                .map(|(column, source)| crate::diagram::Column {
                    id: column as u64,
                    name: source.name.clone(),
                    data_type: native_types[index][column].clone(),
                    length: None,
                    primary_key: source.primary_key,
                    nullable: source.nullable,
                })
                .collect(),
            ..Default::default()
        })
        .collect();
    let definitions = &mut metadata.table_definitions;

    let mut seen = vec![HashSet::new(); definitions.len()];
    for row in query(client, "column details", &column_extras_sql()).await? {
        let Some(&index) = table_ids.get(&get::<i64>(&row, 0)?) else {
            continue;
        };
        let column: String = get(&row, 1)?;
        let expression: Option<String> = get(&row, 2)?;
        let generated: String = get(&row, 4)?;
        let sequence: [Option<String>; 5] = [
            get(&row, 6)?,
            get(&row, 7)?,
            get(&row, 8)?,
            get(&row, 9)?,
            get(&row, 10)?,
        ];
        let options = match &sequence {
            [Some(a), Some(b), Some(c), Some(d), Some(e)] => {
                Some([a.as_str(), b.as_str(), c.as_str(), d.as_str(), e.as_str()])
            }
            _ => None,
        };
        let cycle = get::<Option<bool>>(&row, 11)?.unwrap_or(false);
        let mut extra = ColumnDefinition {
            identity: identity_clause(&get::<String>(&row, 3)?, options, cycle),
            collation: get(&row, 5)?,
            ..Default::default()
        };
        if matches!(generated.as_str(), "s" | "v") {
            extra.computed = expression;
            extra.persisted = generated == "s";
        } else if extra.identity.is_none() {
            extra.default = expression.map(|expression| (column.clone(), expression));
        }
        type_dependencies(
            get(&row, 12)?,
            &types,
            &extension_types,
            &mut seen[index],
            &mut definitions[index].dependencies,
        )?;
        if extra != ColumnDefinition::default() {
            definitions[index].columns.insert(column, extra);
        }
    }

    for row in query(client, "table details", &table_info_sql()).await? {
        let Some(&index) = table_ids.get(&get::<i64>(&row, 0)?) else {
            continue;
        };
        let definition = &mut definitions[index];
        if let Some(key) = get::<Option<String>>(&row, 1)? {
            definition.storage.push_str(&format!(" PARTITION BY {key}"));
        }
        if let Some(method) = get::<Option<String>>(&row, 7)?.filter(|method| method != "heap") {
            definition
                .storage
                .push_str(&format!(" USING {}", quoting.quote(&method, POSTGRES)));
        }
        if let Some(options) = get::<Option<String>>(&row, 6)?.filter(|options| !options.is_empty())
        {
            definition.storage.push_str(&format!(" WITH ({options})"));
        }
        if get::<String>(&row, 2)? == "u" {
            definition.unsupported.push("UNLOGGED table".into());
        }
        if get::<bool>(&row, 3)? {
            definition.unsupported.push("typed table (OF type)".into());
        }
        if get::<bool>(&row, 4)? {
            definition
                .unsupported
                .push("table inheritance (INHERITS)".into());
        }
        if get::<bool>(&row, 5)? {
            definition
                .unsupported
                .push("row-level security policies".into());
        }
    }

    let mut partitions = HashMap::new();
    for row in query(client, "partitions", &partitions_sql()).await? {
        let Some(&index) = table_ids.get(&get::<i64>(&row, 0)?) else {
            continue;
        };
        let depth: i32 = get(&row, 4)?;
        let (schema, name): (String, String) = (get(&row, 2)?, get(&row, 3)?);
        let (parent_schema, parent): (String, String) = (get(&row, 5)?, get(&row, 6)?);
        partitions.insert(
            get::<i64>(&row, 1)?,
            (index, definitions[index].partitions.len()),
        );
        definitions[index].partitions.push(PartitionDefinition {
            identity: crate::diagram::TableIdentity {
                schema_name: Some(schema),
                name,
            },
            parent: (depth > 1).then(|| crate::diagram::TableIdentity {
                schema_name: Some(parent_schema),
                name: parent,
            }),
            bound: get::<Option<String>>(&row, 7)?.ok_or("Missing partition bound.")?,
            key: get(&row, 8)?,
            statements: Vec::new(),
        });
    }
    if !partitions.is_empty() {
        for row in query(client, "partition objects", &partition_objects_sql()).await? {
            if let Some(&(index, partition)) = partitions.get(&get::<i64>(&row, 0)?) {
                definitions[index].partitions[partition]
                    .statements
                    .push(get(&row, 2)?);
            }
        }
    }

    indexes::read(client, table_ids, definitions).await?;

    for row in query(client, "check constraints", &checks_sql()).await? {
        let Some(&index) = table_ids.get(&get::<i64>(&row, 0)?) else {
            continue;
        };
        definitions[index].checks.push(CheckDefinition {
            name: get(&row, 1)?,
            expression: get::<Option<String>>(&row, 2)?.unwrap_or_default(),
            untrusted: !get::<bool>(&row, 3)?,
            no_inherit: get(&row, 4)?,
            ..Default::default()
        });
    }

    for row in query(client, "foreign key details", &foreign_key_extras_sql()).await? {
        let Some(&index) = table_ids.get(&get::<i64>(&row, 1)?) else {
            continue;
        };
        let (deferrable, deferred): (bool, bool) = (get(&row, 6)?, get(&row, 7)?);
        definitions[index].foreign_keys.insert(
            get::<i64>(&row, 0)?.to_string(),
            ForeignKeyDefinition {
                name: get(&row, 2)?,
                delete_action: action(&get::<String>(&row, 3)?).into(),
                update_action: action(&get::<String>(&row, 4)?).into(),
                match_type: match get::<String>(&row, 5)?.as_str() {
                    "f" => "MATCH FULL",
                    "p" => "MATCH PARTIAL",
                    _ => "",
                }
                .into(),
                deferrable: match (deferrable, deferred) {
                    (true, true) => "DEFERRABLE INITIALLY DEFERRED",
                    (true, false) => "DEFERRABLE",
                    _ => "",
                }
                .into(),
                untrusted: !get::<bool>(&row, 8)?,
                ..Default::default()
            },
        );
    }

    for row in query(client, "triggers", &triggers_sql()).await? {
        let Some(&index) = table_ids.get(&get::<i64>(&row, 0)?) else {
            continue;
        };
        let enabled: String = get(&row, 4)?;
        definitions[index].triggers.push(TriggerDefinition {
            schema: get(&row, 1)?,
            name: get(&row, 2)?,
            sql: get(&row, 3)?,
            ansi: true,
            quoted: true,
            disabled: enabled == "D",
            mysql: None,
            orders: match enabled.as_str() {
                "R" => vec![("PG_ENABLE".into(), "REPLICA".into())],
                "A" => vec![("PG_ENABLE".into(), "ALWAYS".into())],
                _ => Vec::new(),
            },
            unsupported: Vec::new(),
        });
    }

    for row in query(client, "sequences", &sequences_sql()).await? {
        let owner: (Option<String>, Option<String>, Option<String>) =
            (get(&row, 9)?, get(&row, 10)?, get(&row, 11)?);
        metadata.sequences.push(SequenceDefinition {
            mariadb_definition: None,
            schema: get(&row, 0)?,
            name: get(&row, 1)?,
            data_type: get(&row, 2)?,
            start: get(&row, 3)?,
            increment: get(&row, 4)?,
            current_value: None,
            minimum: get(&row, 5)?,
            maximum: get(&row, 6)?,
            cache: Some(get(&row, 7)?),
            cycle: get(&row, 8)?,
            owned_by: match owner {
                (Some(schema), Some(table), Some(column)) => Some(SequenceOwner {
                    table: crate::diagram::TableIdentity {
                        schema_name: Some(schema),
                        name: table,
                    },
                    column,
                }),
                _ => None,
            },
            unsupported: Vec::new(),
        });
    }

    for row in query(client, "functions and procedures", &routines_sql()).await? {
        let schema: String = get(&row, 0)?;
        let name: String = get(&row, 1)?;
        let arguments: String = get(&row, 2)?;
        let kind: String = get(&row, 3)?;
        let overloads: i32 = get(&row, 5)?;
        let display = if overloads > 1 {
            format!("{name}({arguments})")
        } else {
            name
        };
        let mut sql: Option<String> = get(&row, 4)?;
        let mut unsupported = Vec::new();
        if kind == "a" {
            let qualified: String = get(&row, 6)?;
            let (transition, state_type): (Option<String>, Option<String>) =
                (get(&row, 7)?, get(&row, 8)?);
            let (final_function, combine): (Option<String>, Option<String>) =
                (get(&row, 9)?, get(&row, 10)?);
            let (initial, sort_operator): (Option<String>, Option<String>) =
                (get(&row, 11)?, get(&row, 12)?);
            let parallel: String = get(&row, 13)?;
            if get::<String>(&row, 14)? != "n" {
                unsupported.push("ordered-set or hypothetical-set aggregate".to_owned());
            }
            if get::<bool>(&row, 15)? {
                unsupported
                    .push("moving-aggregate, serialization or final-function modifiers".to_owned());
            }
            if let (Some(transition), Some(state_type)) = (transition, state_type) {
                sql = Some(aggregate_sql(&Aggregate {
                    name: &qualified,
                    arguments: &arguments,
                    transition: &transition,
                    state_type: &state_type,
                    final_function: final_function.as_deref(),
                    combine: combine.as_deref(),
                    initial: initial.as_deref(),
                    sort_operator: sort_operator.as_deref(),
                    parallel: &parallel,
                }));
            }
        }
        if kind == "p" {
            metadata.procedures.push(ProcedureDefinition {
                schema,
                name: display,
                sql,
                ansi: true,
                quoted: true,
                startup: false,
                mysql: None,
                unsupported,
            });
        } else {
            metadata.functions.push(UserFunction {
                mysql: None,
                schema,
                name: display,
                kind: match kind.as_str() {
                    "a" => "PG_AGGREGATE",
                    "w" => "PG_WINDOW",
                    _ => "PG_FUNCTION",
                }
                .into(),
                sql,
                ansi: true,
                quoted: true,
                unsupported,
            });
        }
    }
    Ok(metadata)
}
