use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct UserFunction {
    pub schema: String,
    pub name: String,
    pub kind: String,
    pub sql: Option<String>,
    pub ansi: bool,
    pub quoted: bool,
    pub unsupported: Vec<String>,
}

impl UserFunction {
    pub fn qualified_name(&self) -> String {
        format!("{}.{}", self.schema, self.name)
    }

    pub fn kind_label(&self) -> &'static str {
        match self.kind.as_str() {
            "FN" => "scalar function",
            "IF" => "inline table-valued function",
            "TF" => "multi-statement table-valued function",
            "FS" => "CLR scalar function",
            "FT" => "CLR table-valued function",
            "AF" => "CLR aggregate function",
            "PG_FUNCTION" => "function",
            "PG_AGGREGATE" => "aggregate function",
            "PG_WINDOW" => "window function",
            _ => "function",
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcedureDefinition {
    pub schema: String,
    pub name: String,
    pub sql: Option<String>,
    pub ansi: bool,
    pub quoted: bool,
    pub startup: bool,
    pub unsupported: Vec<String>,
}

impl ProcedureDefinition {
    pub fn qualified_name(&self) -> String {
        format!("{}.{}", self.schema, self.name)
    }
}
