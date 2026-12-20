use super::routine;
use crate::ddl::identifier_quoting::IdentifierQuoting;
use crate::ddl::metadata::UserFunction;

pub fn function_statement(
    function: &UserFunction,
    quoting: IdentifierQuoting,
) -> Result<String, String> {
    routine(
        &function.schema,
        &function.name,
        function.kind_label(),
        function.sql.as_ref(),
        &function.unsupported,
        quoting,
    )
}
