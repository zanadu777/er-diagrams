use crate::{
    ddl::metadata::{CheckDefinition, ForeignKeyDefinition, TableDefinition},
    import::csv::InferredTable,
};
use mysql_async::{Conn, prelude::Queryable};

pub(super) async fn read(
    conn: &mut Conn,
    database: &str,
    tables: &[InferredTable],
    definitions: &mut [TableDefinition],
    expected: crate::diagram::models::Dbms,
) -> Result<(), String> {
    let rows: Vec<(String, String, String, String)> = conn
        .exec(
            "SELECT TABLE_NAME,CONSTRAINT_NAME,DELETE_RULE,UPDATE_RULE \
         FROM information_schema.REFERENTIAL_CONSTRAINTS WHERE CONSTRAINT_SCHEMA=? \
         ORDER BY TABLE_NAME,CONSTRAINT_NAME",
            (database,),
        )
        .await
        .map_err(|error| format!("Could not read MySQL/MariaDB foreign-key actions: {error}"))?;
    for (table, name, delete_action, update_action) in rows {
        let index = tables
            .iter()
            .position(|saved| saved.schema_name.is_none() && saved.name == table)
            .ok_or_else(|| {
                format!("Foreign-key table '{table}' is missing from the imported snapshot.")
            })?;
        let definition = &mut definitions[index];
        super::clauses::stored_constraint_clause(
            definition
                .definition
                .as_deref()
                .ok_or("Missing native table DDL.")?,
            &name,
            true,
        )?;
        if definition
            .foreign_keys
            .insert(
                name.clone(),
                ForeignKeyDefinition {
                    name,
                    delete_action,
                    update_action,
                    ..Default::default()
                },
            )
            .is_some()
        {
            return Err("Duplicate MySQL/MariaDB foreign-key metadata.".into());
        }
    }
    let rows: Vec<(String, String)> = conn
        .exec(
            "SELECT TABLE_NAME,CONSTRAINT_NAME FROM information_schema.TABLE_CONSTRAINTS \
         WHERE CONSTRAINT_SCHEMA=? AND CONSTRAINT_TYPE='CHECK' ORDER BY TABLE_NAME,CONSTRAINT_NAME",
            (database,),
        )
        .await
        .map_err(|error| format!("Could not read MySQL/MariaDB check constraints: {error}"))?;
    for (table, name) in rows {
        let index = tables
            .iter()
            .position(|saved| saved.schema_name.is_none() && saved.name == table)
            .ok_or_else(|| {
                format!("Check-constraint table '{table}' is missing from the imported snapshot.")
            })?;
        let definition = &mut definitions[index];
        let ddl = definition
            .definition
            .as_deref()
            .ok_or("Missing native table DDL.")?;
        let (expression, disabled) =
            match super::clauses::find_constraint_clause(ddl, &name, false)? {
                Some(clause) => super::clauses::check_expression(&clause)?,
                None => {
                    // MariaDB can keep CHECK inline in a column's native declaration.
                    // Import its catalog expression, but do not script it as a table clause.
                    let maria = expected == crate::diagram::models::Dbms::MariaDb;
                    let sql = if maria {
                        "SELECT CHECK_CLAUSE FROM information_schema.CHECK_CONSTRAINTS \
                     WHERE CONSTRAINT_SCHEMA=? AND CONSTRAINT_NAME=? AND TABLE_NAME=?"
                    } else {
                        "SELECT CHECK_CLAUSE FROM information_schema.CHECK_CONSTRAINTS \
                     WHERE CONSTRAINT_SCHEMA=? AND CONSTRAINT_NAME=?"
                    };
                    let params = if maria {
                        vec![database.to_owned(), name.clone(), table.clone()]
                    } else {
                        vec![database.to_owned(), name.clone()]
                    };
                    let expressions: Vec<String> =
                        conn.exec(sql, params).await.map_err(|error| {
                            format!("Could not read inline check '{name}': {error}")
                        })?;
                    let [expression] = expressions.as_slice() else {
                        return Err(format!(
                            "Inline check '{name}' has missing or ambiguous catalog metadata."
                        ));
                    };
                    let disabled = if maria {
                        false
                    } else {
                        let enforced: Option<String> = conn
                            .exec_first(
                                "SELECT ENFORCED FROM information_schema.TABLE_CONSTRAINTS \
                         WHERE CONSTRAINT_SCHEMA=? AND TABLE_NAME=? AND CONSTRAINT_NAME=?",
                                (database, &table, &name),
                            )
                            .await
                            .map_err(|error| {
                                format!("Could not read check enforcement: {error}")
                            })?;
                        match enforced.as_deref() {
                            Some("YES") => false,
                            Some("NO") => true,
                            _ => {
                                return Err(format!(
                                    "Check '{name}' has unavailable enforcement metadata."
                                ));
                            }
                        }
                    };
                    (expression.clone(), disabled)
                }
            };
        if definition.checks.iter().any(|check| check.name == name) {
            return Err("Duplicate MySQL/MariaDB check metadata.".into());
        }
        definition.checks.push(CheckDefinition {
            name,
            expression,
            disabled,
            ..Default::default()
        });
    }
    Ok(())
}
