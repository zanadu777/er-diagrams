use crate::diagram::models::Dbms;

#[derive(Clone, Copy)]
pub enum TypeRules {
    Logical(&'static [&'static str]),
    Native(Option<Dbms>),
}
