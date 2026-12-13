//! Access tokens for the school API. Session renewal credentials never enter school storage.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use edaya_school::domain::{Assurance, Error, Principal, Result, SubjectId, TeacherScope};
use ring::digest::{SHA256, digest};
use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};
use serde::Deserialize;

#[derive(Deserialize)]
struct Header {
    alg: String,
    kid: String,
    crit: Option<Vec<String>>,
    b64: Option<bool>,
}

#[derive(Deserialize)]
pub struct Jwks {
    keys: Vec<Key>,
}

#[derive(Deserialize)]
struct Key {
    kid: String,
    kty: String,
    crv: String,
    x: String,
    y: String,
    alg: Option<String>,
    r#use: Option<String>,
    // One digest per public key, never the credential or its authorization.
    #[serde(skip)]
    last_verified: std::cell::Cell<Option<[u8; 32]>>,
}

#[derive(Deserialize)]
struct Claims {
    iss: String,
    aud: String,
    sub: SubjectId,
    auth_time: i64,
    iat: i64,
    exp: i64,
    nbf: Option<i64>,
    mfa_time: Option<i64>,
    amr: Vec<String>,
    email_verified: Option<bool>,
    phone_verified: Option<bool>,
    #[serde(rename = "teacherScope")]
    teacher_scope: Option<TeacherScope>,
}

fn decode(bytes: &str) -> Result<Vec<u8>> {
    B64.decode(bytes).map_err(|_| Error::Unauthorized)
}

impl Jwks {
    pub fn verify(
        &self,
        authorization: &str,
        issuer: &str,
        audience: &str,
        now: i64,
    ) -> Result<Principal> {
        let invalid = Error::Unauthorized;
        let (scheme, token) = authorization.split_once(' ').ok_or(invalid.clone())?;
        if !scheme.eq_ignore_ascii_case("Bearer")
            || token.len() > 16384
            || issuer.is_empty()
            || audience.is_empty()
        {
            return Err(invalid);
        }
        let (signed, signature) = token.trim().rsplit_once('.').ok_or(invalid.clone())?;
        let (encoded_header, payload) = signed.split_once('.').ok_or(invalid.clone())?;
        let h: Header =
            serde_json::from_slice(&decode(encoded_header)?).map_err(|_| Error::Unauthorized)?;
        if h.alg != "ES256" || h.crit.is_some() || h.b64 == Some(false) {
            return Err(invalid);
        }
        let key = self
            .keys
            .iter()
            .find(|k| {
                k.kid == h.kid
                    && k.kty == "EC"
                    && k.crv == "P-256"
                    && k.alg.as_deref().is_none_or(|a| a == "ES256")
                    && k.r#use.as_deref().is_none_or(|u| u == "sig")
            })
            .ok_or(invalid.clone())?;
        // A page often issues a burst of requests with the same JWT. Only
        // reuse the signature check for that exact signed token (including
        // its signature). Validate claims and the live session on every call.
        let fingerprint = digest(&SHA256, token.as_bytes())
            .as_ref()
            .try_into()
            .map_err(|_| Error::Unauthorized)?;
        if key.last_verified.get() != Some(fingerprint) {
            let (x, y) = (decode(&key.x)?, decode(&key.y)?);
            if x.len() != 32 || y.len() != 32 {
                return Err(invalid);
            }
            let point = [&[4][..], &x, &y].concat();
            UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, point)
                .verify(signed.as_bytes(), &decode(signature)?)
                .map_err(|_| Error::Unauthorized)?;
            key.last_verified.set(Some(fingerprint));
        }
        let c: Claims =
            serde_json::from_slice(&decode(payload)?).map_err(|_| Error::Unauthorized)?;
        let has = |method: &str| c.amr.iter().any(|value| value == method);
        if c.iss != issuer
            || c.auth_time < 0
            || c.auth_time > c.iat
            || c.iat > now
            || c.exp <= now
            || c.exp.saturating_sub(c.iat) > 300
            || c.nbf.is_some_and(|t| t > now)
            || c.amr.is_empty()
            || has("totp") != c.mfa_time.is_some()
            || c.mfa_time.is_some_and(|m| m < c.auth_time || m > c.iat)
        {
            return Err(invalid);
        }
        match &c.teacher_scope {
            Some(_) if c.aud == format!("{audience}/teacher") && has("teacher_code") => (),
            None if c.aud == audience && !has("teacher_code") => (),
            _ => return Err(invalid),
        }
        let assurance = if c.mfa_time.is_some() {
            Assurance::Strong
        } else if c.email_verified == Some(true) || c.phone_verified == Some(true) {
            Assurance::Verified
        } else {
            Assurance::Standard
        };
        Ok(Principal {
            subject: c.sub,
            assurance,
            teacher_scope: c.teacher_scope,
        })
    }
}
