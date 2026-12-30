use crate::dbms::NativeTypeChoice;

pub(super) const CHOICES: &[NativeTypeChoice] = &[
    ("char", "TEXT"), ("varchar", "TEXT"), ("nchar", "TEXT"), ("nvarchar", "TEXT"),
    ("text", "TEXT"), ("ntext", "TEXT"),
    ("tinyint", "INTEGER"), ("smallint", "INTEGER"), ("int", "INTEGER"), ("bigint", "INTEGER"),
    ("decimal", "DECIMAL"), ("numeric", "DECIMAL"), ("money", "DECIMAL"), ("smallmoney", "DECIMAL"),
    ("real", "REAL"), ("float", "REAL"), ("bit", "BOOLEAN"),
    ("date", "DATE"), ("time", "TIME"), ("datetime", "DATETIME"), ("datetime2", "DATETIME"),
    ("smalldatetime", "DATETIME"), ("datetimeoffset", "DATETIME"),
    ("binary", "BINARY"), ("varbinary", "BINARY"), ("image", "BINARY"),
    ("uniqueidentifier", "UUID"), ("rowversion", "ROWVERSION"),
    ("xml", ""), ("geography", ""), ("geometry", ""), ("sql_variant", ""),
];

pub(super) fn length_base(data_type: &str) -> Option<&str> {
    let (base, parameters) = super::dialect::split_type(data_type);
    if !parameters.is_empty() {
        return None;
    }
    let base = base.trim();
    let canonical = base.trim_start_matches('[').trim_end_matches(']').trim().to_ascii_lowercase();
    matches!(canonical.as_str(), "varchar" | "nvarchar" | "char" | "nchar" | "varbinary" | "binary")
        .then_some(base)
}

pub(super) fn length_parts(data_type: &str, separate_length: Option<u32>) -> Option<(String, String)> {
    let (base, parameters) = super::dialect::split_type(data_type);
    let has_parameters = base.len() != data_type.len();
    let base = length_base(base)?;
    let length = if has_parameters {
        let length = parameters.trim().strip_suffix(')')?.trim();
        if length.chars().any(|character| matches!(character, '(' | ')' | ',')) {
            return None;
        }
        length.to_owned()
    } else {
        separate_length.map_or_else(String::new, |length| length.to_string())
    };
    Some((base.to_owned(), length))
}
