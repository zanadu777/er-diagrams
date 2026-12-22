use crate::dbms::Scripter;
use crate::dbms::duckdb::DuckDb;
use crate::ddl::{
    Validated, identifier, identifier_quoting::IdentifierQuoting, object_script::ObjectScript,
    type_declaration,
};
use crate::diagram::{
    Table,
    models::{DatabaseView, Schema},
};
use sqlparser::{
    ast::{BinaryOperator, CastKind, Expr, Statement, UnaryOperator, Value},
    parser::Parser,
    tokenizer::{Token, Tokenizer, Whitespace},
};
use std::collections::{HashMap, HashSet};

const HEADER: &str =
    "-- DuckDB schemas, types, macros, tables, indexes, views and sequences; data is not included.";

pub fn generate(model: &Validated<'_>, quoting: IdentifierQuoting) -> Result<String, String> {
    let mut statements = schemas(model, quoting)?;
    for item in sorted_enums(model.schema)? {
        statements.push(enum_statement(item, quoting)?);
    }
    for item in sorted_aliases(model.schema, None)? {
        statements.push(alias_statement(item, quoting));
    }
    for sequence in sorted_sequences(model.schema) {
        statements.push(sequence_statement(sequence, quoting)?);
    }
    if !model.schema.functions.is_empty() {
        statements.extend(macro_statements(model.schema, None)?);
    }
    for table in ordered_tables(model)? {
        statements.push(create_table(model, table, quoting)?);
    }
    for table in &model.schema.tables {
        statements.extend(create_indexes(table, quoting)?);
        statements.extend(create_comments(table, quoting)?);
    }
    for view in ordered_views(model.schema)? {
        let definition = view.definition.as_deref().ok_or_else(|| {
            format!(
                "The definition of DuckDB view '{}' is unavailable.",
                view.name
            )
        })?;
        statements.push(DuckDb.script_view(definition));
    }
    Ok(join(statements))
}

pub(super) fn constant_macro_body(body: &str) -> bool {
    let dialect = sqlparser::dialect::DuckDbDialect {};
    let Ok(tokens) = Tokenizer::new(&dialect, body).tokenize() else {
        return false;
    };
    if tokens.iter().any(|token| {
        matches!(
            token,
            Token::Whitespace(
                Whitespace::SingleLineComment { .. } | Whitespace::MultiLineComment(_)
            )
        )
    }) {
        return false;
    }
    let Ok(mut parser) = Parser::new(&dialect).try_with_sql(body) else {
        return false;
    };
    let Ok(expression) = parser.parse_expr() else {
        return false;
    };
    fn constant(expression: &Expr, depth: usize) -> bool {
        if depth > 32 {
            return false;
        }
        match expression {
            Expr::Value(value) => matches!(
                value.value,
                Value::Number(_, _)
                    | Value::SingleQuotedString(_)
                    | Value::Boolean(_)
                    | Value::Null
            ),
            Expr::Nested(inner) => constant(inner, depth + 1),
            Expr::UnaryOp {
                op: UnaryOperator::Plus | UnaryOperator::Minus | UnaryOperator::Not,
                expr,
            } => constant(expr, depth + 1),
            Expr::Cast {
                kind: CastKind::Cast | CastKind::TryCast | CastKind::DoubleColon,
                expr,
                data_type,
                format: None,
            } => {
                supported_alias_type(&data_type.to_string())
                    && constant(expr, depth + 1)
            }
            Expr::BinaryOp { left, op, right } => {
                matches!(
                    op,
                    BinaryOperator::Plus
                        | BinaryOperator::Minus
                        | BinaryOperator::Multiply
                        | BinaryOperator::Divide
                        | BinaryOperator::Modulo
                        | BinaryOperator::DuckIntegerDivide
                        | BinaryOperator::StringConcat
                        | BinaryOperator::Eq
                        | BinaryOperator::NotEq
                        | BinaryOperator::Gt
                        | BinaryOperator::Lt
                        | BinaryOperator::GtEq
                        | BinaryOperator::LtEq
                        | BinaryOperator::And
                        | BinaryOperator::Or
                ) && constant(left, depth + 1)
                    && constant(right, depth + 1)
            }
            _ => false,
        }
    }
    parser.peek_token().token == Token::EOF && constant(&expression, 0)
}

pub(super) fn constant_macro_sql(schema: &str, name: &str, body: &str) -> String {
    let quote = |name: &str| IdentifierQuoting::Always.quote(name, &DuckDb);
    format!(
        "CREATE MACRO {}.{}() AS {};",
        quote(schema),
        quote(name),
        body.trim()
    )
}

pub(super) fn constant_macro_definition(
    function: &crate::ddl::metadata::UserFunction,
) -> Result<&str, String> {
    let invalid = || {
        format!(
            "Cannot faithfully script DuckDB functions or macros: '{}' has an unsupported definition.",
            function.qualified_name()
        )
    };
    if function.kind != "DUCKDB_MACRO"
        || !function.unsupported.is_empty()
        || function.ansi
        || function.quoted
        || function.mysql.is_some()
        || identifier(&function.schema, &DuckDb).is_err()
        || identifier(&function.name, &DuckDb).is_err()
    {
        return Err(invalid());
    }
    let sql = function.sql.as_deref().ok_or_else(invalid)?;
    let prefix = constant_macro_sql(&function.schema, &function.name, "");
    let prefix = prefix.strip_suffix(';').expect("generated macro suffix");
    let body = sql
        .strip_prefix(prefix)
        .and_then(|sql| sql.strip_suffix(';'))
        .ok_or_else(invalid)?;
    if !constant_macro_body(body)
        || sql != constant_macro_sql(&function.schema, &function.name, body)
    {
        return Err(invalid());
    }
    Ok(sql)
}

