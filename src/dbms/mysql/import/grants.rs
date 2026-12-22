use crate::ddl::metadata::{
    DatabaseGrantDefinition, ObjectGrantDefinition, RelationGrantDefinition,
};
use mysql_async::{Conn, prelude::Queryable};

pub(super) async fn read(
    conn: &mut Conn,
    database: &str,
) -> Result<Vec<RelationGrantDefinition>, String> {
    let rows: Vec<(String, Option<String>, String, String, String)> = conn
        .exec(
            "SELECT TABLE_NAME,NULL AS COLUMN_NAME,GRANTEE,PRIVILEGE_TYPE,IS_GRANTABLE \
         FROM information_schema.TABLE_PRIVILEGES WHERE TABLE_SCHEMA=? \
         UNION ALL \
         SELECT TABLE_NAME,COLUMN_NAME,GRANTEE,PRIVILEGE_TYPE,IS_GRANTABLE \
         FROM information_schema.COLUMN_PRIVILEGES WHERE TABLE_SCHEMA=? \
         ORDER BY TABLE_NAME,COLUMN_NAME,GRANTEE,PRIVILEGE_TYPE",
            (database, database),
        )
        .await
        .map_err(|error| {
            format!("Could not read visible MySQL/MariaDB relation and column privileges: {error}")
        })?;
    rows.into_iter()
        .map(|(relation, field, grantee, privilege, grantable)| {
            let grant_option = match grantable.as_str() {
                "YES" => 1,
                "NO" => 0,
                _ => {
                    return Err(format!(
                        "Unavailable grant-option metadata for relation '{relation}'."
                    ));
                }
            };
            Ok(RelationGrantDefinition {
                relation,
                field,
                grantee,
                privilege,
                grant_option: Some(grant_option),
                grantor: String::new(),
                grantee_type: None,
            })
        })
        .collect()
}

pub(super) async fn routines(
    conn: &mut Conn,
    database: &str,
) -> Result<(Vec<ObjectGrantDefinition>, Vec<String>), String> {
    let rows: Vec<(String, String, String, String, String)> = match conn
        .exec(
            "SELECT Host,User,Routine_name,Routine_type,Proc_priv \
             FROM mysql.procs_priv WHERE Db=? ORDER BY Routine_type,Routine_name,User,Host",
            (database,),
        )
        .await
    {
        Ok(rows) => rows,
        Err(mysql_async::Error::Server(error))
            if matches!(error.code, 1044 | 1142 | 1143 | 1227) =>
        {
            return Ok((Vec::new(), vec![
                "Routine privileges were not imported: the login cannot read mysql.procs_priv. Routine definitions and other visible metadata are still imported.".into(),
            ]));
        }

        Err(error) => {
            return Err(format!(
                "Could not read MySQL/MariaDB routine privileges: {error}"
            ));
        }
    };
    let mut grants = Vec::new();
    for (host, user, object, kind, privileges) in rows {
        let object_type = match kind.as_str() {
            "PROCEDURE" => 5,
            "FUNCTION" => 15,
            _ => {
                return Err(format!(
                    "Unsupported routine privilege object type '{kind}'."
                ));
            }
        };
        let privileges = privileges.split(',').collect::<Vec<_>>();
        let grant_option = Some(i32::from(privileges.contains(&"Grant")));
        let mut added = false;
        for privilege in &privileges {
            let privilege = match *privilege {
                "Execute" => "EXECUTE",
                "Alter Routine" => "ALTER ROUTINE",
                "Grant" => continue,
                _ => return Err(format!("Unsupported routine privilege '{privilege}'.")),
            };
            grants.push(ObjectGrantDefinition {
                object: object.clone(),
                object_type,
                grantee: format!("'{user}'@'{host}'"),
                grantor: String::new(),
                privilege: privilege.into(),
                field: None,
                grantee_type: None,
                grant_option,
            });
            added = true;
        }
        if !added {
            // GRANT OPTION is independent of EXECUTE and ALTER ROUTINE.
            grants.push(ObjectGrantDefinition {
                object,
                object_type,
                grantee: format!("'{user}'@'{host}'"),
                grantor: String::new(),
                privilege: "GRANT OPTION".into(),
                field: None,
                grantee_type: None,
                grant_option,
            });
        }
    }
    Ok((grants, Vec::new()))
}

pub(super) async fn database(
    conn: &mut Conn,
    database: &str,
) -> Result<Vec<DatabaseGrantDefinition>, String> {
    let rows: Vec<(String, String, String)> = conn
        .exec(
            "SELECT GRANTEE,PRIVILEGE_TYPE,IS_GRANTABLE \
             FROM information_schema.SCHEMA_PRIVILEGES \
             WHERE ? LIKE TABLE_SCHEMA ESCAPE 0x5C \
             ORDER BY GRANTEE,PRIVILEGE_TYPE",
            (database,),
        )
        .await
        .map_err(|error| format!("Could not read MySQL/MariaDB database privileges: {error}"))?;
    rows.into_iter()
        .map(|(grantee, privilege, grantable)| {
            let grant_option = match grantable.as_str() {
                "YES" => 1,
                "NO" => 0,
                _ => {
                    return Err(format!(
                        "Unavailable database grant-option metadata for '{database}'."
                    ));
                }
            };
            Ok(DatabaseGrantDefinition {
                database: database.into(),
                grantee,
                privilege,
                grant_option: Some(grant_option),
            })
        })
        .collect()
}
