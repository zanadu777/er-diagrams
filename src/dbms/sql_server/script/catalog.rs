use super::table::literal;
use crate::dbms::sql_server::SQL_SERVER;
use crate::ddl::{identifier_quoting::IdentifierQuoting, metadata::*};
use crate::diagram::models::Schema;

pub fn generate_for(
    schema: &Schema,
    kind: CatalogKind,
    name: Option<&str>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let catalog = &schema.catalog;
    if kind.postgres_only()
        || matches!(
            kind,
            CatalogKind::Package
                | CatalogKind::Exception
                | CatalogKind::BlobFilter
                | CatalogKind::Collation
                | CatalogKind::Role
                | CatalogKind::RoleGrant
                | CatalogKind::DatabaseGrant
                | CatalogKind::RelationGrant
                | CatalogKind::ObjectGrant
        )
    {
        return Err(format!(
            "{} cannot be scripted for SQL Server.",
            kind.folder()
        ));
    }
    let statements: Vec<Result<String, String>> = match kind {
        CatalogKind::EnumType
        | CatalogKind::Domain
        | CatalogKind::CompositeType
        | CatalogKind::Extension
        | CatalogKind::Package
        | CatalogKind::Exception
        | CatalogKind::BlobFilter
        | CatalogKind::Collation => unreachable!("Unsupported catalog kinds are rejected above"),
        CatalogKind::Role => unreachable!("Unsupported catalog kinds are rejected above"),
        CatalogKind::RoleGrant => unreachable!("Unsupported catalog kinds are rejected above"),
        CatalogKind::DatabaseGrant => unreachable!("Unsupported catalog kinds are rejected above"),
        CatalogKind::RelationGrant => unreachable!("Unsupported catalog kinds are rejected above"),
        CatalogKind::ObjectGrant => unreachable!("Unsupported catalog kinds are rejected above"),
        CatalogKind::Schema => select(&catalog.schemas, |item| item.name.clone(), name)
            .into_iter()
            .map(|item| schema_statement(item, quoting))
            .collect(),
        CatalogKind::DataType => select(
            &catalog.data_types,
            |item| qualified(&item.schema, &item.name),
            name,
        )
        .into_iter()
        .map(|item| data_type_statement(item, quoting))
        .collect(),
        CatalogKind::TableType => select(
            &catalog.table_types,
            |item| qualified(&item.schema, &item.name),
            name,
        )
        .into_iter()
        .map(|item| table_type_statement(item, quoting))
        .collect(),
        CatalogKind::XmlSchemaCollection => select(
            &catalog.xml_schema_collections,
            |item| qualified(&item.schema, &item.name),
            name,
        )
        .into_iter()
        .map(|item| xml_statement(item, quoting))
        .collect(),
        CatalogKind::DatabaseTrigger => {
            select(&catalog.database_triggers, |item| item.name.clone(), name)
                .into_iter()
                .map(|item| trigger_statement(item, quoting))
                .collect()
        }
        CatalogKind::PartitionFunction => {
            select(&catalog.partition_functions, |item| item.name.clone(), name)
                .into_iter()
                .map(|item| partition_function_statement(item, quoting))
                .collect()
        }
        CatalogKind::PartitionScheme => {
            select(&catalog.partition_schemes, |item| item.name.clone(), name)
                .into_iter()
                .map(|item| partition_scheme_statement(item, quoting))
                .collect()
        }
    };
    crate::ddl::metadata::finish_catalog(kind, name, statements)
}

fn blank(text: &str) -> bool {
    text.trim().is_empty()
}

fn schema_guard(schema: &str, quoting: IdentifierQuoting) -> String {
    format!(
        "IF SCHEMA_ID({}) IS NULL EXEC({});",
        literal(schema),
        literal(&format!(
            "CREATE SCHEMA {}",
            quoting.quote(schema, SQL_SERVER)
        ))
    )
}