fn macro_statements(schema: &Schema, selected: Option<&str>) -> Result<Vec<String>, String> {
    let mut functions = schema
        .functions
        .iter()
        .filter(|function| selected.is_none_or(|name| function.qualified_name() == name))
        .collect::<Vec<_>>();
    if functions.is_empty() {
        return Err(if selected.is_some() {
            "The DuckDB macro no longer exists."
        } else {
            "No DuckDB macros are available."
        }
        .into());
    }
    if selected.is_some() && functions.len() != 1 {
        return Err("The selected DuckDB macro name is ambiguous.".into());
    }
    if schema.refresh_baseline.as_deref() != Some(schema.definition_key(true).as_str()) {
        return Err("Imported DuckDB macros or their schema were edited; stored definitions cannot be scripted safely.".into());
    }
    functions.sort_by(|a, b| (&a.schema, &a.name).cmp(&(&b.schema, &b.name)));
    let mut names = HashSet::new();
    functions
        .into_iter()
        .map(|function| {
            if !names.insert((function.schema.to_lowercase(), function.name.to_lowercase())) {
                return Err(format!(
                    "Duplicate DuckDB macro name '{}'.",
                    function.qualified_name()
                ));
            }
            constant_macro_definition(function).map(str::to_owned)
        })
        .collect()
}

pub fn ordered_views(schema: &Schema) -> Result<Vec<&DatabaseView>, String> {
    fn key(view: &DatabaseView) -> Result<(String, String), String> {
        let schema = view.schema_name.as_deref().unwrap_or("main");
        identifier(schema, &DuckDb)?;
        identifier(&view.name, &DuckDb)?;
        Ok((schema.to_lowercase(), view.name.to_lowercase()))
    }

    let mut views = HashMap::new();
    for (index, view) in schema.views.iter().enumerate() {
        if views.insert(key(view)?, index).is_some() {
            return Err(format!("Duplicate DuckDB view name '{}'.", view.name));
        }
    }
    let view_names = views.keys().map(|(_, name)| name.clone()).collect();
    let tables = schema
        .tables
        .iter()
        .map(table_key)
        .collect::<Result<HashSet<_>, _>>()?;
    let mut dependencies = Vec::with_capacity(schema.views.len());
    for view in &schema.views {
        let definition = view
            .definition
            .as_deref()
            .filter(|sql| !sql.trim().is_empty())
            .ok_or_else(|| {
                format!(
                    "The definition of DuckDB view '{}' is unavailable.",
                    view.name
                )
            })?;
        let statements = Parser::parse_sql(&sqlparser::dialect::DuckDbDialect {}, definition)
            .map_err(|error| format!("Cannot order DuckDB view '{}': {error}", view.name))?;
        let [Statement::CreateView { name, query, .. }] = statements.as_slice() else {
            return Err(format!(
                "DuckDB view '{}' must have exactly one CREATE VIEW definition.",
                view.name
            ));
        };
        let name_parts = crate::ddl::view_sql::object_parts(name).ok_or_else(|| {
            format!(
                "DuckDB view '{}' has an unsupported definition name.",
                view.name
            )
        })?;
        let definition_key = match name_parts.as_slice() {
            [name] => ("main".to_string(), name.to_lowercase()),
            [schema, name] => (schema.to_lowercase(), name.to_lowercase()),
            _ => {
                return Err(format!(
                    "DuckDB view '{}' has an unsupported definition name.",
                    view.name
                ));
            }
        };
        if definition_key != key(view)? {
            return Err(format!(
                "DuckDB view '{}' has a definition for a different view '{}'.",
                view.name, name
            ));
        }
        crate::ddl::view_sql::validate_cte_shadowing(query, &view_names)
            .map_err(|error| format!("Cannot order DuckDB view '{}': {error}", view.name))?;
        let references = crate::ddl::view_sql::query_references(query)
            .map_err(|error| format!("Cannot order DuckDB view '{}': {error}", view.name))?;
        let mut deps = HashSet::new();
        for parts in references {
            let reference = match parts.as_slice() {
                [name] => {
                    let name = name.to_lowercase();
                    if views
                        .keys()
                        .chain(tables.iter())
                        .any(|(schema, object)| schema != "main" && object == &name)
                    {
                        return Err(format!(
                            "Cannot order DuckDB view '{}': unqualified reference '{}' may depend on the original search path.",
                            view.name, name
                        ));
                    }
                    ("main".to_string(), name)
                }
                [schema, name] => (schema.to_lowercase(), name.to_lowercase()),
                _ => {
                    return Err(format!(
                        "Cannot order DuckDB view '{}': unsupported reference '{}'.",
                        view.name,
                        parts.join(".")
                    ));
                }
            };
            if let Some(index) = views.get(&reference) {
                deps.insert(*index);
            } else if !tables.contains(&reference) {
                return Err(format!(
                    "Cannot order DuckDB view '{}': referenced table or view '{}' is not in the model (unqualified names resolve in main).",
                    view.name,
                    parts.join(".")
                ));
            }
        }
        dependencies.push(deps);
    }
    let mut created = HashSet::new();
    let mut ordered = Vec::with_capacity(schema.views.len());
    while ordered.len() < schema.views.len() {
        let Some(index) = (0..schema.views.len())
            .find(|index| !created.contains(index) && dependencies[*index].is_subset(&created))
        else {
            let pending = schema
                .views
                .iter()
                .enumerate()
                .filter(|(index, _)| !created.contains(index))
                .map(|(_, view)| view.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            return Err(format!("DuckDB views have cyclic dependencies: {pending}."));
        };
        created.insert(index);
        ordered.push(&schema.views[index]);
    }
    Ok(ordered)
}

fn ordered_tables<'a>(model: &Validated<'a>) -> Result<Vec<&'a Table>, String> {
    let mut pending = model.schema.tables.iter().collect::<Vec<_>>();
    let mut created = std::collections::HashSet::new();
    let mut ordered = Vec::with_capacity(pending.len());
    while !pending.is_empty() {
        let next = pending.iter().position(|table| {
            model
                .foreign_keys
                .iter()
                .filter(|group| group[0].from_table == table.id && group[0].to_table != table.id)
                .all(|group| created.contains(&group[0].to_table))
        });
        let Some(index) = next else {
            return Err(
                "DuckDB tables have a cyclic foreign-key dependency and cannot be scripted in dependency order."
                    .into(),
            );
        };
        let table = pending.remove(index);
        created.insert(table.id);
        ordered.push(table);
    }
    Ok(ordered)
}

