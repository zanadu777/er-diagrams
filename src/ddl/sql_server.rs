use super::{Validated, table_name_parts, type_declaration};
use crate::diagram::{Column, models::Dbms};
use super::identifier_quoting::IdentifierQuoting;

pub fn quote(name: &str) -> String {
    IdentifierQuoting::Always.quote(name, Dbms::SqlServer)
}

pub fn table_name(name: &str, quoting: IdentifierQuoting) -> Result<String, String> {
    Ok(table_name_parts(name, Dbms::SqlServer)?
        .into_iter()
        .map(|name| quoting.quote(name, Dbms::SqlServer))
        .collect::<Vec<_>>()
        .join("."))
}

pub fn generate(model: &Validated<'_>, quoting: IdentifierQuoting) -> Result<String, String> {
    let quote = |name: &str| quoting.quote(name, Dbms::SqlServer);
    let table_name = |name: &str| table_name(name, quoting);
    let mut statements = Vec::new();
    for table in &model.schema.tables {
        let mut definitions = Vec::new();
        for column in &table.columns {
            definitions.push(format!(
                "    {} {} {}",
                quote(&column.name),
                quoting.format_type(&type_declaration(column, Dbms::SqlServer)?, Dbms::SqlServer)?,
                if column.nullable { "NULL" } else { "NOT NULL" }
            ));
        }
        let keys: Vec<_> = table
            .columns
            .iter()
            .filter(|column| column.primary_key)
            .map(|column| quote(&column.name))
            .collect();
        if !keys.is_empty() {
            definitions.push(format!("    PRIMARY KEY ({})", keys.join(", ")));
        }
        if let Some(keys) = model.unique_keys.get(&table.id) {
            for key in keys {
                let columns = key.iter().map(|id| {
                    quote(&table.columns.iter().find(|column| column.id == *id).expect("validated key").name)
                }).collect::<Vec<_>>();
                definitions.push(format!("    UNIQUE ({})", columns.join(", ")));
            }
        }
        statements.push(format!(
            "CREATE TABLE {} (\n{}\n);",
            table_name(&table.name)?,
            definitions.join(",\n")
        ));
    }
    for group in &model.foreign_keys {
        let (source_table, _, target_table, _) = model.resolve(group[0]);
        let sources = group.iter().map(|link| quote(&model.resolve(link).1.name)).collect::<Vec<_>>();
        let targets = group.iter().map(|link| quote(&model.resolve(link).3.name)).collect::<Vec<_>>();
        statements.push(format!(
            "ALTER TABLE {} ADD FOREIGN KEY ({}) REFERENCES {} ({});",
            table_name(&source_table.name)?,
            sources.join(", "),
            table_name(&target_table.name)?,
            targets.join(", ")
        ));
    }
    Ok(statements.join("\n\n"))
}

