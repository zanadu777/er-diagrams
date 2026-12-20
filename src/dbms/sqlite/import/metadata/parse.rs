//! Reads the parts of SQLite's stored `CREATE TABLE` text that the pragmas do not expose:
//! constraint names, CHECK and generated-column expressions, collations, AUTOINCREMENT and
//! foreign-key deferrability. Expressions are kept exactly as written.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Word,
    Quoted,
    Text,
    Open,
    Close,
    Comma,
    Other,
}

#[derive(Clone, Copy, Debug)]
struct Token<'a> {
    kind: Kind,
    text: &'a str,
    start: usize,
    end: usize,
}

fn tokens(sql: &str) -> Option<Vec<Token<'_>>> {
    let bytes = sql.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        let c = bytes[i];
        let kind = match c {
            b' ' | b'\t' | b'\r' | b'\n' | b'\x0c' => {
                i += 1;
                continue;
            }
            b'-' if bytes.get(i + 1) == Some(&b'-') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = sql[i + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |end| i + 2 + end + 2);
                continue;
            }
            b'\'' | b'"' | b'`' => {
                i += 1;
                loop {
                    if i >= bytes.len() {
                        return None;
                    }
                    if bytes[i] == c {
                        if bytes.get(i + 1) == Some(&c) {
                            i += 2;
                            continue;
                        }
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                if c == b'\'' { Kind::Text } else { Kind::Quoted }
            }
            b'[' => {
                i = sql[i..].find(']').map(|end| i + end + 1)?;
                Kind::Quoted
            }
            b'(' => {
                i += 1;
                Kind::Open
            }
            b')' => {
                i += 1;
                Kind::Close
            }
            b',' => {
                i += 1;
                Kind::Comma
            }
            _ if c == b'_' || c.is_ascii_alphanumeric() || c >= 0x80 || c == b'$' => {
                while i < bytes.len()
                    && (bytes[i] == b'_'
                        || bytes[i] == b'$'
                        || bytes[i].is_ascii_alphanumeric()
                        || bytes[i] >= 0x80)
                {
                    i += 1;
                }
                Kind::Word
            }
            _ => {
                i += sql[i..].chars().next().map_or(1, char::len_utf8);
                Kind::Other
            }
        };
        tokens.push(Token {
            kind,
            text: &sql[start..i],
            start,
            end: i,
        });
    }
    Some(tokens)
}

/// Identifier text without its delimiters.
pub fn unquote(text: &str) -> String {
    let inner = |quote: char| {
        text[1..text.len() - 1].replace(&format!("{quote}{quote}"), &quote.to_string())
    };
    match text.chars().next() {
        Some('"') if text.len() >= 2 => inner('"'),
        Some('`') if text.len() >= 2 => inner('`'),
        Some('\'') if text.len() >= 2 => inner('\''),
        Some('[') if text.len() >= 2 => text[1..text.len() - 1].to_owned(),
        _ => text.to_owned(),
    }
}

impl Token<'_> {
    fn is(&self, word: &str) -> bool {
        self.kind == Kind::Word && self.text.eq_ignore_ascii_case(word)
    }

    fn name(&self) -> Option<String> {
        matches!(self.kind, Kind::Word | Kind::Quoted | Kind::Text).then(|| unquote(self.text))
    }
}