fn two_part(schema: &str, name: &str, quoting: IdentifierQuoting) -> String {
    format!(
        "{}.{}",
        quoting.quote(schema, SQL_SERVER),
        quoting.quote(name, SQL_SERVER)
    )
}

fn unsupported(label: &str, name: &str, reasons: &[String]) -> Result<(), String> {
    if reasons.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Cannot faithfully script {label} '{name}': {}.",
            reasons.join("; ")
        ))
    }
}

fn type_name(
    data_type: &str,
    type_schema: Option<&str>,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    match type_schema {
        Some(schema) => Ok(two_part(schema, data_type, quoting)),
        None => quoting.format_type(data_type, SQL_SERVER),
    }
}

pub fn schema_statement(
    schema: &SchemaDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if blank(&schema.name) {
        return Err("Imported schema name is missing.".into());
    }
    let mut statement = schema_guard(&schema.name, quoting);
    if !schema.owner.is_empty() && schema.owner != "dbo" {
        statement = format!("-- Owner {} is not scripted.\n{statement}", schema.owner);
    }
    Ok(statement)
}

pub fn data_type_statement(
    data_type: &DataTypeDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let name = qualified(&data_type.schema, &data_type.name);
    if blank(&data_type.schema) || blank(&data_type.name) || blank(&data_type.base_type) {
        return Err(format!(
            "User-defined data type '{name}' has invalid imported metadata."
        ));
    }
    unsupported("user-defined data type", &name, &data_type.unsupported)?;
    Ok(format!(
        "{}\nCREATE TYPE {} FROM {} {};",
        schema_guard(&data_type.schema, quoting),
        two_part(&data_type.schema, &data_type.name, quoting),
        quoting.format_type(&data_type.base_type, SQL_SERVER)?,
        if data_type.nullable {
            "NULL"
        } else {
            "NOT NULL"
        }
    ))
}

