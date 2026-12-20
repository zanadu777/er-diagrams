#[derive(Clone, Debug, Hash, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ViewIdentity {
    pub schema_name: Option<String>,
    pub name: String,
}
