use super::csv::{InferredColumn, InferredTable};
use super::json::JsonColumn;
use std::collections::HashSet;

#[derive(Clone)]
pub struct ImportPlan {
    pub tables: Vec<InferredTable>,
    pub links: Vec<InferredLink>,
}

#[derive(Clone, PartialEq)]
pub struct InferredLink {
    pub child: usize,
    pub foreign_key: usize,
    pub parent: usize,
    pub primary_key: usize,
    pub foreign_key_group: Option<InferredForeignKeyPart>,
}

#[derive(Clone, PartialEq)]
pub struct InferredForeignKeyPart {
    pub group: String,
    pub ordinal: usize,
    pub count: usize,
}

#[derive(Default)]
pub(super) struct TableNames {
    identities: HashSet<(Option<String>, String)>,
}

impl TableNames {
    pub fn insert(&mut self, table: &InferredTable, case_sensitive: bool) -> bool {
        self.identities.insert(table.identity_key(case_sensitive))
    }
}

impl InferredTable {
    pub fn select_all_json(&mut self, expand: bool) {
        for column in &mut self.columns {
            column.json.expand = expand && column.json.can_expand();
            if column.json.expand {
                column.primary_key = false;
            }
        }
    }

    pub fn plan(&self) -> Result<ImportPlan, String> {
        self.validate_expansions()?;
        let expanded: Vec<_> = self.columns.iter().filter(|c| c.json.expand).collect();
        let mut root = self.clone();
        root.columns.retain(|c| !c.json.expand);
        if !expanded.is_empty() {
            ensure_key(&mut root.columns);
        }
        let mut plan = ImportPlan {
            tables: vec![root],
            links: Vec::new(),
        };
        for column in expanded {
            plan.add_child(
                0,
                column.json.table.as_deref().expect("validated JSON table"),
            );
        }
        let mut names = TableNames::default();
        for table in &plan.tables {
            table
                .validate()
                .map_err(|error| format!("{}: {error}", table.name))?;
            if !names.insert(table, false) {
                return Err(format!(
                    "Generated table name '{}' is duplicated.",
                    table.name
                ));
            }
        }
        Ok(plan)
    }

    pub fn validate_expansions(&self) -> Result<(), String> {
        self.validate()?;
        let expanded = self.columns.iter().filter(|c| c.json.expand);
        for column in expanded {
            if !column.json.can_expand() {
                return Err(format!(
                    "Cannot expand '{}': {}",
                    column.name,
                    column
                        .json
                        .error()
                        .unwrap_or("No JSON objects or arrays were found.")
                ));
            }
            if column.primary_key {
                return Err(format!(
                    "Expanded column '{}' cannot be a primary key.",
                    column.name
                ));
            }
            column
                .json
                .table
                .as_deref()
                .ok_or_else(|| format!("No inferred table for '{}'.", column.name))?
                .validate_expansions()?;
        }
        Ok(())
    }
}

pub fn unique_column_name(columns: &[InferredColumn], base: &str) -> String {
    let mut name = base.to_owned();
    let mut suffix = 2;
    while columns
        .iter()
        .any(|c| c.name.trim().eq_ignore_ascii_case(name.trim()))
    {
        name = format!("{base}_{suffix}");
        suffix += 1;
    }
    name
}

pub fn ensure_key(columns: &mut Vec<InferredColumn>) {
    if !columns.iter().any(|c| c.primary_key) {
        columns.insert(
            0,
            InferredColumn {
                name: unique_column_name(columns, "_row_id"),
                data_type: "INTEGER".into(),
                length: None,
                nullable: false,
                primary_key: true,
                json: JsonColumn::default(),
            },
        );
    }
}

impl ImportPlan {
    pub fn add_child(&mut self, parent: usize, table: &InferredTable) {
        let parent_table = &self.tables[parent];
        let prefix = parent_table
            .json_table_prefix
            .as_deref()
            .unwrap_or(&parent_table.name)
            .trim();
        let base = if prefix.is_empty() {
            table.name.trim().to_owned()
        } else {
            format!("{prefix}_{}", table.name.trim())
        };
        let mut name = base.clone();
        let mut suffix = 2;
        while self
            .tables
            .iter()
            .any(|t| t.name.eq_ignore_ascii_case(&name))
        {
            name = format!("{base}_{suffix}");
            suffix += 1;
        }

        let mut columns: Vec<_> = table
            .columns
            .iter()
            .filter(|c| !c.json.expand)
            .cloned()
            .collect();
        if table.columns.iter().any(|c| c.json.expand) {
            ensure_key(&mut columns);
        }
        let child = self.tables.len();
        for (primary_key, key) in parent_table
            .columns
            .iter()
            .enumerate()
            .filter(|(_, c)| c.primary_key)
        {
            let foreign_key = columns.len();
            columns.push(InferredColumn {
                name: unique_column_name(
                    &columns,
                    &format!("{}_{}", parent_table.name.trim(), key.name.trim()),
                ),
                data_type: key.data_type.clone(),
                length: key.length,
                nullable: false,
                primary_key: false,
                json: JsonColumn::default(),
            });
            self.links.push(InferredLink {
                child,
                foreign_key,
                parent,
                primary_key,
                foreign_key_group: None,
            });
        }
        self.tables.push(InferredTable {
            layout: table.layout,
            name,
            schema_name: None,
            json_table_prefix: table.json_table_prefix.clone(),
            columns,
            rows: table.rows,
        });
        for column in table.columns.iter().filter(|c| c.json.expand) {
            self.add_child(
                child,
                column.json.table.as_deref().expect("validated JSON table"),
            );
        }
    }
}
