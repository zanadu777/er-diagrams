use super::Dialect;
use crate::diagram::Column;
use crate::physical_generation::LogicalKind;

pub(super) fn validate_single_precision<D: Dialect + ?Sized>(dialect: &D, declaration: &str) -> Result<(), String> {
    if let Some((base, parameters)) = crate::physical_generation::split_single_precision(declaration)
        && let Some((range, _)) = dialect.mapped_precision(&base.to_ascii_uppercase())
        && !parameters.parse::<u8>().is_ok_and(|value| range.contains(&value))
    {
        return Err(format!("Precision for '{base}' must be between {} and {}.", range.start(), range.end()));
    }
    Ok(())
}

pub(super) fn mapped_type<D: Dialect + ?Sized>(
    dialect: &D, kind: LogicalKind, native: &str,
    decimal: Option<(u8, u8)>, length: Option<u32>,
) -> Result<String, String> {
    let native = native.trim();
    let mut column = Column {
        id: 0, name: String::new(), data_type: native.to_owned(), length: None,
        primary_key: false, nullable: true,
    };
    let validate = |column: &Column| {
        if column.data_type.is_empty() || column.data_type.contains('\0') {
            return Err("Type is empty or contains NUL.".into());
        }
        dialect.type_declaration(column)
    };
    let base = native.split_once('(').map_or(native, |(base, _)| base).trim();
    let upper = base.to_ascii_uppercase();
    if native.contains('(') {
        validate(&column)
            .map_err(|error| format!("'{native}' is not a valid {} type: {error}", dialect.label()))?;
        dialect.validate_mapped_type(native, &upper)?;
    }
    let declaration = if let Some(length) = length {
        let Some(max_length) = dialect.mapped_length_limit(kind, &upper) else {
            return Err(format!("'{native}' cannot preserve a logical length in {}.", dialect.label()));
        };
        if length == 0 || length > max_length {
            return Err(format!("Length {length} is not valid for '{native}' in {}.", dialect.label()));
        }
        format!("{base}({length})")
    } else if let Some((precision, scale)) = decimal {
        if !dialect.supports_mapped_decimal(&upper) {
            return Err(format!("'{native}' cannot preserve decimal precision and scale in {}.", dialect.label()));
        }
        if precision == 0 || precision > 38 || scale > precision {
            return Err("Invalid logical decimal precision or scale.".into());
        }
        format!("{base}({precision},{scale})")
    } else {
        native.to_owned()
    };
    column.data_type.clone_from(&declaration);
    validate(&column)
        .map_err(|error| format!("'{declaration}' is not a valid {} type: {error}", dialect.label()))?;
    dialect.validate_mapped_type(&declaration, &upper)?;
    Ok(declaration)
}
