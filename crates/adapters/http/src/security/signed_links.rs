use crate::{SchoolRequest, files::Effect};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use edaya_school::domain::{Error, Instant, Result, documents::files::Attachment};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    digest::{SHA256, digest},
    rand::{SecureRandom, SystemRandom},
};
use serde_json::{Value, json};

pub const PREFIX: &str = "/core/files/memory/";
pub struct Links(LessSafeKey);
impl Links {
    pub fn new(secret: &str) -> Result<Self> {
        if secret.len() < 32 {
            return Err(Error::Storage);
        }
        let key = digest(&SHA256, format!("edaya/file/v1/{secret}").as_bytes());
        UnboundKey::new(&AES_256_GCM, key.as_ref())
            .map(|k| Self(LessSafeKey::new(k)))
            .map_err(|_| Error::Storage)
    }
    fn token(
        &self,
        req: &SchoolRequest,
        a: &Attachment,
        method: &str,
        expires: Instant,
    ) -> Result<String> {
        let mut nonce = [0; 12];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| Error::Storage)?;
        let mut data = serde_json::to_vec(&(
            expires.timestamp(),
            &req.school,
            &req.year,
            &req.kind,
            &req.actor,
            &req.principal,
            &a.id,
            &a.storage_key,
        ))
        .map_err(|_| Error::Storage)?;
        self.0
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(method.as_bytes()),
                &mut data,
            )
            .map_err(|_| Error::Storage)?;
        Ok(B64.encode([nonce.as_slice(), &data].concat()))
    }
    pub fn open(&self, method: &str, token: &str, now: Instant) -> Result<SchoolRequest> {
        if !(40..=16384).contains(&token.len()) || !matches!(method, "GET" | "PUT") {
            return Err(Error::Forbidden);
        }
        let mut data = B64.decode(token).map_err(|_| Error::Forbidden)?;
        let (nonce, data) = data.split_at_mut(12);
        let bytes = self
            .0
            .open_in_place(
                Nonce::try_assume_unique_for_key(nonce).map_err(|_| Error::Forbidden)?,
                Aad::from(method.as_bytes()),
                data,
            )
            .map_err(|_| Error::Forbidden)?;
        let (until, school, year, kind, actor, principal, id, key): (
            i64,
            _,
            _,
            _,
            _,
            _,
            String,
            String,
        ) = serde_json::from_slice(bytes).map_err(|_| Error::Forbidden)?;
        if until <= now.timestamp() {
            return Err(Error::Forbidden);
        }
        Ok(SchoolRequest {
            policy: None,
            method: method.into(),
            path: "internal-file-transfer".into(),
            principal,
            school,
            year,
            kind,
            actor,
            body: json!({"id":id,"key":key}),
        })
    }
    pub fn grant(
        &self,
        origin: &str,
        req: &SchoolRequest,
        v: Effect,
        now: Instant,
    ) -> Result<Value> {
        let url = |a: &Attachment, method: &str, expires| {
            self.token(req, a, method, expires)
                .map(|token| format!("{origin}{PREFIX}{token}"))
        };
        let expires = now + chrono::Duration::minutes(15);
        match v {
            Effect::Upload(u) => {
                let a = u.attachment;
                Ok(
                    json!({"attachmentId":a.id,"storageKey":a.storage_key,"uploadUrl":url(&a,"PUT",u.expires_at)?,"expiresAt":u.expires_at,"headers":{"Content-Type":a.mime_type},"status":"pending_upload"}),
                )
            }
            Effect::Download(a) => {
                Ok(json!({"downloadUrl":url(&a,"GET",expires)?,"expiresAt":expires}))
            }
            Effect::Papers(rows, bundle) => {
                let mut items = vec![];
                for a in rows {
                    items.push(json!({"downloadUrl":url(&a,"GET",expires)?,"expiresAt":expires,"issuanceId":a.owner_id,"fileName":a.file_name}))
                }
                if bundle {
                    Ok(json!({"items":items}))
                } else {
                    items.pop().ok_or(Error::Missing)
                }
            }
            Effect::Portraits(images) => {
                let mut grants = vec![];
                for a in images {
                    grants.push(json!({"studentId":a.owner_id,"attachmentId":a.id,"checksum":a.checksum,"downloadUrl":url(&a,"GET",expires)?,"expiresAt":expires}))
                }
                Ok(json!({"grants":grants}))
            }
            _ => Err(Error::Storage),
        }
    }
}
