pub(super) fn literal(value: &str) -> String {
    if value.is_empty() {
        return "''".into();
    }
    let hex: String = value
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("0x{hex}")
}

pub(super) fn statement(
    sql: &str,
    sql_mode: &str,
    character_set_client: &str,
    collation_connection: &str,
    database_collation: &str,
) -> Result<String, String> {
    if !matches!(character_set_client, "utf8" | "utf8mb3" | "utf8mb4")
        || collation_connection.is_empty()
        || database_collation.is_empty()
    {
        return Err(
            "MySQL/MariaDB module scripting requires a complete UTF-8 creation context.".into(),
        );
    }
    Ok(format!(
        "-- The selected database must have the imported database collation; otherwise this guard fails.\n\
         SET @er_diagrams_module_collation_guard = (SELECT n FROM (SELECT 1 n UNION ALL SELECT 2) AS required_collation \
         WHERE NOT COALESCE((SELECT DEFAULT_COLLATION_NAME = {} FROM information_schema.SCHEMATA WHERE SCHEMA_NAME = DATABASE()), FALSE));\n\
         SET SESSION sql_mode = {}, character_set_client = {}, collation_connection = {};\n{};",
        literal(database_collation),
        literal(sql_mode),
        literal(character_set_client),
        literal(collation_connection),
        sql.trim_end().trim_end_matches(';'),
    ))
}

pub(super) fn batch(statements: Vec<String>) -> String {
    format!(
        "-- Execute as one server batch (no DELIMITER directives).\n\
         -- Session settings are restored on success; after any error disconnect rather than reusing the session.\n\
         SET @er_diagrams_module_sql_mode = @@SESSION.sql_mode, \
         @er_diagrams_module_charset = @@SESSION.character_set_client, \
         @er_diagrams_module_collation = @@SESSION.collation_connection;\n\
         {}\n\
         SET SESSION sql_mode = @er_diagrams_module_sql_mode, \
         character_set_client = @er_diagrams_module_charset, \
         collation_connection = @er_diagrams_module_collation;",
        statements.join("\n\n")
    )
}
