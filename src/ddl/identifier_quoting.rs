use crate::dbms::{Dialect, IdentifierCaseFold};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum IdentifierQuoting {
    #[default]
    WhenNeeded,
    Always,
}

impl IdentifierQuoting {
    pub fn quote(self, name: &str, dialect: &dyn Dialect) -> String {
        if self == Self::WhenNeeded && can_be_unquoted(name, dialect) {
            return name.into();
        }
        dialect.quote_identifier(name)
    }

    // Only use on identifier/type fragments, never on stored SQL expressions or scripts.
    pub fn format_type(self, sql: &str, dialect: &dyn Dialect) -> Result<String, String> {
        let bytes = sql.as_bytes();
        let qualified = dialect.qualified_type_names() && sql.contains('.');
        let mut output = String::with_capacity(sql.len());
        let mut cursor = 0;
        while cursor < bytes.len() {
            let start = cursor;
            if bytes[cursor..].starts_with(b"--") {
                cursor += 2;
                while cursor < bytes.len() && bytes[cursor] != b'\n' {
                    cursor += 1;
                }
            } else if bytes[cursor..].starts_with(b"/*") {
                cursor += 2;
                let mut depth = 1;
                while cursor < bytes.len() && depth > 0 {
                    if bytes[cursor..].starts_with(b"/*") {
                        depth += 1;
                        cursor += 2;
                    } else if bytes[cursor..].starts_with(b"*/") {
                        depth -= 1;
                        cursor += 2;
                    } else {
                        cursor += 1;
                    }
                }
                if depth != 0 {
                    return Err("Unterminated SQL comment.".into());
                }
            } else if matches!(bytes[cursor], b'\'' | b'"' | b'`' | b'[') {
                let opening = bytes[cursor];
                let closing = if opening == b'[' { b']' } else { opening };
                cursor += 1;
                loop {
                    if cursor >= bytes.len() {
                        return Err("Unterminated quoted SQL token.".into());
                    }
                    if bytes[cursor] == closing {
                        cursor += 1;
                        if cursor < bytes.len() && bytes[cursor] == closing {
                            cursor += 1;
                        } else {
                            break;
                        }
                    } else {
                        cursor += 1;
                    }
                }
                let identifier = dialect.identifier_quotes().contains(&opening);
                if identifier {
                    let name = sql[start + 1..cursor - 1].replace(
                        &format!("{}{}", closing as char, closing as char),
                        &(closing as char).to_string(),
                    );
                    if can_be_unquoted(&name, dialect) {
                        output.push_str(&self.quote(&name, dialect));
                        continue;
                    }
                }
            } else if qualified
                && sql[cursor..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphabetic() || c == '_')
            {
                while let Some(c) = sql[cursor..].chars().next() {
                    if !c.is_alphanumeric() && !matches!(c, '_' | '$' | '#') {
                        break;
                    }
                    cursor += c.len_utf8();
                }
                output.push_str(&self.quote(&sql[start..cursor], dialect));
                continue;
            } else {
                cursor += sql[cursor..].chars().next().expect("within SQL").len_utf8();
            }
            output.push_str(&sql[start..cursor]);
        }
        Ok(output)
    }
}

pub fn can_be_unquoted(name: &str, dialect: &dyn Dialect) -> bool {
    let mut chars = name.chars();
    let has_noncanonical_case = match dialect.unquoted_identifier_case_fold() {
        Some(IdentifierCaseFold::Lower) => name.bytes().any(|byte| byte.is_ascii_uppercase()),
        Some(IdentifierCaseFold::Upper) => name.bytes().any(|byte| byte.is_ascii_lowercase()),
        None => false,
    };
    if !chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        || has_noncanonical_case
        || !chars.all(|c| dialect.unquoted_identifier_char(c))
    {
        return false;
    }
    !reserved(name, dialect)
}

pub fn reserved(name: &str, dialect: &dyn Dialect) -> bool {
    dialect
        .reserved_words()
        .split_ascii_whitespace()
        .any(|keyword| keyword.eq_ignore_ascii_case(name))
}