pub fn generate_selected(
    schema: &Schema,
    quoting: IdentifierQuoting,
    selected: Option<u64>,
) -> Result<String, String> {
    let model = Validated::new(schema, &DuckDb)?;
    let tables = match selected {
        Some(id) => schema
            .tables
            .iter()
            .filter(|table| table.id == id)
            .collect::<Vec<_>>(),
        None => ordered_tables(&model)?,
    };
    if tables.is_empty() {
        return Err(if selected.is_some() {
            "The selected DuckDB table no longer exists."
        } else {
            "No DuckDB tables are available to script."
        }
        .into());
    }
    let mut statements = schemas_for_tables(&tables, quoting)?;
    for table in tables {
        statements.push(create_table(&model, table, quoting)?);
        statements.extend(create_indexes(table, quoting)?);
        statements.extend(create_comments(table, quoting)?);
    }
    Ok(join(statements))
}

pub fn generate_object(
    schema: &Schema,
    object: &ObjectScript,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if let ObjectScript::Catalog(crate::ddl::metadata::CatalogKind::DataType, selected) = object {
        let aliases = sorted_aliases(schema, selected.as_deref())?;
        if aliases.is_empty() {
            return Err(if selected.is_some() {
                "The DuckDB user-defined type no longer exists."
            } else {
                "No DuckDB user-defined types are available."
            }
            .into());
        }
        return Ok(format!(
            "-- DuckDB user-defined types; their schemas must already exist.\n{}",
            aliases
                .into_iter()
                .map(|item| alias_statement(item, quoting))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }
    if let ObjectScript::Function(name) = object {
        return Ok(format!(
            "-- DuckDB macros; their schemas must already exist.\n{}",
            macro_statements(schema, Some(name))?.join("\n")
        ));
    }
    if matches!(object, ObjectScript::Functions) {
        return Ok(format!(
            "-- DuckDB macros; their schemas must already exist.\n{}",
            macro_statements(schema, None)?.join("\n")
        ));
    }
    if let ObjectScript::Catalog(crate::ddl::metadata::CatalogKind::EnumType, selected) = object {
        let all = sorted_enums(schema)?;
        let types = all
            .into_iter()
            .filter(|item| {
                selected.as_ref().is_none_or(|name| {
                    crate::ddl::metadata::qualified(&item.schema, &item.name) == *name
                })
            })
            .collect::<Vec<_>>();
        if types.is_empty() {
            return Err(if selected.is_some() {
                "The DuckDB enum type no longer exists."
            } else {
                "No imported DuckDB enum types are available."
            }
            .into());
        }
        let statements = types
            .into_iter()
            .map(|item| enum_statement(item, quoting))
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(format!(
            "-- DuckDB enum types; their schemas must already exist.\n{}",
            statements.join("\n")
        ));
    }
    if let ObjectScript::Catalog(crate::ddl::metadata::CatalogKind::Schema, selected) = object {
        let names = catalog_schema_names(schema)?;
        let selected_names = names
            .iter()
            .filter(|name| selected.as_ref().is_none_or(|selected| *name == selected))
            .collect::<Vec<_>>();
        if selected_names.is_empty() {
            return Err(if selected.is_some() {
                "The DuckDB schema no longer exists."
            } else {
                "No imported DuckDB schemas are available."
            }
            .into());
        }
        return Ok(format!(
            "-- DuckDB schemas; existing schemas are preserved.\n{}",
            selected_names
                .iter()
                .map(|name| format!(
                    "CREATE SCHEMA IF NOT EXISTS {};",
                    quoting.quote(name, &DuckDb)
                ))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }
    let sequences = match object {
        ObjectScript::Sequence(name) => schema
            .sequences
            .iter()
            .filter(|sequence| sequence.qualified_name() == *name)
            .collect::<Vec<_>>(),
        ObjectScript::Sequences => sorted_sequences(schema),
        _ => return Err(crate::dbms::unsupported_object("DuckDB")),
    };
    if sequences.is_empty() {
        return Err(if matches!(object, ObjectScript::Sequence(_)) {
            "The DuckDB sequence no longer exists."
        } else {
            "No imported DuckDB sequences are available."
        }
        .into());
    }
    if matches!(object, ObjectScript::Sequence(_)) && sequences.len() > 1 {
        return Err("The selected DuckDB sequence name is ambiguous.".into());
    }
    let statements = sequences
        .into_iter()
        .map(|sequence| sequence_statement(sequence, quoting))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(join(statements))
}

fn catalog_schema_names(schema: &Schema) -> Result<Vec<&str>, String> {
    let mut names = std::collections::BTreeMap::new();
    for entry in &schema.catalog.schemas {
        identifier(&entry.name, &DuckDb)?;
        if !entry.owner.is_empty() {
            return Err(format!(
                "DuckDB schema '{}' has unsupported owner metadata.",
                entry.name
            ));
        }
        if entry.name.eq_ignore_ascii_case("main") {
            return Err(
                "The built-in DuckDB schema 'main' must not be listed as a user schema.".into(),
            );
        }
        if names
            .insert(entry.name.to_ascii_lowercase(), entry.name.as_str())
            .is_some()
        {
            return Err(format!("Duplicate DuckDB schema name '{}'.", entry.name));
        }
    }
    Ok(names.into_values().collect())
}

pub(super) fn schema_names(schema: &Schema) -> Result<Vec<&str>, String> {
    fn add<'a>(schemas: &mut std::collections::BTreeMap<String, &'a str>, name: &'a str) {
        if !name.is_empty() && !name.eq_ignore_ascii_case("main") {
            schemas.entry(name.to_ascii_lowercase()).or_insert(name);
        }
    }
    let mut schemas = std::collections::BTreeMap::new();
    for name in catalog_schema_names(schema)? {
        schemas.insert(name.to_ascii_lowercase(), name);
    }
    for table in &schema.tables {
        identifier(&table.name, &DuckDb)?;
        if let Some(name) = &table.schema_name {
            identifier(name, &DuckDb)?;
            add(&mut schemas, name);
        }
    }
    for sequence in &schema.sequences {
        if !sequence.schema.is_empty() {
            identifier(&sequence.schema, &DuckDb)?;
        }
        for function in &schema.functions {
            identifier(&function.schema, &DuckDb)?;
            identifier(&function.name, &DuckDb)?;
            add(&mut schemas, &function.schema);
        }
        add(&mut schemas, &sequence.schema);
    }
    for item in &schema.catalog.enum_types {
        identifier(&item.schema, &DuckDb)?;
        add(&mut schemas, &item.schema);
    }
    for item in &schema.catalog.data_types {
        identifier(&item.schema, &DuckDb)?;
        add(&mut schemas, &item.schema);
    }
    for view in &schema.views {
        identifier(&view.name, &DuckDb)?;
        if let Some(name) = &view.schema_name {
            identifier(name, &DuckDb)?;
            add(&mut schemas, name);
        }
    }
    Ok(schemas.into_values().collect())
}

pub(super) fn supported_alias_type(value: &str) -> bool {
    let mut chars = value.chars().peekable();
    let mut quote = None;
    while let Some(c) = chars.next() {
        if matches!(c, '\'' | '"') && (quote.is_none() || quote == Some(c)) {
            if quote == Some(c) && chars.peek() == Some(&c) {
                chars.next();
            } else {
                quote = if quote.is_some() { None } else { Some(c) };
            }
        } else if quote.is_none()
            && ((c == '-' && chars.peek() == Some(&'-'))
                || (c == '/' && chars.peek() == Some(&'*')))
        {
            return false;
        }
    }
    quote.is_none() && supported_alias_type_depth(value, 0)
}

fn supported_alias_type_depth(value: &str, depth: usize) -> bool {
    if depth > 32 {
        return false;
    }
    let mut value = value.trim();
    let mut dimensions = 0;
    while let Some(prefix) = value.strip_suffix(']') {
        let Some((base, size)) = prefix.rsplit_once('[') else {
            return false;
        };
        if !size.is_empty()
            && (!size.bytes().all(|byte| byte.is_ascii_digit())
                || !matches!(size.parse::<u32>(), Ok(1..=100_000)))
        {
            return false;
        }
        dimensions += 1;
        if dimensions > 32 {
            return false;
        }
        value = base;
    }
    if let Some(labels) = value
        .strip_prefix("ENUM(")
        .and_then(|value| value.strip_suffix(')'))
    {
        let Some(labels) = alias_type_parts(labels) else {
            return false;
        };
        let mut unique = HashSet::new();
        return labels.iter().all(|label| {
            let Some(label) = alias_enum_label(label) else {
                return false;
            };
            unique.insert(label)
        });
    }
    if let Some(fields) = value
        .strip_prefix("MAP(")
        .and_then(|value| value.strip_suffix(')'))
    {
        let Some(fields) = alias_type_parts(fields) else {
            return false;
        };
        return matches!(fields.as_slice(), [key, value]
            if supported_alias_type_depth(key, depth + 1)
                && supported_alias_type_depth(value, depth + 1));
    }
    if value.starts_with("STRUCT(") || value.starts_with("UNION(") {
        use sqlparser::ast::{DataType, StructBracketKind};
        use sqlparser::tokenizer::Token;
        let Some((kind, fields)) = value.split_once('(') else {
            return false;
        };
        let Some(fields) = fields.strip_suffix(')').and_then(alias_type_parts) else {
            return false;
        };
        let mut definitions = Vec::with_capacity(fields.len());
        for field in &fields {
            let Some((name, field_type)) = alias_field_parts(field) else {
                return false;
            };
            if !supported_alias_type_depth(field_type, depth + 1) {
                return false;
            }
            definitions.push(format!("{name} INTEGER"));
        }
        let parsed_type = format!("{kind}({})", definitions.join(", "));
        let Ok(mut parser) = Parser::new(&sqlparser::dialect::DuckDbDialect {})
            .with_recursion_limit(64)
            .try_with_sql(&parsed_type)
        else {
            return false;
        };
        let Ok(data_type) = parser.parse_data_type() else {
            return false;
        };
        if parser.peek_token().token != Token::EOF {
            return false;
        }
        return match &data_type {
            DataType::Struct(fields, StructBracketKind::Parentheses) if !fields.is_empty() => {
                let mut names = HashSet::new();
                fields.iter().all(|field| {
                    let Some(name) = &field.field_name else {
                        return false;
                    };
                    matches!(name.quote_style, None | Some('"'))
                        && !name.value.trim().is_empty()
                        && !name.value.contains('\0')
                        && names.insert(name.value.to_ascii_lowercase())
                        && field.options.is_none()
                })
            }
            DataType::Union(fields) if !fields.is_empty() => {
                let mut names = HashSet::new();
                fields.iter().all(|field| {
                    let name = &field.field_name;
                    matches!(name.quote_style, None | Some('"'))
                        && !name.value.trim().is_empty()
                        && !name.value.contains('\0')
                        && names.insert(name.value.to_ascii_lowercase())
                })
            }
            _ => false,
        };
    }
    if matches!(
        value,
        "BOOLEAN"
            | "TINYINT"
            | "SMALLINT"
            | "INTEGER"
            | "BIGINT"
            | "HUGEINT"
            | "UTINYINT"
            | "USMALLINT"
            | "UINTEGER"
            | "UBIGINT"
            | "UHUGEINT"
            | "BIGNUM"
            | "FLOAT"
            | "DOUBLE"
            | "VARCHAR"
            | "BLOB"
            | "BIT"
            | "JSON"
            | "VARIANT"
            | "UUID"
            | "DATE"
            | "TIME"
            | "TIME_NS"
            | "TIME WITH TIME ZONE"
            | "TIMESTAMP"
            | "TIMESTAMP_S"
            | "TIMESTAMP_MS"
            | "TIMESTAMP_NS"
            | "TIMESTAMP WITH TIME ZONE"
            | "INTERVAL"
    ) {
        return true;
    }
    let Some(arguments) = value
        .strip_prefix("DECIMAL(")
        .and_then(|v| v.strip_suffix(')'))
    else {
        return false;
    };
    let Some((precision, scale)) = arguments.split_once(',') else {
        return false;
    };
    let parse = |s: &str| {
        if !s.trim().is_empty() && s.trim().bytes().all(|b| b.is_ascii_digit()) {
            s.trim().parse::<u8>().ok()
        } else {
            None
        }
    };
    matches!((parse(precision), parse(scale)), (Some(p @ 1..=38), Some(s)) if s <= p)
}

fn alias_type_parts(value: &str) -> Option<Vec<&str>> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut quote = None;
    let mut chars = value.char_indices().peekable();
    let mut start = 0;
    while let Some((index, ch)) = chars.next() {
        match ch {
            ch @ ('\'' | '"')
                if quote == Some(ch) && chars.peek().is_some_and(|(_, next)| *next == ch) =>
            {
                chars.next();
            }
            ch @ ('\'' | '"') if quote.is_none() => quote = Some(ch),
            ch if quote == Some(ch) => quote = None,
            '(' if quote.is_none() => depth += 1,
            ')' if quote.is_none() => depth = depth.checked_sub(1)?,
            ',' if quote.is_none() && depth == 0 => {
                parts.push(value[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    if quote.is_some() || depth != 0 {
        return None;
    }
    parts.push(value[start..].trim());
    if parts.iter().any(|part| part.is_empty()) {
        return None;
    }
    Some(parts)
}

fn alias_enum_label(value: &str) -> Option<String> {
    let value = value.strip_prefix('\'')?.strip_suffix('\'')?;
    let mut chars = value.chars();
    let mut label = String::new();
    while let Some(ch) = chars.next() {
        if ch == '\0' || (ch == '\'' && chars.next() != Some('\'')) {
            return None;
        }
        label.push(ch);
    }
    Some(label)
}

fn alias_field_parts(value: &str) -> Option<(&str, &str)> {
    let mut quoted = false;
    let mut chars = value.char_indices().peekable();
    while let Some((index, ch)) = chars.next() {
        match ch {
            '"' if quoted && chars.peek().is_some_and(|(_, next)| *next == '"') => {
                chars.next();
            }
            '"' => quoted = !quoted,
            ch if ch.is_whitespace() && !quoted => {
                let name = &value[..index];
                let field_type = value[index..].trim();
                return (!name.is_empty() && !field_type.is_empty()).then_some((name, field_type));
            }
            _ => {}
        }
    }
    None
}

fn sorted_aliases<'a>(
    schema: &'a Schema,
    selected: Option<&str>,
) -> Result<Vec<&'a crate::ddl::metadata::DataTypeDefinition>, String> {
    let mut names = HashSet::new();
    let mut displayed = HashSet::new();
    for item in &schema.catalog.enum_types {
        names.insert((
            item.schema.to_ascii_lowercase(),
            item.name.to_ascii_lowercase(),
        ));
        displayed.insert(crate::ddl::metadata::qualified(&item.schema, &item.name));
    }
    let mut types = schema.catalog.data_types.iter().collect::<Vec<_>>();
    for item in &types {
        identifier(&item.schema, &DuckDb)?;
        identifier(&item.name, &DuckDb)?;
        if !names.insert((
            item.schema.to_ascii_lowercase(),
            item.name.to_ascii_lowercase(),
        )) || !displayed.insert(crate::ddl::metadata::qualified(&item.schema, &item.name))
        {
            return Err(format!(
                "Duplicate or ambiguous DuckDB user-defined type '{}.{}'.",
                item.schema, item.name
            ));
        }
        if selected
            .is_none_or(|name| crate::ddl::metadata::qualified(&item.schema, &item.name) == name)
            && (!item.unsupported.is_empty()
                || !item.nullable
                || !supported_alias_type(&item.base_type))
        {
            return Err(format!(
                "Cannot faithfully script DuckDB user-defined type '{}.{}': unsupported type definition or metadata.",
                item.schema, item.name
            ));
        }
    }
    types.retain(|item| {
        selected
            .is_none_or(|name| crate::ddl::metadata::qualified(&item.schema, &item.name) == name)
    });
    types.sort_by(|a, b| (&a.schema, &a.name).cmp(&(&b.schema, &b.name)));
    Ok(types)
}

fn alias_statement(
    item: &crate::ddl::metadata::DataTypeDefinition,
    quoting: IdentifierQuoting,
) -> String {
    format!(
        "CREATE TYPE {}.{} AS {};",
        quoting.quote(&item.schema, &DuckDb),
        quoting.quote(&item.name, &DuckDb),
        item.base_type
    )
}

fn sorted_enums(schema: &Schema) -> Result<Vec<&crate::ddl::metadata::EnumTypeDefinition>, String> {
    let mut names = HashSet::new();
    let mut displayed = HashSet::new();
    let mut types = schema.catalog.enum_types.iter().collect::<Vec<_>>();
    for item in &types {
        identifier(&item.schema, &DuckDb)?;
        identifier(&item.name, &DuckDb)?;
        if !names.insert((
            item.schema.to_ascii_lowercase(),
            item.name.to_ascii_lowercase(),
        )) || !displayed.insert(crate::ddl::metadata::qualified(&item.schema, &item.name))
        {
            return Err(format!(
                "Duplicate or ambiguous DuckDB enum type '{}.{}'.",
                item.schema, item.name
            ));
        }
        if item.labels.is_empty() || item.labels.iter().any(|label| label.contains('\0')) {
            return Err(format!(
                "DuckDB enum type '{}.{}' has invalid labels.",
                item.schema, item.name
            ));
        }
        let mut labels = HashSet::new();
        if item.labels.iter().any(|label| !labels.insert(label)) {
            return Err(format!(
                "DuckDB enum type '{}.{}' has duplicate labels.",
                item.schema, item.name
            ));
        }
    }
    types.sort_by(|a, b| (&a.schema, &a.name).cmp(&(&b.schema, &b.name)));
    Ok(types)
}

fn enum_statement(
    item: &crate::ddl::metadata::EnumTypeDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let labels = item
        .labels
        .iter()
        .map(|label| format!("'{}'", label.replace('\'', "''")))
        .collect::<Vec<_>>()
        .join(", ");
    Ok(format!(
        "CREATE TYPE {}.{} AS ENUM ({});",
        quoting.quote(&item.schema, &DuckDb),
        quoting.quote(&item.name, &DuckDb),
        labels
    ))
}

fn schemas(model: &Validated<'_>, quoting: IdentifierQuoting) -> Result<Vec<String>, String> {
    Ok(schema_names(model.schema)?
        .into_iter()
        .map(|schema| format!("CREATE SCHEMA {};", quoting.quote(schema, &DuckDb)))
        .collect())
}

fn schemas_for_tables(
    tables: &[&Table],
    quoting: IdentifierQuoting,
) -> Result<Vec<String>, String> {
    let schemas = tables
        .iter()
        .map(|table| table_identifier_parts(table))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(schemas
        .into_iter()
        .filter_map(|parts| {
            (parts.len() == 2 && !parts[0].eq_ignore_ascii_case("main")).then_some(parts[0])
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .map(|schema| {
            format!(
                "CREATE SCHEMA IF NOT EXISTS {};",
                quoting.quote(schema, &DuckDb)
            )
        })
        .collect())
}

fn create_table(
    model: &Validated<'_>,
    table: &Table,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    if let Some(metadata) = &table.native {
        if !metadata.unsupported.is_empty() {
            return Err(format!(
                "Cannot faithfully script DuckDB table '{}': {}.",
                table.name,
                metadata.unsupported.join("; ")
            ));
        }
    }
    let metadata = table.native.as_ref();
    if metadata.is_some_and(|metadata| {
        metadata
            .columns
            .values()
            .any(|column| column.computed.is_some())
            && !columns_unchanged(table, metadata)
    }) {
        return Err(format!(
            "Cannot faithfully script DuckDB generated columns for '{}': one or more referenced columns were renamed or removed.",
            table.name
        ));
    }
    if metadata.is_some_and(|metadata| !metadata.checks.is_empty())
        && metadata.is_some_and(|metadata| !columns_unchanged(table, metadata))
    {
        return Err(format!(
            "Cannot faithfully script DuckDB CHECK constraints for '{}': one or more referenced columns were renamed or removed.",
            table.name
        ));
    }
    let name = qualified_table_name(table, quoting)?;
    let mut definitions = Vec::new();
    for column in &table.columns {
        let declaration = type_declaration(column, &DuckDb)?;
        let saved = metadata.and_then(|metadata| {
            metadata
                .original_columns
                .iter()
                .find(|saved| saved.id == column.id)
        });
        let extra = saved.and_then(|saved| metadata?.columns.get(&saved.name));
        let declaration_suffix = if let Some(extra) = extra.filter(|extra| extra.computed.is_some())
        {
            format!(
                " GENERATED ALWAYS AS ({}){}",
                extra
                    .computed
                    .as_deref()
                    .expect("computed column expression"),
                if extra.persisted { " STORED" } else { "" }
            )
        } else {
            extra
                .and_then(|extra| extra.default.as_ref())
                .map(|(_, expression)| format!(" DEFAULT {expression}"))
                .unwrap_or_default()
        };
        definitions.push(format!(
            "    {} {}{} {}",
            quoting.quote(&column.name, &DuckDb),
            declaration,
            declaration_suffix,
            if column.nullable { "NULL" } else { "NOT NULL" }
        ));
    }
    let primary = primary_columns(table)
        .into_iter()
        .map(|column| quoting.quote(&column.name, &DuckDb))
        .collect::<Vec<_>>();
    if !primary.is_empty() {
        definitions.push(format!("    PRIMARY KEY ({})", primary.join(", ")));
    }
    if let Some(metadata) = metadata {
        for index in metadata
            .indexes
            .iter()
            .filter(|index| index.constraint && index.unique && !index.primary)
        {
            let columns = index
                .columns
                .iter()
                .map(|(name, descending)| {
                    let column = crate::ddl::metadata::current_column(table, name)?;
                    Ok(format!(
                        "{}{}",
                        quoting.quote(&column.name, &DuckDb),
                        if *descending { " DESC" } else { "" }
                    ))
                })
                .collect::<Result<Vec<_>, String>>()?;
            if columns.is_empty() {
                return Err(format!(
                    "Cannot faithfully script DuckDB UNIQUE constraint '{}' on '{}': it has no columns.",
                    index.name, table.name
                ));
            }
            definitions.push(format!(
                "    CONSTRAINT {} UNIQUE ({})",
                quoting.quote(&index.name, &DuckDb),
                columns.join(", ")
            ));
        }
        for check in &metadata.checks {
            if check.expression.trim().is_empty() || check.expression.contains('\0') {
                return Err(format!(
                    "Cannot faithfully script DuckDB CHECK constraint '{}' on '{}': its expression is invalid.",
                    check.name, table.name
                ));
            }
            definitions.push(format!(
                "    CONSTRAINT {} CHECK ({})",
                quoting.quote(&check.name, &DuckDb),
                check.expression
            ));
        }
    }
    for key in model.unique_keys.get(&table.id).into_iter().flatten() {
        let represented = metadata.is_some_and(|metadata| {
            metadata.indexes.iter().any(|index| {
                if !index.constraint || !index.unique {
                    return false;
                }
                let mut ids = index
                    .columns
                    .iter()
                    .filter_map(|(name, _)| {
                        crate::ddl::metadata::current_column(table, name)
                            .ok()
                            .map(|column| column.id)
                    })
                    .collect::<Vec<_>>();
                let mut required = key.clone();
                ids.sort_unstable();
                required.sort_unstable();
                ids == required
            })
        });
        if represented {
            continue;
        }
        let columns = key
            .iter()
            .map(|id| {
                table
                    .columns
                    .iter()
                    .find(|column| column.id == *id)
                    .map(|column| quoting.quote(&column.name, &DuckDb))
                    .ok_or_else(|| {
                        format!("Unique-key column {id} is missing from '{}'.", table.name)
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        definitions.push(format!("    UNIQUE ({})", columns.join(", ")));
    }
    for group in model
        .foreign_keys
        .iter()
        .filter(|group| group[0].from_table == table.id)
    {
        let (_, _, target_table, _) = model.resolve(group[0]);
        let from = group
            .iter()
            .map(|link| {
                let (_, column, _, _) = model.resolve(link);
                quoting.quote(&column.name, &DuckDb)
            })
            .collect::<Vec<_>>();
        let to = group
            .iter()
            .map(|link| {
                let (_, _, _, column) = model.resolve(link);
                quoting.quote(&column.name, &DuckDb)
            })
            .collect::<Vec<_>>();
        definitions.push(format!(
            "    FOREIGN KEY ({}) REFERENCES {} ({})",
            from.join(", "),
            qualified_table_name(target_table, quoting)?,
            to.join(", ")
        ));
    }
    Ok(format!(
        "CREATE TABLE {name} (\n{}\n);",
        definitions.join(",\n")
    ))
}

pub(super) fn primary_columns(table: &Table) -> Vec<&crate::diagram::Column> {
    let current = table
        .columns
        .iter()
        .filter(|column| column.primary_key)
        .collect::<Vec<_>>();
    if let Some(metadata) = &table.native {
        if let Some(primary) = metadata
            .indexes
            .iter()
            .find(|index| index.primary && index.constraint)
        {
            let original = primary
                .columns
                .iter()
                .map(|(name, _)| crate::ddl::metadata::current_column(table, name))
                .collect::<Result<Vec<_>, _>>();
            if let Ok(original) = original {
                if original.len() == current.len()
                    && original.iter().all(|column| column.primary_key)
                    && original
                        .iter()
                        .map(|column| column.id)
                        .collect::<HashSet<_>>()
                        .len()
                        == current.len()
                {
                    return original;
                }
            }
        }
    }
    current
}

fn create_indexes(table: &Table, quoting: IdentifierQuoting) -> Result<Vec<String>, String> {
    let Some(metadata) = &table.native else {
        return Ok(Vec::new());
    };
    if metadata.indexes.is_empty() {
        return Ok(Vec::new());
    }
    let unchanged = columns_unchanged(table, metadata);
    let table_name = qualified_table_name(table, quoting)?;
    let mut indexes = metadata.indexes.iter().collect::<Vec<_>>();
    indexes.sort_by(|left, right| left.name.cmp(&right.name));
    indexes
        .into_iter()
        .map(|index| {
            if index.primary || index.constraint {
                return Ok(String::new());
            }
            if index.columns.is_empty() {
                if index.custom
                    && unchanged
                    && metadata.original_name == table.name
                    && metadata.original_schema == table.schema_name
                    && let Some(definition) = &index.definition
                {
                    return Ok(format!(
                        "{};",
                        definition.trim_end().trim_end_matches(';').trim_end()
                    ));
                }
                return Err(format!(
                    "Cannot faithfully script DuckDB index '{}': its expression cannot be rewritten after table or column changes.",
                    index.name
                ));
            }
            let columns = index
                .columns
                .iter()
                .map(|(name, descending)| {
                    let column = index_column(table, name)
                        .map_err(|error| {
                            format!("Cannot faithfully script DuckDB index '{}': {error}", index.name)
                        })?;
                    Ok::<_, String>(format!(
                        "{}{}",
                        quoting.quote(&column.name, &DuckDb),
                        if *descending { " DESC" } else { "" }
                    ))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let index_name = quoting.quote(&index.name, &DuckDb);
            Ok(format!(
                "CREATE {}INDEX {index_name} ON {table_name} ({});",
                if index.unique { "UNIQUE " } else { "" },
                columns.join(", ")
            ))
        })
        .filter(|statement| !matches!(statement, Ok(sql) if sql.is_empty()))
        .collect()
}

pub(super) fn index_column<'a>(
    table: &'a Table,
    original: &str,
) -> Result<&'a crate::diagram::Column, String> {
    if table
        .native
        .as_ref()
        .is_some_and(|metadata| metadata.original_columns.is_empty())
    {
        return table
            .columns
            .iter()
            .find(|column| column.name == original)
            .ok_or_else(|| {
                format!(
                    "Imported index references missing column '{}.{original}'.",
                    table.name
                )
            });
    }
    crate::ddl::metadata::current_column(table, original)
}

fn create_comments(table: &Table, quoting: IdentifierQuoting) -> Result<Vec<String>, String> {
    let Some(metadata) = &table.native else {
        return Ok(Vec::new());
    };
    let table_name = qualified_table_name(table, quoting)?;
    let mut statements = Vec::new();
    if let Some(comment) = &metadata.comment {
        statements.push(format!(
            "COMMENT ON TABLE {table_name} IS {};",
            string_literal(comment)?
        ));
    }
    for column in &table.columns {
        let Some(saved) = metadata
            .original_columns
            .iter()
            .find(|saved| saved.id == column.id)
        else {
            continue;
        };
        let Some(comment) = metadata
            .columns
            .get(&saved.name)
            .and_then(|metadata| metadata.comment.as_deref())
        else {
            continue;
        };
        statements.push(format!(
            "COMMENT ON COLUMN {table_name}.{} IS {};",
            quoting.quote(&column.name, &DuckDb),
            string_literal(comment)?
        ));
    }
    Ok(statements)
}

fn string_literal(value: &str) -> Result<String, String> {
    if value.contains('\0') {
        return Err("DuckDB comments cannot contain a NUL character.".into());
    }
    Ok(format!("'{}'", value.replace('\'', "''")))
}

fn table_identifier_parts(table: &Table) -> Result<Vec<&str>, String> {
    identifier(&table.name, &DuckDb)?;
    if let Some(schema) = &table.schema_name {
        identifier(schema, &DuckDb)?;
        Ok(vec![schema, &table.name])
    } else {
        Ok(vec![&table.name])
    }
}

fn table_key(table: &Table) -> Result<(String, String), String> {
    table_identifier_parts(table)?;
    Ok((
        table.schema_name.as_deref().unwrap_or("main").to_lowercase(),
        table.name.to_lowercase(),
    ))
}

fn qualified_table_name(table: &Table, quoting: IdentifierQuoting) -> Result<String, String> {
    Ok(table_identifier_parts(table)?
        .into_iter()
        .map(|part| quoting.quote(part, &DuckDb))
        .collect::<Vec<_>>()
        .join("."))
}

fn sorted_sequences(schema: &Schema) -> Vec<&crate::ddl::metadata::SequenceDefinition> {
    let mut sequences = schema.sequences.iter().collect::<Vec<_>>();
    sequences.sort_by_cached_key(|sequence| sequence.qualified_name());
    sequences
}

fn sequence_statement(
    sequence: &crate::ddl::metadata::SequenceDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    let start = sequence_next_value(sequence)?;
    Ok(format!(
        "CREATE SEQUENCE {}.{} START WITH {start} INCREMENT BY {} MINVALUE {} MAXVALUE {} {};",
        quoting.quote(&sequence.schema, &DuckDb),
        quoting.quote(&sequence.name, &DuckDb),
        sequence.increment,
        sequence.minimum,
        sequence.maximum,
        if sequence.cycle { "CYCLE" } else { "NO CYCLE" }
    ))
}

pub(super) fn sequence_next_value(
    sequence: &crate::ddl::metadata::SequenceDefinition,
) -> Result<i64, String> {
    let name = sequence.qualified_name();
    if !sequence.unsupported.is_empty() {
        return Err(format!(
            "Cannot faithfully script DuckDB sequence '{name}': {}.",
            sequence.unsupported.join("; ")
        ));
    }
    let values = [
        sequence.start.parse::<i64>(),
        sequence.increment.parse::<i64>(),
        sequence.minimum.parse::<i64>(),
        sequence.maximum.parse::<i64>(),
    ];
    let [Ok(start), Ok(increment), Ok(minimum), Ok(maximum)] = values else {
        return Err(format!(
            "DuckDB sequence '{name}' has invalid numeric metadata."
        ));
    };
    if sequence.name.trim().is_empty()
        || sequence.schema.trim().is_empty()
        || sequence.name.contains('\0')
        || sequence.schema.contains('\0')
        || increment == 0
        || minimum > maximum
        || start < minimum
        || start > maximum
    {
        return Err(format!("DuckDB sequence '{name}' has invalid metadata."));
    }
    if sequence.cache.is_some()
        || sequence.owned_by.is_some()
        || !sequence.data_type.eq_ignore_ascii_case("BIGINT")
    {
        return Err(format!(
            "Cannot faithfully script DuckDB sequence '{name}': unsupported sequence metadata."
        ));
    }
    let start = if let Some(current_value) = &sequence.current_value {
        let current_value = current_value
            .parse::<i64>()
            .map_err(|_| format!("DuckDB sequence '{name}' has an invalid current value."))?;
        if current_value < minimum || current_value > maximum {
            return Err(format!(
                "DuckDB sequence '{name}' has an invalid current value."
            ));
        }
        let next = i128::from(current_value) + i128::from(increment);
        if next > i128::from(maximum) || next < i128::from(minimum) {
            if !sequence.cycle {
                return Err(format!(
                    "Cannot faithfully script DuckDB sequence '{name}': its current value is exhausted and it does not cycle."
                ));
            }
            if increment > 0 { minimum } else { maximum }
        } else {
            next as i64
        }
    } else {
        start
    };
    Ok(start)
}

fn columns_unchanged(table: &Table, metadata: &crate::ddl::metadata::TableDefinition) -> bool {
    metadata.original_columns.iter().all(|saved| {
        table
            .columns
            .iter()
            .any(|column| column.id == saved.id && column.name == saved.name)
    })
}

fn join(statements: Vec<String>) -> String {
    format!("{HEADER}\n\n{}", statements.join("\n\n"))
}
