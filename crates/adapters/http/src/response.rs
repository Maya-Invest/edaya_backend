use crate::error;
use edaya_school::domain::{Error, Result};
use serde::Serialize;
use serde_json::Value;

pub(crate) fn render(data: impl Serialize) -> Result<Value> {
    serde_json::to_value(data).map_err(|_| Error::Storage)
}

pub fn response(result: Result<Value>) -> (u16, Value) {
    match result {
        Ok(data) => (200, data),
        Err(err) => error::response(err),
    }
}
