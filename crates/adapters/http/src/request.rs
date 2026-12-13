use edaya_school::domain::{ActorId, Error, Kind, Principal, Result, SchoolId, YearId};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

#[derive(Serialize, Deserialize)]
pub struct SchoolRequest {
    pub policy: Option<Box<edaya_platform::domain::Effective>>,
    pub method: String,
    pub path: String,
    pub principal: Principal,
    pub school: SchoolId,
    pub year: Option<YearId>,
    pub kind: Option<Kind>,
    pub actor: Option<ActorId>,
    pub body: Value,
}

pub(crate) fn body<T: DeserializeOwned>(input: Value) -> Result<T> {
    serde_json::from_value(input).map_err(|_| Error::Invalid("Invalid request body"))
}

pub(crate) fn uuid_format(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