pub fn table_type_statement(
    table_type: &TableTypeDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let name = qualified(&table_type.schema, &table_type.name);
    let invalid = || format!("User-defined table type '{name}' has invalid imported metadata.");
    if blank(&table_type.schema) || blank(&table_type.name) || table_type.columns.is_empty() {
        return Err(invalid());
    }
    unsupported("user-defined table type", &name, &table_type.unsupported)?;
    let mut lines = Vec::new();
    for column in &table_type.columns {
        if blank(&column.name) {
            return Err(invalid());
        }
        let mut line = format!("    {}", quoting.quote(&column.name, SQL_SERVER));
        if let Some(expression) = &column.computed {
            line.push_str(&format!(" AS {expression}"));
            if column.persisted {
                line.push_str(" PERSISTED");
                if !column.nullable {
                    line.push_str(" NOT NULL");
                }
            }
        } else {
            if blank(&column.data_type) {
                return Err(invalid());
            }
            line.push_str(&format!(
                " {}",
                type_name(&column.data_type, column.type_schema.as_deref(), quoting)?
            ));
            if let Some(collation) = &column.collation {
                line.push_str(&format!(" COLLATE {collation}"));
            }
            if let Some((seed, increment)) = &column.identity {
                line.push_str(&format!(" IDENTITY({seed},{increment})"));
            }
            if column.rowguid {
                line.push_str(" ROWGUIDCOL");
            }
            line.push_str(if column.nullable {
                " NULL"
            } else {
                " NOT NULL"
            });
            if let Some(default) = &column.default {
                line.push_str(&format!(" DEFAULT {default}"));
            }
        }
        lines.push(line);
    }
    for index in &table_type.indexes {
        if index.columns.is_empty() {
            return Err(invalid());
        }
        let hash = index.hash_buckets.is_some();
        let columns = index
            .columns
            .iter()
            .map(|column| {
                let quoted = quoting.quote(&column.name, SQL_SERVER);
                if hash {
                    quoted
                } else {
                    format!(
                        "{quoted} {}",
                        if column.descending { "DESC" } else { "ASC" }
                    )
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        let head = if index.primary {
            "PRIMARY KEY".to_owned()
        } else if index.unique_constraint {
            "UNIQUE".to_owned()
        } else {
            format!("INDEX {}", quoting.quote(&index.name, SQL_SERVER))
        };
        let mut line = format!(
            "    {head} {}{} ({columns})",
            if index.clustered {
                "CLUSTERED"
            } else {
                "NONCLUSTERED"
            },
            if hash { " HASH" } else { "" }
        );
        if let Some(buckets) = &index.hash_buckets {
            if buckets.is_empty() || !buckets.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(invalid());
            }
            line.push_str(&format!(" WITH (BUCKET_COUNT = {buckets})"));
        }
        lines.push(line);
    }
    lines.extend(
        table_type
            .checks
            .iter()
            .map(|check| format!("    CHECK {check}")),
    );
    Ok(format!(
        "{}\nCREATE TYPE {} AS TABLE (\n{}\n){};",
        schema_guard(&table_type.schema, quoting),
        two_part(&table_type.schema, &table_type.name, quoting),
        lines.join(",\n"),
        if table_type.memory_optimized {
            "\nWITH (MEMORY_OPTIMIZED = ON)"
        } else {
            ""
        }
    ))
}

pub fn xml_statement(
    collection: &XmlSchemaCollection,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let name = qualified(&collection.schema, &collection.name);
    if blank(&collection.schema) || blank(&collection.name) {
        return Err(format!(
            "XML schema collection '{name}' has invalid imported metadata."
        ));
    }
    let content = collection.content.as_ref().filter(|content| !blank(content))
        .ok_or_else(|| format!("XML schema collection '{name}' has no visible content; VIEW DEFINITION permission is required."))?;
    Ok(format!(
        "{}\nCREATE XML SCHEMA COLLECTION {} AS {};",
        schema_guard(&collection.schema, quoting),
        two_part(&collection.schema, &collection.name, quoting),
        literal(content)
    ))
}

fn validate_trigger_declaration(sql: &str, name: &str) -> Result<(), String> {
    use sqlparser::{
        dialect::MsSqlDialect,
        tokenizer::{Token, Tokenizer},
    };
    let invalid = || {
        format!(
            "Database trigger '{name}' has an unsupported or renamed declaration; update its stored definition before scripting."
        )
    };
    let tokens = Tokenizer::new(&MsSqlDialect {}, sql)
        .tokenize()
        .map_err(|_| invalid())?;
    let tokens = tokens
        .into_iter()
        .filter(|token| !matches!(token, Token::Whitespace(_)))
        .take(8)
        .collect::<Vec<_>>();
    let word = |index: usize, expected: &str| {
        tokens.get(index).is_some_and(|token|
        matches!(token, Token::Word(word) if word.quote_style.is_none() && word.value.eq_ignore_ascii_case(expected)))
    };
    let mut index = 1;
    if !word(0, "CREATE") {
        return Err(invalid());
    }
    if word(1, "OR") {
        if !word(2, "ALTER") {
            return Err(invalid());
        }
        index = 3;
    }
    if !word(index, "TRIGGER") {
        return Err(invalid());
    }
    if !matches!(tokens.get(index + 1), Some(Token::Word(word)) if word.value == name) {
        return Err(invalid());
    }
    if !word(index + 2, "ON") || !word(index + 3, "DATABASE") {
        return Err(invalid());
    }
    Ok(())
}

pub fn trigger_statement(
    trigger: &DatabaseTrigger,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let name = &trigger.name;
    if blank(name) {
        return Err("Imported database trigger name is missing.".into());
    }
    unsupported("database trigger", name, &trigger.unsupported)?;
    let sql = trigger.sql.as_ref().filter(|sql| !blank(sql))
        .ok_or_else(|| format!("Database trigger '{name}' is encrypted, CLR-based or inaccessible; a visible T-SQL definition and VIEW DEFINITION permission are required."))?;
    let definition = crate::dbms::sql_server::import::metadata::creation_definition(sql)
        .map_err(|error| format!("Database trigger '{name}': {error}"))?;
    validate_trigger_declaration(&definition, name)?;
    let mut statement = format!(
        "SET ANSI_NULLS {};\nSET QUOTED_IDENTIFIER {};\nEXEC({});\nSET ANSI_NULLS ON;\nSET QUOTED_IDENTIFIER ON;",
        if trigger.ansi { "ON" } else { "OFF" },
        if trigger.quoted { "ON" } else { "OFF" },
        literal(&definition)
    );
    if trigger.disabled {
        statement.push_str(&format!(
            "\nDISABLE TRIGGER {} ON DATABASE;",
            quoting.quote(name, SQL_SERVER)
        ));
    }
    Ok(statement)
}

fn boundary(function: &str, value: &Option<PartitionValue>) -> Result<String, String> {
    let Some(value) = value else {
        return Ok("NULL".into());
    };
    let invalid = || {
        format!(
            "Partition function '{function}' has an unsupported boundary value '{}'.",
            value.value
        )
    };
    match value.base_type.to_ascii_lowercase().as_str() {
        "tinyint" | "smallint" | "int" | "bigint" | "decimal" | "numeric" | "float" | "real"
        | "money" | "smallmoney" | "bit" => {
            let digits = value.value.strip_prefix('-').unwrap_or(&value.value);
            if digits.is_empty()
                || !digits.starts_with(|ch: char| ch.is_ascii_digit())
                || !digits
                    .chars()
                    .all(|ch| ch.is_ascii_digit() || matches!(ch, '.' | 'e' | 'E' | '+' | '-'))
            {
                return Err(invalid());
            }
            Ok(value.value.clone())
        }
        "binary" | "varbinary" => {
            let hex = value.value.strip_prefix("0x").ok_or_else(invalid)?;
            if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(invalid());
            }
            Ok(value.value.clone())
        }
        "char" | "varchar" | "nchar" | "nvarchar" | "date" | "datetime" | "datetime2"
        | "smalldatetime" | "datetimeoffset" | "time" | "uniqueidentifier" => {
            Ok(literal(&value.value))
        }
        _ => Err(invalid()),
    }
}

pub fn partition_function_statement(
    function: &PartitionFunction,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if blank(&function.name) || blank(&function.parameter_type) {
        return Err(format!(
            "Partition function '{}' has invalid imported metadata.",
            function.name
        ));
    }
    let values = function
        .values
        .iter()
        .map(|value| boundary(&function.name, value))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!(
        "CREATE PARTITION FUNCTION {}({}) AS RANGE {} FOR VALUES ({});",
        quoting.quote(&function.name, SQL_SERVER),
        type_name(
            &function.parameter_type,
            function.parameter_type_schema.as_deref(),
            quoting
        )?,
        if function.range_right {
            "RIGHT"
        } else {
            "LEFT"
        },
        values.join(", ")
    ))
}

pub fn partition_scheme_statement(
    scheme: &PartitionScheme,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if blank(&scheme.name)
        || blank(&scheme.function)
        || scheme.filegroups.is_empty()
        || scheme.filegroups.iter().any(|group| blank(group))
    {
        return Err(format!(
            "Partition scheme '{}' has invalid imported metadata.",
            scheme.name
        ));
    }
    Ok(format!(
        "CREATE PARTITION SCHEME {} AS PARTITION {} TO ({});",
        quoting.quote(&scheme.name, SQL_SERVER),
        quoting.quote(&scheme.function, SQL_SERVER),
        scheme
            .filegroups
            .iter()
            .map(|group| quoting.quote(group, SQL_SERVER))
            .collect::<Vec<_>>()
            .join(", ")
    ))
}