pub fn validate_type(
    raw: &str,
    words: &[String],
    params: Option<&[&str]>,
    length: Option<u32>,
) -> Result<(), String> {
    let (base, _) = split_type(raw);
    let base = base.trim();
    // Dots are only valid as separators between two identifiers, not as empty parts.
    let mut bracket = false;
    let mut parts = Vec::new();
    let mut start = 0;
    let mut chars = base.char_indices().peekable();
    while let Some((index, c)) = chars.next() {
        match c {
            '[' if !bracket => bracket = true,
            ']' if bracket => {
                if chars.peek().is_some_and(|(_, next)| *next == ']') {
                    chars.next();
                } else {
                    bracket = false;
                }
            }
            '.' if !bracket => {
                parts.push(base[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(base[start..].trim());
    if parts.len() > 2 || parts.iter().any(|part| part.is_empty()) {
        return Err("Invalid qualified SQL Server type name.".into());
    }
    let canonical = words
        .iter()
        .map(|word| word.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    let multiword_builtin = matches!(
        canonical.as_str(),
        "double precision"
            | "character varying"
            | "char varying"
            | "national character"
            | "national char"
            | "national character varying"
            | "national char varying"
    );
    if parts.len() == 1 && words.len() > 1 && !multiword_builtin {
        return Err("Invalid SQL Server type name; quote user-defined identifiers.".into());
    }
    if parts.len() == 2 && words.len() != 2 {
        return Err("Invalid qualified SQL Server type name.".into());
    }
    let effective = match (params, length) {
        (Some(params), _) => Some(params.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>()),
        (None, Some(n)) => Some(vec![n.to_string()]),
        _ => None,
    };
    let Some(params) = effective else {
        return Ok(());
    };
    if parts.len() != 1 {
        return Err("Parameters on a qualified user-defined type are unsupported.".into());
    }
    let one_number = || params.len() == 1 && params[0].parse::<u32>().is_ok();
    let valid = match canonical.as_str() {
        "varchar" | "varbinary" | "nvarchar" => {
            params.len() == 1
                && (params[0].eq_ignore_ascii_case("max")
                    || params[0].parse::<u32>().is_ok_and(|n| {
                        n >= 1 && n <= if canonical == "nvarchar" { 4000 } else { 8000 }
                    }))
        }
        "char" | "binary" | "nchar" | "character" | "national char" | "national character" => {
            one_number()
                && params[0].parse::<u32>().is_ok_and(|n| {
                    n >= 1
                        && n <= if canonical.starts_with('n') {
                            4000
                        } else {
                            8000
                        }
                })
        }
        "character varying"
        | "char varying"
        | "national character varying"
        | "national char varying" => {
            params.len() == 1
                && (params[0].eq_ignore_ascii_case("max")
                    || params[0].parse::<u32>().is_ok_and(|n| {
                        n >= 1
                            && n <= if canonical.starts_with('n') {
                                4000
                            } else {
                                8000
                            }
                    }))
        }
        "decimal" | "numeric" => {
            let precision = params.first().and_then(|n| n.parse::<u32>().ok());
            let scale = if params.len() == 1 {
                Some(0)
            } else {
                params.get(1).and_then(|n| n.parse::<u32>().ok())
            };
            params.len() <= 2
                && precision.is_some_and(|p| (1..=38).contains(&p) && scale.is_some_and(|s| s <= p))
        }
        "time" | "datetime2" | "datetimeoffset" => {
            one_number() && params[0].parse::<u32>().is_ok_and(|n| n <= 7)
        }
        "float" => {
            one_number()
                && params[0]
                    .parse::<u32>()
                    .is_ok_and(|n| (1..=53).contains(&n))
        }
        _ => false,
    };
    if !valid {
        return Err(format!(
            "Invalid or unsupported SQL Server parameters for type '{base}'."
        ));
    }
    Ok(())
}

pub fn split_type(declaration: &str) -> (&str, &str) {
    let mut bracket = false;
    let mut chars = declaration.char_indices().peekable();
    while let Some((index, c)) = chars.next() {
        match c {
            '[' if !bracket => bracket = true,
            ']' if bracket => {
                if chars.peek().is_some_and(|(_, next)| *next == ']') {
                    chars.next();
                } else {
                    bracket = false;
                }
            }
            '(' if !bracket => return (&declaration[..index], &declaration[index + 1..]),
            _ => {}
        }
    }
    (declaration, "")
}

pub fn validate_key_type(column: &Column) -> Result<(), String> {
    let declaration = type_declaration(column, Dbms::SqlServer)?;
    let (base, params) = split_type(&declaration);
    let base = base
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    let params = params.trim_end_matches(')').trim();
    if matches!(
        base.as_str(),
        "text" | "ntext" | "image" | "xml" | "geography" | "geometry"
    ) || params.eq_ignore_ascii_case("max")
    {
        return Err(format!(
            "SQL Server type '{declaration}' cannot be used as a key."
        ));
    }
    Ok(())
}

pub fn compatible_types(source: &Column, target: &Column) -> Result<bool, String> {
    let source = type_declaration(source, Dbms::SqlServer)?;
    let target = type_declaration(target, Dbms::SqlServer)?;
    fn normalize(declaration: &str) -> (String, String) {
        let (base, params) = split_type(declaration);
        let base = base
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let params = params
            .trim_end_matches(')')
            .split_whitespace()
            .collect::<String>()
            .to_lowercase();
        (base, params)
    }
    let (a, ap) = normalize(&source);
    let (b, bp) = normalize(&target);
    if a != b {
        return Ok(false);
    }
    if matches!(
        a.as_str(),
        "char"
            | "varchar"
            | "nchar"
            | "nvarchar"
            | "binary"
            | "varbinary"
            | "character"
            | "character varying"
            | "char varying"
            | "national char"
            | "national character"
            | "national char varying"
            | "national character varying"
    ) {
        return Ok(true);
    }
    fn canonical_params(base: &str, params: &str) -> String {
        match (base, params) {
            ("decimal" | "numeric", "") => "18,0".into(),
            ("decimal" | "numeric", p) if !p.contains(',') => format!("{p},0"),
            ("time" | "datetime2" | "datetimeoffset", "") => "7".into(),
            ("float", "") => "53".into(),
            _ => params.to_owned(),
        }
    }
    Ok(canonical_params(&a, &ap) == canonical_params(&b, &bp))
}
