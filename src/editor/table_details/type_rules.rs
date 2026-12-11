use crate::dbms::Dialect;

#[derive(Clone, Copy)]
pub enum TypeRules<'a> {
    Logical(&'static [&'static str]),
    Native(Option<&'a dyn Dialect>),
}
