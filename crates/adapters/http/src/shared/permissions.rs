use edaya_school::domain::{Error, Result};
use serde_json::Value;

pub(crate) fn permissions() -> Result<Value> {
    serde_json::from_str(include_str!(
        "../../../../../data/catalogs/permissions.json"
    ))
    .map_err(|_| Error::Storage)
}
