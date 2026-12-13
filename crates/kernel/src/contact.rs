use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Default)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    En,
    #[default]
    Fr,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Medium {
    Email,
    Phone,
}

#[derive(Serialize, Deserialize)]
pub struct Identifier {
    pub kind: Medium,
    pub value: String,
}
