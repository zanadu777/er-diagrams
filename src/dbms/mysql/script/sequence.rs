use crate::{ddl::object_script::ObjectScript, diagram::models::Schema};

pub fn generate(schema: &Schema, object: &ObjectScript) -> Result<String, String> {
    let selected = match object {
        ObjectScript::Sequence(name) => Some(name.as_str()),
        ObjectScript::Sequences => None,
        _ => return Err("Not a MariaDB sequence selection.".into()),
    };
    if schema.refresh_baseline.as_deref() != Some(schema.definition_key(true).as_str()) {
        return Err(
            "Imported MariaDB metadata has been edited; refresh it before scripting sequences."
                .into(),
        );
    }
    let mut sequences = schema
        .sequences
        .iter()
        .filter(|sequence| selected.is_none_or(|name| sequence.qualified_name() == name))
        .collect::<Vec<_>>();
    sequences.sort_by_key(|sequence| &sequence.name);
    let mut names = std::collections::HashSet::new();
    let mut statements = Vec::new();
    for sequence in sequences {
        if !names.insert(&sequence.name) {
            return Err("Duplicate MariaDB sequence identity.".into());
        }
        let sql = sequence
            .mariadb_definition
            .as_deref()
            .ok_or("Missing native MariaDB sequence definition; refresh the imported metadata.")?;
        let parsed = crate::dbms::mysql::import::sequences::parse(sql)?;
        if parsed != *sequence {
            return Err(format!(
                "Sequence '{}' has inconsistent native metadata.",
                sequence.name
            ));
        }
        statements.push(format!("{};", sql.trim_end().trim_end_matches(';')));
    }
    if statements.is_empty() {
        return Err("No matching imported MariaDB sequences are available.".into());
    }
    Ok(format!(
        "-- Selected sequences must not exist. Recreates configured starts, not live counters or cached reservations. Script sequence grants separately from the privileges folder.\n{}",
        statements.join("\n\n")
    ))
}
