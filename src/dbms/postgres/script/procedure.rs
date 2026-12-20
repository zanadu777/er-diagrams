use super::routine;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::metadata::ProcedureDefinition;

pub fn procedure_statement(
    procedure: &ProcedureDefinition,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    routine(
        &procedure.schema,
        &procedure.name,
        "procedure",
        procedure.sql.as_ref(),
        &procedure.unsupported,
        quoting,
    )
}
