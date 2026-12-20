use crate::dbms::DatabaseSystem;
use crate::ddl::{identifier_quoting::IdentifierQuoting, object_script::ObjectScript};
use crate::diagram::models::Schema;

pub fn generate(
    schema: &Schema,
    object: &ObjectScript,
    quoting: IdentifierQuoting,
    dialect: &dyn DatabaseSystem,
) -> Result<String, String> {
    match object {
        ObjectScript::Table(_) | ObjectScript::Views => {
            crate::ddl::object_script::generate(schema, dialect, object, quoting)
        }
        _ => Err(format!(
            "Scripting this object for {} is not implemented yet.",
            dialect.label()
        )),
    }
}
