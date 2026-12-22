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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mysql: Option<MySqlRoutine>,
}

impl UserFunction {
    pub fn qualified_name(&self) -> String {
        if self.schema.is_empty() {
            self.name.clone()
        } else {
            format!("{}.{}", self.schema, self.name)
        }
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
            "DUCKDB_MACRO" => "scalar macro",
            "DUCKDB_TABLE_MACRO" => "table macro",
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mysql: Option<MySqlRoutine>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct MySqlRoutine {
    pub sql_mode: String,
    pub character_set_client: String,
    pub collation_connection: String,
    pub database_collation: String,
}

impl ProcedureDefinition {
    pub fn qualified_name(&self) -> String {
        if self.schema.is_empty() {
            self.name.clone()
        } else {
            format!("{}.{}", self.schema, self.name)
        }
    }
}
