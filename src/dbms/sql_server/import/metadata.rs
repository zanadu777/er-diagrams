use crate::dbms::sql_server::script::table::{literal, quote};
use crate::ddl::metadata::{
    CheckDefinition, ColumnDefinition, ForeignKeyDefinition, IndexDefinition, TableDefinition,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use tiberius::{Client, Row};
pub type Connection = Client<tokio_util::compat::Compat<tokio::net::TcpStream>>;
pub mod indexes;

pub fn text(row: &Row, index: usize) -> Result<String, String> {
    row.try_get::<&str, _>(index)
        .map_err(|error| format!("Invalid text metadata at column {index}: {error}"))?
        .map(str::to_owned)
        .ok_or_else(|| format!("Missing scripting metadata at column {index}."))
}

pub fn optional(row: &Row, index: usize) -> Result<Option<String>, String> {
    row.try_get::<&str, _>(index)
        .map(|value| value.map(str::to_owned))
        .map_err(|error| format!("Invalid optional text metadata at column {index}: {error}"))
}

pub fn number(row: &Row, index: usize) -> Result<i32, String> {
    row.try_get::<i32, _>(index)
        .map_err(|error| format!("Invalid integer metadata at column {index}: {error}"))?
        .ok_or_else(|| format!("Missing scripting metadata at column {index}."))
}

pub async fn rows(client: &mut Connection, sql: &str) -> Result<Vec<Row>, String> {
    client
        .simple_query(sql)
        .await
        .map_err(|error| format!("Could not query table scripting metadata: {error}"))?
        .into_first_result()
        .await
        .map_err(|error| format!("Could not read table scripting metadata: {error}"))
}

pub async fn read(
    client: &mut Connection,
    ids: &HashMap<i32, usize>,
) -> Result<Vec<TableDefinition>, String> {
    let mut tables = vec![TableDefinition::default(); ids.len()];
    for row in rows(client,
        "SELECT t.object_id, ds.name, lob.name, \
         CONVERT(int,t.temporal_type), CONVERT(int,t.is_memory_optimized), \
         CONVERT(int,t.is_filetable), CONVERT(int,CASE WHEN ds.type = 'PS' THEN 1 ELSE 0 END) \
         FROM sys.tables t \
         LEFT JOIN sys.indexes i ON i.object_id=t.object_id AND i.index_id IN (0,1) \
         LEFT JOIN sys.data_spaces ds ON ds.data_space_id=i.data_space_id \
         LEFT JOIN sys.data_spaces lob ON lob.data_space_id=t.lob_data_space_id WHERE t.is_ms_shipped=0").await? {
        let id = number(&row, 0)?;
        let Some(&index) = ids.get(&id) else { continue };
        let metadata = &mut tables[index];
        if let Some(storage) = optional(&row, 1)? { metadata.storage = format!(" ON {}", quote(&storage)); }
        if let Some(lob) = optional(&row, 2)? { metadata.storage.push_str(&format!(" TEXTIMAGE_ON {}", quote(&lob))); }
        for (field, feature) in [(3, "temporal tables"), (4, "memory-optimized tables"), (5, "FileTables"), (6, "partitioned tables")] {
            if number(&row, field)? != 0 { metadata.unsupported.push(format!("{feature} are not supported yet")); }
        }
    }
    for row in rows(client,
        "SELECT c.object_id,c.name, \
         CASE WHEN ic.object_id IS NULL THEN NULL ELSE \
         N'IDENTITY(' + CONVERT(nvarchar(80),ic.seed_value) + N',' + CONVERT(nvarchar(80),ic.increment_value) + N')' + \
         CASE WHEN ic.is_not_for_replication=1 THEN N' NOT FOR REPLICATION' ELSE N'' END END, \
         cc.definition,CONVERT(int,COALESCE(cc.is_persisted,0)),CONVERT(int,c.is_rowguidcol),CONVERT(int,c.is_sparse), \
         c.collation_name,dc.name,dc.definition, \
         CASE WHEN c.xml_collection_id=0 THEN NULL ELSE QUOTENAME(xs.name)+N'.'+QUOTENAME(x.name) END, \
         CONVERT(int,c.is_xml_document),CONVERT(int,c.is_filestream),CONVERT(int,c.is_column_set), \
         CONVERT(int,c.generated_always_type),CONVERT(int,COALESCE(c.encryption_type,0)),CONVERT(int,c.is_hidden), \
         CONVERT(int,c.rule_object_id),CONVERT(int,CASE WHEN c.default_object_id<>0 AND dc.object_id IS NULL THEN 1 ELSE 0 END),CONVERT(int,c.is_computed), \
         CASE WHEN ty.is_user_defined=1 THEN bt.name ELSE NULL END, \
         CONVERT(int,c.max_length),CONVERT(int,c.precision),CONVERT(int,c.scale) \
         FROM sys.columns c JOIN sys.tables t ON t.object_id=c.object_id \
         JOIN sys.types ty ON ty.user_type_id=c.user_type_id \
         LEFT JOIN sys.types bt ON bt.user_type_id=c.system_type_id AND bt.is_user_defined=0 \
         LEFT JOIN sys.identity_columns ic ON ic.object_id=c.object_id AND ic.column_id=c.column_id \
         LEFT JOIN sys.computed_columns cc ON cc.object_id=c.object_id AND cc.column_id=c.column_id \
         LEFT JOIN sys.default_constraints dc ON dc.object_id=c.default_object_id \
         LEFT JOIN sys.xml_schema_collections x ON x.xml_collection_id=c.xml_collection_id \
         LEFT JOIN sys.schemas xs ON xs.schema_id=x.schema_id WHERE t.is_ms_shipped=0").await? {
        let Some(&index) = ids.get(&number(&row, 0)?) else { continue };
        if number(&row, 19)? != 0 && optional(&row, 3)?.is_none() {
            tables[index].unsupported.push("a computed expression is not visible; VIEW DEFINITION permission is required".into());
        }
        let alias_base = optional(&row, 20)?;
        let max_length = number(&row, 21)?;
        let precision = number(&row, 22)?;
        let scale = number(&row, 23)?;
        tables[index].columns.insert(text(&row, 1)?, ColumnDefinition {
            alias_base_type: alias_base.as_ref().map(|base| super::native_type(base, max_length, precision, scale)),
            alias_length: alias_base.as_ref().and_then(|base| super::logical_type(base, max_length, precision, scale).1),
            identity: optional(&row, 2)?, computed: optional(&row, 3)?, persisted: number(&row, 4)? != 0,
            rowguid: number(&row, 5)? != 0, sparse: number(&row, 6)? != 0, collation: optional(&row, 7)?,
            default: match (optional(&row, 8)?, optional(&row, 9)?) {
                (Some(name), Some(expression)) => Some((name, expression)),
                (None, None) => None,
                _ => return Err("A default constraint is not visible; VIEW DEFINITION permission is required.".into()),
            },
            xml_collection: optional(&row, 10)?, xml_document: number(&row, 11)? != 0, nullable_key: false,
            comment: None,
        });
        for (field, feature) in [(12,"FILESTREAM"),(13,"column sets"),(14,"generated-always columns"),(15,"encrypted columns"),(16,"hidden columns"),(17,"bound rules"),(18,"bound defaults")] {
            if number(&row, field)? != 0 { tables[index].unsupported.push(format!("{feature} are not supported yet")); }
        }
    }
    let [
        index_rows,
        column_rows,
        spatial_rows,
        fulltext_rows,
        fulltext_columns,
    ] = indexes::read(client).await?;
    let mut indexes = BTreeMap::<(i32, i32), IndexDefinition>::new();
    for row in index_rows {
        let object = number(&row, 0)?;
        let Some(&table) = ids.get(&object) else {
            continue;
        };
        let kind = text(&row, 3)?;
        if number(&row, 19)? > 1 {
            tables[table].unsupported.push(format!(
                "selective XML index '{}' cannot be scripted yet",
                text(&row, 2)?
            ));
        }
        if !matches!(
            kind.as_str(),
            "CLUSTERED" | "NONCLUSTERED" | "XML" | "SPATIAL"
        ) {
            tables[table].unsupported.push(format!(
                "{kind} index '{}' cannot be scripted yet",
                text(&row, 2)?
            ));
        }
        if optional(&row, 15)?.as_deref() == Some("PS") {
            tables[table].unsupported.push(format!(
                "partitioned index '{}' cannot be scripted yet",
                text(&row, 2)?
            ));
        }
        let filter = optional(&row, 7)?;
        if number(&row, 18)? != 0 && filter.is_none() {
            return Err(
                "An index filter is not visible; VIEW DEFINITION permission is required.".into(),
            );
        }
        let options = if kind == "XML" {
            optional(&row, 16)?.unwrap_or_default()
        } else if matches!(kind.as_str(), "CLUSTERED" | "NONCLUSTERED" | "SPATIAL") {
            let mut options = Vec::new();
            for (field, name) in [
                (9, "PAD_INDEX"),
                (10, "IGNORE_DUP_KEY"),
                (11, "ALLOW_ROW_LOCKS"),
                (12, "ALLOW_PAGE_LOCKS"),
            ] {
                options.push(format!(
                    "{name} = {}",
                    if number(&row, field)? != 0 {
                        "ON"
                    } else {
                        "OFF"
                    }
                ));
            }
            let fill = number(&row, 8)?;
            if fill > 0 {
                options.push(format!("FILLFACTOR = {fill}"));
            }
            format!(" WITH ({})", options.join(", "))
        } else {
            String::new()
        };
        indexes.insert(
            (object, number(&row, 1)?),
            IndexDefinition {
                name: text(&row, 2)?,
                kind,
                primary: number(&row, 4)? != 0,
                constraint: number(&row, 5)? != 0,
                unique: number(&row, 6)? != 0,
                filter,
                options,
                disabled: number(&row, 13)? != 0,
                storage: optional(&row, 14)?
                    .map_or(String::new(), |name| format!(" ON {}", quote(&name))),
                xml_parent: optional(&row, 17)?,
                ..Default::default()
            },
        );
    }
    indexes::read_columns(&mut indexes, column_rows)?;
    for row in spatial_rows {
        if let Some(index) = indexes.get_mut(&(number(&row, 0)?, number(&row, 1)?)) {
            let mut scheme = text(&row, 2)?;
            if optional(&row, 7)?.is_none() && !scheme.contains("AUTO") {
                scheme = scheme.replace("_GRID", "_AUTO_GRID");
            }
            let mut options = Vec::new();
            if scheme.starts_with("GEOMETRY") {
                options.push(format!(
                    "BOUNDING_BOX = ({}, {}, {}, {})",
                    text(&row, 3)?,
                    text(&row, 4)?,
                    text(&row, 5)?,
                    text(&row, 6)?
                ));
            }
            if !scheme.contains("AUTO") {
                options.push(format!(
                    "GRIDS = (LEVEL_1 = {}, LEVEL_2 = {}, LEVEL_3 = {}, LEVEL_4 = {})",
                    text(&row, 7)?,
                    text(&row, 8)?,
                    text(&row, 9)?,
                    text(&row, 10)?
                ));
            }
            options.push(format!("CELLS_PER_OBJECT = {}", number(&row, 11)?));
            index.options = format!(" USING {scheme} WITH ({})", options.join(", "));
        }
    }
    for ((object, _), index) in indexes {
        tables[ids[&object]].indexes.push(index);
    }
    for row in rows(client,
        "SELECT parent_object_id,name,definition,CONVERT(int,is_disabled),CONVERT(int,is_not_trusted),CONVERT(int,is_not_for_replication) FROM sys.check_constraints").await? {
        if let Some(&index) = ids.get(&number(&row, 0)?) {
            tables[index].checks.push(CheckDefinition { name: text(&row, 1)?, expression: text(&row, 2)?,
                disabled: number(&row, 3)? != 0, untrusted: number(&row, 4)? != 0, not_for_replication: number(&row, 5)? != 0, no_inherit: false, unnamed: false });
        }
    }
    for row in rows(client,
        "SELECT parent_object_id,object_id,name,delete_referential_action_desc,update_referential_action_desc, \
         CONVERT(int,is_disabled),CONVERT(int,is_not_trusted),CONVERT(int,is_not_for_replication) FROM sys.foreign_keys").await? {
        if let Some(&index) = ids.get(&number(&row, 0)?) {
            tables[index].foreign_keys.insert(number(&row, 1)?.to_string(), ForeignKeyDefinition {
                name: text(&row, 2)?, delete_action: text(&row, 3)?, update_action: text(&row, 4)?,
                disabled: number(&row, 5)? != 0, untrusted: number(&row, 6)? != 0, not_for_replication: number(&row, 7)? != 0,
                ..Default::default()
            });
        }
    }
    for row in rows(client,
        "SELECT DISTINCT c.object_id,s.name,ty.name,bt.name,CONVERT(int,ty.max_length),CONVERT(int,ty.precision),CONVERT(int,ty.scale), \
         CONVERT(int,ty.is_nullable),CONVERT(int,ty.is_assembly_type),CONVERT(int,ty.default_object_id),CONVERT(int,ty.rule_object_id) \
         FROM sys.columns c JOIN sys.types ty ON ty.user_type_id=c.user_type_id \
         JOIN sys.schemas s ON s.schema_id=ty.schema_id \
         LEFT JOIN sys.types bt ON bt.user_type_id=ty.system_type_id AND bt.is_user_defined=0 \
         WHERE ty.is_user_defined=1").await? {
        let Some(&index) = ids.get(&number(&row, 0)?) else { continue };
        if number(&row, 8)? != 0 || number(&row, 9)? != 0 || number(&row, 10)? != 0 {
            tables[index].unsupported.push("CLR types and alias types with bound rules/defaults are not supported yet".into()); continue;
        }
        let schema = text(&row, 1)?;
        tables[index].dependencies.push(schema_statement(&schema));
        tables[index].dependencies.push(format!("CREATE TYPE {}.{} FROM {} {};",
            quote(&schema),quote(&text(&row, 2)?), super::native_type(&text(&row, 3)?,number(&row, 4)?,number(&row, 5)?,number(&row, 6)?),
            if number(&row, 7)? != 0 { "NULL" } else { "NOT NULL" }));
    }
    for row in rows(client,
        "SELECT DISTINCT c.object_id,s.name,x.name,CONVERT(nvarchar(max),XML_SCHEMA_NAMESPACE(s.name,x.name)) \
         FROM sys.columns c JOIN sys.xml_schema_collections x ON x.xml_collection_id=c.xml_collection_id \
         JOIN sys.schemas s ON s.schema_id=x.schema_id WHERE c.xml_collection_id<>0").await? {
        if let Some(&index) = ids.get(&number(&row, 0)?) {
            let schema = text(&row, 1)?;
            tables[index].dependencies.push(schema_statement(&schema));
            tables[index].dependencies.push(format!("CREATE XML SCHEMA COLLECTION {}.{} AS {};",
                quote(&schema),quote(&text(&row, 2)?),literal(&text(&row, 3)?)));
        }
    }
    read_functions(client, ids, &mut tables).await?;
    read_triggers(client, ids, &mut tables).await?;
    read_fulltext(fulltext_rows, fulltext_columns, ids, &mut tables)?;
    for row in rows(
        client,
        "SELECT object_id FROM sys.partitions WHERE data_compression<>0",
    )
    .await?
    {
        if let Some(&index) = ids.get(&number(&row, 0)?) {
            tables[index]
                .unsupported
                .push("compressed table storage is not supported yet".into());
        }
    }
    Ok(tables)
}

pub async fn read_triggers(
    client: &mut Connection,
    ids: &HashMap<i32, usize>,
    tables: &mut [TableDefinition],
) -> Result<(), String> {
    for row in rows(client,
        "SELECT tr.parent_id,s.name,tr.name,m.definition,CONVERT(int,COALESCE(m.uses_ansi_nulls,1)), \
         CONVERT(int,COALESCE(m.uses_quoted_identifier,1)),CONVERT(int,tr.is_disabled), \
         CONVERT(int,COALESCE(OBJECTPROPERTY(tr.object_id,'ExecIsFirstInsertTrigger'),0)), \
         CONVERT(int,COALESCE(OBJECTPROPERTY(tr.object_id,'ExecIsLastInsertTrigger'),0)), \
         CONVERT(int,COALESCE(OBJECTPROPERTY(tr.object_id,'ExecIsFirstUpdateTrigger'),0)), \
         CONVERT(int,COALESCE(OBJECTPROPERTY(tr.object_id,'ExecIsLastUpdateTrigger'),0)), \
         CONVERT(int,COALESCE(OBJECTPROPERTY(tr.object_id,'ExecIsFirstDeleteTrigger'),0)), \
         CONVERT(int,COALESCE(OBJECTPROPERTY(tr.object_id,'ExecIsLastDeleteTrigger'),0)) \
         FROM sys.triggers tr JOIN sys.objects o ON o.object_id=tr.object_id \
         JOIN sys.schemas s ON s.schema_id=o.schema_id \
         LEFT JOIN sys.sql_modules m ON m.object_id=tr.object_id \
         WHERE tr.parent_class=1 AND tr.is_ms_shipped=0 ORDER BY tr.parent_id,s.name,tr.name").await? {
        let Some(&index) = ids.get(&number(&row, 0)?) else { continue };
        let mut orders = Vec::new();
        for (event, first, last) in [("INSERT",7,8),("UPDATE",9,10),("DELETE",11,12)] {
            if number(&row, first)? != 0 { orders.push((event.into(), "First".into())); }
            if number(&row, last)? != 0 { orders.push((event.into(), "Last".into())); }
        }
        tables[index].triggers.push(crate::ddl::metadata::TriggerDefinition {
            schema: text(&row, 1)?, name: text(&row, 2)?, sql: optional(&row, 3)?,
            ansi: number(&row, 4)? != 0, quoted: number(&row, 5)? != 0, disabled: number(&row, 6)? != 0, orders,
            unsupported: Vec::new(),
            mysql: None,
        });
    }
    Ok(())
}

pub fn read_fulltext(
    fulltext_rows: Vec<Row>,
    column_rows: Vec<Row>,
    ids: &HashMap<i32, usize>,
    tables: &mut [TableDefinition],
) -> Result<(), String> {
    use crate::ddl::metadata::FullTextDefinition;
    for row in fulltext_rows {
        let Some(&index) = ids.get(&number(&row, 0)?) else {
            continue;
        };
        let catalog = text(&row, 1)?;
        let stoplist = number(&row, 5)?;
        if stoplist > 0 || number(&row, 7)? != 0 {
            tables[index].unsupported.push(
                "custom full-text stoplists/search property lists are not supported yet".into(),
            );
        }
        tables[index].dependencies.push(format!(
            "IF NOT EXISTS (SELECT 1 FROM sys.fulltext_catalogs WHERE name = {}) EXEC({});",
            literal(&catalog),
            literal(&format!(
                "CREATE FULLTEXT CATALOG {} WITH ACCENT_SENSITIVITY = {}",
                quote(&catalog),
                if number(&row, 2)? != 0 { "ON" } else { "OFF" }
            ))
        ));
        tables[index].fulltext = Some(FullTextDefinition {
            catalog,
            key: text(&row, 3)?,
            tracking: text(&row, 4)?,
            system_stoplist: stoplist == 0,
            enabled: number(&row, 8)? != 0,
            columns: Vec::new(),
        });
    }
    for row in column_rows {
        if let Some(&index) = ids.get(&number(&row, 0)?) {
            let fulltext = tables[index]
                .fulltext
                .as_mut()
                .ok_or("Full-text index metadata is incomplete.")?;
            fulltext.columns.push((
                text(&row, 1)?,
                optional(&row, 2)?,
                number(&row, 3)?,
                number(&row, 4)? != 0,
            ));
        }
    }
    Ok(())
}

pub fn schema_statement(schema: &str) -> String {
    format!(
        "IF SCHEMA_ID({}) IS NULL EXEC({});",
        literal(schema),
        literal(&format!("CREATE SCHEMA {}", quote(schema)))
    )
}

pub struct FunctionDefinition {
    pub schema: String,
    pub sql: Option<String>,
    pub ansi: bool,
    pub quoted: bool,
    pub dependencies: Vec<String>,
    pub unsupported: Vec<String>,
}

pub const EXPRESSION_DEPENDENCIES_SQL: &str = "SELECT DISTINCT CASE WHEN o.parent_object_id<>0 THEN o.parent_object_id ELSE d.referencing_id END,d.referenced_id \
     FROM sys.sql_expression_dependencies d JOIN sys.objects o ON o.object_id=d.referencing_id \
     WHERE o.type IN ('U','C','D','FN','IF','TF','FS','FT') AND d.referenced_class=1 AND d.referenced_id IS NOT NULL \
     ORDER BY 1,2";

pub async fn read_functions(
    client: &mut Connection,
    ids: &HashMap<i32, usize>,
    tables: &mut [TableDefinition],
) -> Result<(), String> {
    let mut dependencies = HashMap::<i32, Vec<i32>>::new();
    for row in rows(client, EXPRESSION_DEPENDENCIES_SQL).await? {
        let object = number(&row, 0)?;
        let referenced = number(&row, 1)?;
        if ids.contains_key(&object) && object == referenced {
            continue;
        }
        dependencies.entry(object).or_default().push(referenced);
    }
    let mut functions = HashMap::new();
    for row in rows(client,
        "SELECT o.object_id,s.name,m.definition,CONVERT(int,COALESCE(m.uses_ansi_nulls,1)),CONVERT(int,COALESCE(m.uses_quoted_identifier,1)) \
         FROM sys.objects o JOIN sys.schemas s ON s.schema_id=o.schema_id \
         LEFT JOIN sys.sql_modules m ON m.object_id=o.object_id WHERE o.type IN ('FN','IF','TF','FS','FT')").await? {
        functions.insert(number(&row, 0)?, FunctionDefinition {
            schema: text(&row, 1)?,sql: optional(&row, 2)?,ansi: number(&row, 3)? != 0,quoted: number(&row, 4)? != 0,
            dependencies: Vec::new(),unsupported: Vec::new(),
        });
    }
    for row in rows(client,
        "SELECT CASE WHEN o.parent_object_id<>0 THEN o.parent_object_id ELSE d.referencing_id END \
         FROM sys.sql_expression_dependencies d JOIN sys.objects o ON o.object_id=d.referencing_id \
         WHERE o.type IN ('U','C','D','FN','IF','TF','FS','FT') AND d.referenced_class=1 AND d.referenced_id IS NULL").await? {
        let object = number(&row, 0)?;
        let error = "an expression has unresolved or cross-database dependencies; full database scripting is required";
        if let Some(&index) = ids.get(&object) { tables[index].unsupported.push(error.into()); }
        if let Some(function) = functions.get_mut(&object) { function.unsupported.push(error.into()); }
    }
    for row in rows(client,
        "SELECT DISTINCT c.object_id,s.name,ty.name,bt.name,CONVERT(int,ty.max_length),CONVERT(int,ty.precision),CONVERT(int,ty.scale), \
         CONVERT(int,ty.is_nullable),CONVERT(int,ty.is_assembly_type),CONVERT(int,ty.default_object_id),CONVERT(int,ty.rule_object_id) \
         FROM (SELECT object_id,user_type_id FROM sys.columns UNION SELECT object_id,user_type_id FROM sys.parameters) c \
         JOIN sys.types ty ON ty.user_type_id=c.user_type_id JOIN sys.schemas s ON s.schema_id=ty.schema_id \
         LEFT JOIN sys.types bt ON bt.user_type_id=ty.system_type_id AND bt.is_user_defined=0 \
         WHERE ty.is_user_defined=1 ORDER BY c.object_id,s.name,ty.name").await? {
        if let Some(function) = functions.get_mut(&number(&row, 0)?) {
            if number(&row, 8)? != 0 || number(&row, 9)? != 0 || number(&row, 10)? != 0 {
                function.unsupported.push("a required function uses a CLR type or a type with bound defaults/rules".into());
                continue;
            }
            let schema = text(&row, 1)?;
            function.dependencies.push(schema_statement(&schema));
            function.dependencies.push(format!("CREATE TYPE {}.{} FROM {} {};",
                quote(&schema),quote(&text(&row, 2)?),super::native_type(&text(&row, 3)?,number(&row, 4)?,number(&row, 5)?,number(&row, 6)?),
                if number(&row, 7)? != 0 { "NULL" } else { "NOT NULL" }));
        }
    }
    for row in rows(client,
        "SELECT DISTINCT p.object_id,s.name,x.name,CONVERT(nvarchar(max),XML_SCHEMA_NAMESPACE(s.name,x.name)) \
         FROM sys.parameters p JOIN sys.xml_schema_collections x ON x.xml_collection_id=p.xml_collection_id \
         JOIN sys.schemas s ON s.schema_id=x.schema_id WHERE p.xml_collection_id<>0 ORDER BY p.object_id,s.name,x.name").await? {
        if let Some(function) = functions.get_mut(&number(&row, 0)?) {
            let schema = text(&row, 1)?;
            function.dependencies.push(schema_statement(&schema));
            function.dependencies.push(format!("CREATE XML SCHEMA COLLECTION {}.{} AS {};",
                quote(&schema),quote(&text(&row, 2)?),literal(&text(&row, 3)?)));
        }
    }
    for (&object, &index) in ids {
        tables[index].unsupported.extend(table_dependency_errors(
            object,
            &dependencies,
            &functions,
        ));
        let mut output = Vec::new();
        let result = visit(
            object,
            &dependencies,
            &functions,
            &mut HashSet::new(),
            &mut HashSet::new(),
            &mut output,
        );
        match result {
            Ok(()) => tables[index].dependencies.extend(output),
            Err(error) => tables[index].unsupported.push(error),
        }
    }
    Ok(())
}

pub fn table_dependency_errors(
    object: i32,
    dependencies: &HashMap<i32, Vec<i32>>,
    functions: &HashMap<i32, FunctionDefinition>,
) -> Vec<String> {
    let mut children = dependencies
        .get(&object)
        .into_iter()
        .flatten()
        .copied()
        .filter(|child| *child != object && !functions.contains_key(child))
        .collect::<Vec<_>>();
    children.sort_unstable();
    children.dedup();
    children.into_iter().map(|child|
        format!("a table expression references non-function object {child}; full database scripting is required")).collect()
}

pub fn visit(
    id: i32,
    deps: &HashMap<i32, Vec<i32>>,
    functions: &HashMap<i32, FunctionDefinition>,
    visiting: &mut HashSet<i32>,
    done: &mut HashSet<i32>,
    output: &mut Vec<String>,
) -> Result<(), String> {
    if done.contains(&id) {
        return Ok(());
    }
    if !visiting.insert(id) {
        return Err("Cyclic function dependencies cannot be scripted safely.".into());
    }
    if let Some(children) = deps.get(&id) {
        for child in children {
            if functions.contains_key(child) {
                visit(*child, deps, functions, visiting, done, output)?;
            }
        }
    }
    if let Some(function) = functions.get(&id) {
        if deps
            .get(&id)
            .is_some_and(|children| children.iter().any(|child| !functions.contains_key(child)))
        {
            return Err("A table expression depends on a function that references other database objects; full database scripting is required.".into());
        }
        if !function.unsupported.is_empty() {
            return Err(function.unsupported.join("; "));
        }
        let definition = function.sql.as_ref().ok_or("A required function is encrypted or inaccessible; VIEW DEFINITION permission is required.")?;
        output.extend(function.dependencies.clone());
        output.push(schema_statement(&function.schema));
        output.push(format!("SET ANSI_NULLS {};\nSET QUOTED_IDENTIFIER {};\nEXEC({});\nSET ANSI_NULLS ON;\nSET QUOTED_IDENTIFIER ON;",
                if function.ansi { "ON" } else { "OFF" },if function.quoted { "ON" } else { "OFF" },literal(&creation_definition(definition)?)));
    }
    visiting.remove(&id);
    done.insert(id);
    Ok(())
}

pub fn creation_definition(sql: &str) -> Result<String, String> {
    let mut offset = 0;
    loop {
        let trimmed = sql[offset..].trim_start();
        offset = sql.len() - trimmed.len();
        if trimmed.starts_with("--") {
            let end = trimmed
                .find('\n')
                .ok_or("Required function contains no definition.")?;
            offset += end + 1;
        } else if trimmed.starts_with("/*") {
            let mut depth = 1;
            let mut end = 2;
            while depth > 0 && end < trimmed.len() {
                if trimmed[end..].starts_with("/*") {
                    depth += 1;
                    end += 2;
                } else if trimmed[end..].starts_with("*/") {
                    depth -= 1;
                    end += 2;
                } else {
                    end += trimmed[end..]
                        .chars()
                        .next()
                        .expect("comment character")
                        .len_utf8();
                }
            }
            if depth != 0 {
                return Err("Required function contains an unfinished comment.".into());
            }
            offset += end;
        } else {
            break;
        }
    }
    let tail = &sql[offset..];
    let word = tail
        .split_whitespace()
        .next()
        .ok_or("Required function has an empty definition.")?;
    if word.eq_ignore_ascii_case("ALTER") {
        Ok(format!("{}CREATE{}", &sql[..offset], &tail[word.len()..]))
    } else if word.eq_ignore_ascii_case("CREATE") {
        Ok(sql.to_owned())
    } else {
        Err("Required function has an unsupported definition.".into())
    }
}