/// Index just past the parenthesis matching the `(` at `open`.
fn close(tokens: &[Token<'_>], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        match token.kind {
            Kind::Open => depth += 1,
            Kind::Close => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// Splits `tokens[from..to]` at top-level commas.
fn split(tokens: &[Token<'_>], from: usize, to: usize) -> Vec<(usize, usize)> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = from;
    for index in from..to {
        match tokens[index].kind {
            Kind::Open => depth += 1,
            Kind::Close => depth = depth.saturating_sub(1),
            Kind::Comma if depth == 0 => {
                parts.push((start, index));
                start = index + 1;
            }
            _ => {}
        }
    }
    if start < to {
        parts.push((start, to));
    }
    parts
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reference {
    pub name: Option<String>,
    /// Referencing columns of the declaring table.
    pub columns: Vec<String>,
    pub table: String,
    pub targets: Vec<String>,
    pub deferrable: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParsedColumn {
    pub name: String,
    pub collation: Option<String>,
    pub generated: Option<String>,
    pub autoincrement: bool,
    pub primary_name: Option<String>,
    pub unique_names: Vec<Option<String>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParsedTable {
    pub columns: Vec<ParsedColumn>,
    pub primary_name: Option<String>,
    pub uniques: Vec<(Option<String>, Vec<String>)>,
    /// Column and table CHECK constraints in declaration order.
    pub checks: Vec<(Option<String>, String)>,
    pub references: Vec<Reference>,
    /// `ON CONFLICT` clauses, which the shared metadata cannot represent.
    pub conflict_clauses: bool,
}

const COLUMN_CONSTRAINTS: &[&str] = &[
    "CONSTRAINT",
    "PRIMARY",
    "NOT",
    "NULL",
    "UNIQUE",
    "CHECK",
    "DEFAULT",
    "COLLATE",
    "REFERENCES",
    "GENERATED",
    "AS",
];

struct Cursor<'s, 'a> {
    tokens: &'s [Token<'a>],
    sql: &'a str,
    at: usize,
    end: usize,
}

impl<'a> Cursor<'_, 'a> {
    fn peek(&self) -> Option<&Token<'a>> {
        (self.at < self.end).then(|| &self.tokens[self.at])
    }

    fn next(&mut self) -> Option<Token<'a>> {
        let token = *self.peek()?;
        self.at += 1;
        Some(token)
    }

    fn eat(&mut self, word: &str) -> bool {
        if self.peek().is_some_and(|token| token.is(word)) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    /// Text inside the parenthesised group at the cursor, consuming it.
    fn group(&mut self) -> Option<String> {
        if self.peek()?.kind != Kind::Open {
            return None;
        }
        let end = close(self.tokens, self.at)?;
        if end > self.end {
            return None;
        }
        let text = if end - self.at > 2 {
            self.sql[self.tokens[self.at + 1].start..self.tokens[end - 2].end].to_owned()
        } else {
            String::new()
        };
        self.at = end;
        Some(text)
    }

    /// Leading names of an indexed-column list, consuming it.
    fn names(&mut self) -> Option<Vec<String>> {
        if self.peek()?.kind != Kind::Open {
            return None;
        }
        let end = close(self.tokens, self.at)?;
        let names = split(self.tokens, self.at + 1, end - 1)
            .into_iter()
            .map(|(start, _)| self.tokens[start].name())
            .collect::<Option<Vec<_>>>()?;
        self.at = end;
        Some(names)
    }

    fn skip_conflict(&mut self, table: &mut ParsedTable) {
        if self.peek().is_some_and(|token| token.is("ON"))
            && self
                .tokens
                .get(self.at + 1)
                .is_some_and(|token| token.is("CONFLICT"))
        {
            table.conflict_clauses = true;
            self.at += 3;
        }
    }

    /// `REFERENCES table [(columns)]` followed by its actions and deferrability.
    fn reference(&mut self, name: Option<String>) -> Option<Reference> {
        let table = self.next()?.name()?;
        let targets = if self.peek().is_some_and(|token| token.kind == Kind::Open) {
            self.names()?
        } else {
            Vec::new()
        };
        let mut deferrable = Vec::new();
        loop {
            if self.eat("ON") {
                self.next()?;
                let _ = self.eat("SET") || self.eat("NO");
                self.next()?;
            } else if self.eat("MATCH") {
                self.next()?;
            } else if self.peek().is_some_and(|token| token.is("NOT"))
                && self
                    .tokens
                    .get(self.at + 1)
                    .is_some_and(|token| token.is("DEFERRABLE"))
                && self.at + 1 < self.end
            {
                self.at += 2;
                deferrable = vec!["NOT DEFERRABLE".to_owned()];
            } else if self.eat("DEFERRABLE") {
                deferrable = vec!["DEFERRABLE".to_owned()];
            } else if self.eat("INITIALLY") {
                let mode = self.next()?.text.to_ascii_uppercase();
                deferrable.push(format!("INITIALLY {mode}"));
            } else {
                break;
            }
        }
        Some(Reference {
            name,
            columns: Vec::new(),
            table,
            targets,
            deferrable: deferrable.join(" "),
        })
    }
}

fn column(cursor: &mut Cursor<'_, '_>, table: &mut ParsedTable) -> Option<ParsedColumn> {
    let mut column = ParsedColumn {
        name: cursor.next()?.name()?,
        ..Default::default()
    };
    while cursor
        .peek()
        .is_some_and(|token| !COLUMN_CONSTRAINTS.iter().any(|word| token.is(word)))
    {
        if cursor.peek()?.kind == Kind::Open {
            cursor.group()?;
        } else {
            cursor.next()?;
        }
    }
    let mut name = None;
    while let Some(token) = cursor.next() {
        if token.is("CONSTRAINT") {
            name = Some(cursor.next()?.name()?);
            continue;
        }
        if token.is("PRIMARY") {
            cursor.eat("KEY");
            let _ = cursor.eat("ASC") || cursor.eat("DESC");
            cursor.skip_conflict(table);
            column.autoincrement = cursor.eat("AUTOINCREMENT");
            column.primary_name = name.take();
            table.primary_name = column.primary_name.clone();
        } else if token.is("NOT") || token.is("NULL") {
            cursor.eat("NULL");
            cursor.skip_conflict(table);
        } else if token.is("UNIQUE") {
            cursor.skip_conflict(table);
            column.unique_names.push(name.take());
        } else if token.is("CHECK") {
            table.checks.push((name.take(), cursor.group()?));
        } else if token.is("DEFAULT") {
            if cursor.peek()?.kind == Kind::Open {
                cursor.group()?;
            } else {
                if matches!(cursor.peek()?.text, "-" | "+") {
                    cursor.next()?;
                }
                cursor.next()?;
            }
        } else if token.is("COLLATE") {
            column.collation = Some(cursor.next()?.text.to_owned());
        } else if token.is("REFERENCES") {
            let reference = cursor.reference(name.take())?;
            table.references.push(Reference {
                columns: vec![column.name.clone()],
                ..reference
            });
        } else if token.is("GENERATED") || token.is("AS") {
            if token.is("GENERATED") {
                cursor.eat("ALWAYS");
                if !cursor.eat("AS") {
                    return None;
                }
            }
            column.generated = Some(cursor.group()?);
            let _ = cursor.eat("STORED") || cursor.eat("VIRTUAL");
        } else {
            return None;
        }
        name = None;
    }
    Some(column)
}

fn constraint(cursor: &mut Cursor<'_, '_>, table: &mut ParsedTable) -> Option<()> {
    let name = if cursor.eat("CONSTRAINT") {
        Some(cursor.next()?.name()?)
    } else {
        None
    };
    let token = cursor.next()?;
    if token.is("PRIMARY") {
        cursor.eat("KEY");
        cursor.names()?;
        table.primary_name = name;
        cursor.skip_conflict(table);
    } else if token.is("UNIQUE") {
        let columns = cursor.names()?;
        table.uniques.push((name, columns));
        cursor.skip_conflict(table);
    } else if token.is("CHECK") {
        let expression = cursor.group()?;
        table.checks.push((name, expression));
    } else if token.is("FOREIGN") {
        cursor.eat("KEY");
        let columns = cursor.names()?;
        if !cursor.eat("REFERENCES") {
            return None;
        }
        let reference = cursor.reference(name)?;
        table.references.push(Reference {
            columns,
            ..reference
        });
    } else {
        return None;
    }
    (cursor.at == cursor.end).then_some(())
}

/// Parses SQLite's stored `CREATE TABLE` text. Returns `None` for anything unexpected.
pub fn create_table(sql: &str) -> Option<ParsedTable> {
    let tokens = tokens(sql)?;
    let open = tokens.iter().position(|token| token.kind == Kind::Open)?;
    if !tokens.first()?.is("CREATE") || !tokens[..open].iter().any(|token| token.is("TABLE")) {
        return None;
    }
    let end = close(&tokens, open)?;
    let mut table = ParsedTable::default();
    for (start, stop) in split(&tokens, open + 1, end - 1) {
        let first = tokens[start];
        let mut cursor = Cursor {
            tokens: &tokens,
            sql,
            at: start,
            end: stop,
        };
        if ["CONSTRAINT", "PRIMARY", "UNIQUE", "CHECK", "FOREIGN"]
            .iter()
            .any(|word| first.is(word))
        {
            constraint(&mut cursor, &mut table)?;
        } else {
            let parsed = column(&mut cursor, &mut table)?;
            table.columns.push(parsed);
        }
    }
    Some(table)
}

/// Text after the top-level `WHERE` of a `CREATE INDEX` statement.
pub fn index_filter(sql: &str) -> Option<String> {
    let tokens = tokens(sql)?;
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate() {
        match token.kind {
            Kind::Open => depth += 1,
            Kind::Close => depth = depth.saturating_sub(1),
            _ if depth == 0 && token.is("WHERE") => {
                let last = tokens.last()?;
                let rest = tokens.get(index + 1)?;
                return Some(
                    sql[rest.start..last.end]
                        .trim_end_matches(';')
                        .trim_end()
                        .to_owned(),
                );
            }
            _ => {}
        }
    }
    None
}

/// Whether a default value is a literal that `DEFAULT` accepts without parentheses.
pub fn literal_default(value: &str) -> bool {
    let value = value.trim();
    let number = value.strip_prefix(['-', '+']).unwrap_or(value);
    if number.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        let hex = number
            .strip_prefix("0x")
            .or_else(|| number.strip_prefix("0X"));
        return hex.map_or(number.parse::<f64>().is_ok(), |digits| {
            !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_hexdigit())
        });
    }
    let Some(tokens) = tokens(value) else {
        return false;
    };
    match tokens.as_slice() {
        [token] => {
            token.kind == Kind::Text
                || [
                    "NULL",
                    "TRUE",
                    "FALSE",
                    "CURRENT_TIME",
                    "CURRENT_DATE",
                    "CURRENT_TIMESTAMP",
                ]
                .iter()
                .any(|word| token.is(word))
        }
        [prefix, text] => (prefix.is("X")) && text.kind == Kind::Text && prefix.end == text.start,
        _ => false,
    }
}
