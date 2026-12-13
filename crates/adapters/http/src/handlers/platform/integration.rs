use crate::request::body;
use crate::response::render;
use crate::shared::permissions::permissions;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use edaya_platform::domain::integrations::{Access, Command, Key};
use edaya_platform::domain::{Error, Instant, Result};
use edaya_platform::{
    ports::{Administration, Credentials},
    services::Platform,
};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{Value, json};

pub(crate) struct Issuer(pub(crate) Value);
impl Credentials for Issuer {
    fn issue(&self) -> Result<Key> {
        let mut bytes = [0u8; 32];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| Error::Storage)?;
        let plaintext = format!("s2s_live_{}", URL_SAFE_NO_PAD.encode(bytes));
        let digest = ring::digest::digest(&ring::digest::SHA256, plaintext.as_bytes());
        let digest = digest.as_ref().iter().map(|v| format!("{v:02x}")).collect();
        let prefix = plaintext[..17].to_string();
        Ok(Key {
            plaintext,
            prefix,
            digest,
        })
    }
    fn access(&self, permission: &str) -> Result<Option<Access>> {
        let rule = self.0["items"]
            .as_array()
            .ok_or(Error::Storage)?
            .iter()
            .find(|r| r["permission"] == permission)
            .ok_or(Error::Invalid("Invalid integration permission"))?;
        match rule["s2sAccess"].as_str() {
            Some("read") => Ok(Some(Access::Read)),
            Some("write") => Ok(Some(Access::Write)),
            Some("none") => Ok(None),
            _ => Err(Error::Storage),
        }
    }
}

pub fn handle(
    service: &Platform<'_, impl Administration>,
    path: &str,
    input: Value,
    now: Instant,
) -> Result<Value> {
    if matches!(path, "create" | "update") && input.get("expiresAt").is_none() {
        return Err(Error::Invalid("Expiration must be specified"));
    }
    let command = match path {
        "list" => {
            let q: edaya_platform::domain::JobsFilter = body(input)?;
            return Ok(json!({"items":service.integrations(&q,now)?,"offset":q.offset}));
        }
        "create" => Command::Create(body(input)?),
        "update" => Command::Edit(body(input)?),
        "rotate" => Command::Rotate(body(input)?),
        "revoke" => Command::Revoke(body(input)?),
        _ => return Err(Error::Missing),
    };
    let value = service.manage_integration(command, &Issuer(permissions()?), now)?;
    let mut result = render(value.row)?;
    if let Some(key) = value.key {
        result["apiKey"] = Value::String(key)
    }
    Ok(result)
}
