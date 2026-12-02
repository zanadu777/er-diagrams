use super::csv::{InferredColumn, InferredTable};
use super::json::JsonColumn;
use std::collections::HashSet;

#[derive(Clone)]
pub(crate) struct ImportPlan {
    pub(crate) tables: Vec<InferredTable>,
    pub(crate) links: Vec<InferredLink>,
}

#[derive(Clone)]
pub(crate) struct InferredLink {
    pub(crate) child: usize,
    pub(crate) foreign_key: usize,
    pub(crate) parent: usize,
    pub(crate) primary_key: usize,
}

impl InferredTable {
    pub(crate) fn select_all_json(&mut self, expand: bool) {
        for column in &mut self.columns {
            column.json.expand = expand && column.json.can_expand();
            if column.json.expand {
                column.primary_key = false;
            }
        }
    }

    pub(crate) fn plan(&self) -> Result<ImportPlan, String> {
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
        let mut names = HashSet::new();
        for table in &plan.tables {
            table
                .validate()
                .map_err(|error| format!("{}: {error}", table.name))?;
            if !names.insert(table.name.trim().to_lowercase()) {
                return Err(format!(
                    "Generated table name '{}' is duplicated.",
                    table.name
                ));
            }
        }
        Ok(plan)
    }

    fn validate_expansions(&self) -> Result<(), String> {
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

fn unique_column_name(columns: &[InferredColumn], base: &str) -> String {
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

pub(super) fn ensure_key(columns: &mut Vec<InferredColumn>) {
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
    fn add_child(&mut self, parent: usize, table: &InferredTable) {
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
            });
        }
        self.tables.push(InferredTable {
            layout: table.layout,
            name,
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn infer(headers: &[&str], rows: &[Vec<String>]) -> InferredTable {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("movies.csv");
        let mut writer = csv::Writer::from_path(&path).unwrap();
        writer.write_record(headers).unwrap();
        for row in rows {
            writer.write_record(row).unwrap();
        }
        writer.flush().unwrap();
        super::super::csv::infer_file(&path).unwrap()
    }

    fn column<'a>(table: &'a InferredTable, name: &str) -> &'a InferredColumn {
        table.columns.iter().find(|c| c.name == name).unwrap()
    }

    #[test]
    fn json_lengths_and_text_key_lengths_follow_the_reviewed_schema() {
        let mut table = infer(
            &["id", "details"],
            &[
                vec![
                    "first".into(),
                    json!({"name": "é界", "tags": ["short"]}).to_string(),
                ],
                vec![
                    "longest".into(),
                    json!({"name": "a longer name", "tags": ["é界界界界界"]}).to_string(),
                ],
            ],
        );
        table.select_all_json(true);
        let plan = table.plan().unwrap();
        assert_eq!(column(&plan.tables[1], "name").length, Some(13));
        assert_eq!(column(&plan.tables[2], "value").length, Some(6));
        assert_eq!(
            plan.tables[1].columns[plan.links[0].foreign_key].length,
            Some(7)
        );
        let child = table.columns[1].json.table.as_deref_mut().unwrap();
        child
            .columns
            .iter_mut()
            .find(|c| c.name == "name")
            .unwrap()
            .length = Some(100);
        assert_eq!(
            column(&table.plan().unwrap().tables[1], "name").length,
            Some(100)
        );
    }

    #[test]
    fn json_table_prefix_can_be_custom_blank_or_follow_table_name() {
        let mut table = infer(
            &["id", "details"],
            &[vec!["1".into(), json!({"tags": ["a"]}).to_string()]],
        );
        table.select_all_json(true);
        table.name = "films".into();
        for (prefix, expected) in [
            (None, ["films_details", "films_details_tags"]),
            (
                Some(" catalog ".to_owned()),
                ["catalog_details", "catalog_details_tags"],
            ),
            (Some("".to_owned()), ["details", "details_tags"]),
            (Some("  ".to_owned()), ["details", "details_tags"]),
        ] {
            table.json_table_prefix = prefix;
            let plan = table.plan().unwrap();
            assert_eq!(plan.tables[0].name, "films");
            assert_eq!(plan.tables[1].name, expected[0]);
            assert_eq!(plan.tables[2].name, expected[1]);
            assert_eq!(
                plan.tables[1].columns[plan.links[0].foreign_key].name,
                "films_id"
            );
            assert_eq!(plan.links[1].parent, 1);
        }
        table.json_table_prefix = Some(String::new());
        table.name = "details".into();
        let plan = table.plan().unwrap();
        assert_eq!(plan.tables[1].name, "details_2");
        assert_eq!(plan.tables[2].name, "details_2_tags");
    }

    #[test]
    fn child_edits_and_nested_expansion_choices_survive_rebuilding_the_plan() {
        let mut table = infer(
            &["id", "details"],
            &[vec![
                "1".into(),
                json!({"id": 42, "name": "One", "tags": ["a"]}).to_string(),
            ]],
        );
        table.select_all_json(true);
        {
            let child = table.columns[1].json.table.as_deref_mut().unwrap();
            child.name = "info".into();
            child.json_table_prefix = Some(String::new());
            let synthetic = child.columns.iter_mut().find(|c| c.primary_key).unwrap();
            synthetic.primary_key = false;
            let id = child.columns.iter_mut().find(|c| c.name == "id").unwrap();
            id.name = "info_key".into();
            id.primary_key = true;
            id.data_type = "UUID".into();
            let name = child.columns.iter_mut().find(|c| c.name == "name").unwrap();
            name.name = "display_name".into();
            name.nullable = true;
            let tags = child.columns.iter_mut().find(|c| c.name == "tags").unwrap();
            tags.json.expand = false;
            tags.data_type = "BINARY".into();
        }
        for _ in 0..2 {
            let plan = table.plan().unwrap();
            assert_eq!(plan.tables.len(), 2);
            assert_eq!(plan.tables[1].name, "movies_info");
            assert_eq!(column(&plan.tables[1], "info_key").data_type, "UUID");
            assert!(column(&plan.tables[1], "info_key").primary_key);
            assert!(column(&plan.tables[1], "display_name").nullable);
            assert_eq!(column(&plan.tables[1], "tags").data_type, "BINARY");
        }
        let child = table.columns[1].json.table.as_deref_mut().unwrap();
        child.select_all_json(true);
        let tags = child.columns.iter_mut().find(|c| c.name == "tags").unwrap();
        tags.json.table.as_deref_mut().unwrap().name = "labels".into();
        let plan = table.plan().unwrap();
        assert_eq!(plan.tables[2].name, "labels");
        let link = &plan.links[1];
        assert_eq!(
            plan.tables[link.child].columns[link.foreign_key].data_type,
            "UUID"
        );
        assert_eq!(
            plan.tables[link.parent].columns[link.primary_key].name,
            "info_key"
        );
        let child = table.columns[1].json.table.as_deref_mut().unwrap();
        child
            .columns
            .iter_mut()
            .find(|c| c.primary_key)
            .unwrap()
            .nullable = true;
        assert!(table.plan().err().unwrap().contains("cannot allow nulls"));
    }

    #[test]
    fn expansion_is_per_column_and_all_can_be_selected_or_cleared() {
        let mut table = infer(
            &["id", "genres", "company"],
            &[vec![
                "1".into(),
                json!([{"id": 7, "name": "Drama"}]).to_string(),
                json!({"name": "Studio"}).to_string(),
            ]],
        );
        assert_eq!(table.plan().unwrap().tables.len(), 1);
        assert!(column(&table, "genres").json.can_expand());
        table.columns[1].json.expand = true;
        let plan = table.plan().unwrap();
        assert_eq!(plan.tables.len(), 2);
        assert_eq!(plan.links.len(), 1);
        assert_eq!(plan.tables[0].columns.len(), 2);
        assert_eq!(column(&plan.tables[0], "company").data_type, "TEXT");
        assert_eq!(plan.tables[1].name, "movies_genres");
        assert!(!column(&plan.tables[1], "id").primary_key);
        let link = &plan.links[0];
        assert_eq!(
            plan.tables[link.parent].columns[link.primary_key].name,
            "id"
        );
        assert_eq!(
            plan.tables[link.child].columns[link.foreign_key].name,
            "movies_id"
        );
        table.select_all_json(true);
        assert_eq!(table.plan().unwrap().tables.len(), 3);
        table.select_all_json(false);
        assert_eq!(table.plan().unwrap().tables.len(), 1);
        assert_eq!(table.columns.len(), 3);
    }

    #[test]
    fn all_rows_contribute_nested_fields_and_nullable_properties() {
        let mut table = infer(
            &["id", "details"],
            &[
                vec![
                    "1".into(),
                    json!({"count": 2, "optional": true, "child": {
                        "name": "One", "tags": ["a", "b"]
                    }})
                    .to_string(),
                ],
                vec![
                    "2".into(),
                    json!({"count": 2.5, "later": "found", "child": {
                        "name": null, "tags": ["c", null]
                    }})
                    .to_string(),
                ],
            ],
        );
        table.select_all_json(true);
        let plan = table.plan().unwrap();
        assert_eq!(plan.tables.len(), 4);
        assert_eq!(plan.links.len(), 3);
        let details = &plan.tables[1];
        assert_eq!(column(details, "count").data_type, "DECIMAL");
        assert!(!column(details, "count").nullable);
        assert!(column(details, "optional").nullable);
        assert!(column(details, "later").nullable);
        let child = &plan.tables[2];
        assert_eq!(child.name, "movies_details_child");
        assert!(column(child, "name").nullable);
        assert_eq!(plan.tables[3].name, "movies_details_child_tags");
        assert_eq!(column(&plan.tables[3], "value").data_type, "TEXT");
        assert!(column(&plan.tables[3], "value").nullable);
        assert!(plan.tables.iter().all(|t| t.validate().is_ok()));
    }

    #[test]
    fn malformed_and_incompatible_json_stays_text_with_a_reason() {
        for values in [
            vec![json!({"name": "ok"}).to_string(), "{invalid".into()],
            vec![json!([{"name": "ok"}, 3]).to_string()],
            vec![
                json!({"x": []}).to_string(),
                json!({"x": "text"}).to_string(),
            ],
            vec![json!([[1, 2]]).to_string()],
        ] {
            let rows: Vec<_> = values.into_iter().map(|value| vec![value]).collect();
            let mut table = infer(&["json"], &rows);
            assert!(table.columns[0].json.detected);
            assert!(!table.columns[0].json.can_expand());
            assert!(table.columns[0].json.error().is_some());
            table.select_all_json(true);
            assert!(!table.columns[0].json.expand);
            assert_eq!(table.plan().unwrap().tables.len(), 1);
            table.columns[0].json.expand = true;
            assert!(table.plan().is_err());
        }
    }

    #[test]
    fn synthetic_keys_do_not_overwrite_attributes_and_composite_keys_are_linked() {
        let mut table = infer(
            &["_row_id", "details"],
            &[vec![
                "existing".into(),
                json!({"_row_id": "attribute", "movies__row_id_2": 3}).to_string(),
            ]],
        );
        table.select_all_json(true);
        let plan = table.plan().unwrap();
        assert_eq!(column(&plan.tables[0], "_row_id_2").data_type, "INTEGER");
        assert_eq!(column(&plan.tables[1], "_row_id_2").data_type, "INTEGER");
        assert_eq!(column(&plan.tables[1], "_row_id").data_type, "TEXT");
        assert_eq!(
            plan.tables[1].columns[plan.links[0].foreign_key].name,
            "movies__row_id_2_2"
        );
        table.columns[0].primary_key = true;
        table.columns[0].data_type = "UUID".into();
        table.columns[0].length = None;
        table.columns.push(InferredColumn {
            name: "region".into(),
            data_type: "TEXT".into(),
            length: None,
            primary_key: true,
            nullable: false,
            json: JsonColumn::default(),
        });
        let plan = table.plan().unwrap();
        assert_eq!(plan.links.len(), 2);
        assert_eq!(
            plan.tables[1].columns[plan.links[0].foreign_key].data_type,
            "UUID"
        );
        assert_eq!(
            plan.tables[1].columns[plan.links[1].foreign_key].data_type,
            "TEXT"
        );
    }

    #[test]
    fn empty_arrays_scalar_arrays_and_name_collisions_are_supported() {
        let mut table = infer(
            &["empty", "values", "a_b", "a"],
            &[vec![
                "[]".into(),
                json!([1, 2.5]).to_string(),
                "{}".into(),
                json!({"b": {"name": "nested"}}).to_string(),
            ]],
        );
        table.select_all_json(true);
        let plan = table.plan().unwrap();
        assert_eq!(plan.tables.len(), 6);
        assert_eq!(plan.tables[1].columns.len(), 2);
        assert_eq!(column(&plan.tables[2], "value").data_type, "DECIMAL");
        assert_eq!(plan.tables[3].name, "movies_a_b");
        assert_eq!(plan.tables[5].name, "movies_a_b_2");
        assert_eq!(plan.tables[0].columns.len(), 1);
        assert!(plan.tables[0].columns[0].primary_key);
    }
}
