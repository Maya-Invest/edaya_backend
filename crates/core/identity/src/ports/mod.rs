//! Account records and sessions accessed within one host transaction.
use crate::domain::Result;
use serde_json::Value;

pub trait Store {
    fn get(&self, kind: &str, key: &str) -> Result<Option<Value>>;
    fn put(&self, kind: &str, key: &str, value: &Value, expires: i64) -> Result<()>;
    fn remove(&self, kind: &str, key: &str) -> Result<()>;
    fn sessions(&self, account: &str, now: i64) -> Result<usize>;
}
