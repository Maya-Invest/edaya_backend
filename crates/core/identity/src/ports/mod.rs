//! Account records and sessions accessed within one host transaction.
use crate::domain::Result;
use serde_json::Value;

pub trait Store {
    fn get(&self, kind: &str, key: &str) -> Result<Option<Value>>;
    fn put(&self, kind: &str, key: &str, value: &Value, expires: i64) -> Result<()>;
    fn remove(&self, kind: &str, key: &str) -> Result<()>;
    fn sessions(&self, account: &str, now: i64) -> Result<usize>;
}

/// Source of cryptographically secure entropy and ES256 signing material.
pub trait Crypto: Sync {
    fn fill(&self, bytes: &mut [u8]) -> Result<()>;
    fn generate_signing_key(&self) -> Result<Vec<u8>>;
    fn signer(&self, pkcs8: &[u8]) -> Result<Box<dyn Signer>>;
}
pub trait Signer {
    fn public_key(&self) -> &[u8];
    fn sign(&self, data: &[u8]) -> Result<Vec<u8>>;
}
