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
        ObjectScript::Catalog(crate::ddl::metadata::CatalogKind::ObjectGrant, _) => {
            super::routine_grant::generate(schema, object, quoting, dialect)
        }
        ObjectScript::Catalog(crate::ddl::metadata::CatalogKind::DatabaseGrant, _) => {
            super::database_grant::generate(schema, object, quoting, dialect)
        }
        ObjectScript::Catalog(crate::ddl::metadata::CatalogKind::RelationGrant, _) => {
            super::grant::generate(schema, object, quoting, dialect)
        }
        ObjectScript::Sequence(_) | ObjectScript::Sequences => {
            if dialect.dbms() != crate::diagram::models::Dbms::MariaDb {
                return Err("MySQL has no standalone sequence objects.".into());
            }
            super::sequence::generate(schema, object)
        }
        ObjectScript::Default(..) | ObjectScript::Defaults(_) => {
            super::default::generate(schema, object, quoting, dialect)
        }
        ObjectScript::Procedure(_)
        | ObjectScript::Procedures
        | ObjectScript::Function(_)
        | ObjectScript::Functions => super::routine::generate(schema, object),
        ObjectScript::Trigger(..) | ObjectScript::Triggers(_) => {
            super::trigger::generate(schema, object, quoting, dialect)
        }
        ObjectScript::Check(..)
        | ObjectScript::Checks(_)
        | ObjectScript::ForeignKey(..)
        | ObjectScript::ForeignKeys(_) => {
            super::constraint::generate(schema, object, quoting, dialect)
        }
        ObjectScript::Index(..)
        | ObjectScript::Indexes(_)
        | ObjectScript::Key(..)
        | ObjectScript::Keys(_) => super::index::generate(schema, object, quoting, dialect),
        ObjectScript::Table(_) | ObjectScript::Views => {
            crate::ddl::object_script::generate(schema, dialect, object, quoting)
        }
        _ => Err(format!(
            "Scripting this object for {} is not implemented yet.",
            dialect.label()
        )),
    }
}
