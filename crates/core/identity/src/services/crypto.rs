use super::*;
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD as URL},
};
use data_encoding::{BASE32_NOPAD, HEXLOWER};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    digest, hmac,
    rand::{SecureRandom, SystemRandom},
    signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair},
};

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0; N];
    SystemRandom::new().fill(&mut b).map_err(|_| STORAGE)?;
    Ok(b)
}
pub fn token() -> Result<String> {
    Ok(URL.encode(random::<32>()?))
}
pub fn sha(bytes: impl AsRef<[u8]>) -> String {
    HEXLOWER.encode(digest::digest(&digest::SHA256, bytes.as_ref()).as_ref())
}
pub fn code() -> Result<String> {
    loop {
        let n = u32::from_be_bytes(random()?);
        if n < 4_294_000_000 {
            return Ok(format!("{:06}", n % 1_000_000));
        }
    }
}
pub fn authenticator_secret() -> Result<String> {
    Ok(BASE32_NOPAD.encode(&random::<20>()?))
}
fn totp(secret: &str, step: i64) -> Result<String> {
    let key = BASE32_NOPAD
        .decode(secret.as_bytes())
        .map_err(|_| STORAGE)?;
    let tag = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, &key),
        &step.to_be_bytes(),
    );
    let bytes = tag.as_ref();
    let start = (bytes[19] & 15) as usize;
    let n =
        u32::from_be_bytes(bytes[start..start + 4].try_into().map_err(|_| STORAGE)?) & 0x7fffffff;
    Ok(format!("{:06}", n % 1_000_000))
}
pub fn verify_totp(secret: &str, candidate: &str, now: i64, last: i64) -> Result<i64> {
    let step = now / 30_000;
    let mut valid = None;
    for t in [step, step - 1, step + 1] {
        if constant_eq(totp(secret, t)?.as_bytes(), candidate.as_bytes())
            && t > last
            && valid.is_none()
        {
            valid = Some(t)
        }
    }
    valid.ok_or(INVALID_CODE)
}
fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    let key = hmac::Key::new(hmac::HMAC_SHA256, b"EDaya:comparison:v1");
    hmac::verify(&key, b, hmac::sign(&key, a).as_ref()).is_ok()
}
impl Config {
    pub fn digest(&self, value: &str) -> String {
        HEXLOWER.encode(
            hmac::sign(
                &hmac::Key::new(hmac::HMAC_SHA256, self.secret.as_bytes()),
                value.as_bytes(),
            )
            .as_ref(),
        )
    }
    pub fn matches(&self, value: &str, digest: &str) -> bool {
        HEXLOWER.decode(digest.as_bytes()).is_ok_and(|d| {
            hmac::verify(
                &hmac::Key::new(hmac::HMAC_SHA256, self.secret.as_bytes()),
                value.as_bytes(),
                &d,
            )
            .is_ok()
        })
    }
    fn cipher(&self, version: &str) -> Result<LessSafeKey> {
        let raw = STANDARD
            .decode(self.keys.get(version).ok_or(STORAGE)?)
            .map_err(|_| STORAGE)?;
        Ok(LessSafeKey::new(
            UnboundKey::new(&AES_256_GCM, &raw).map_err(|_| STORAGE)?,
        ))
    }
    pub fn seal(&self, purpose: &str, plain: &str) -> Result<String> {
        let nonce = random::<12>()?;
        let mut bytes = plain.as_bytes().to_vec();
        let v = &self.version;
        self.cipher(v)?
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(format!("edaya:{purpose}:{v}").as_bytes()),
                &mut bytes,
            )
            .map_err(|_| STORAGE)?;
        Ok(format!("{v}.{}.{}", URL.encode(nonce), URL.encode(bytes)))
    }
    pub fn open(&self, purpose: &str, sealed: &str) -> Result<String> {
        let mut parts = sealed.split('.');
        let version = parts.next().ok_or(STORAGE)?;
        let iv = URL
            .decode(parts.next().ok_or(STORAGE)?)
            .map_err(|_| STORAGE)?;
        let mut data = URL
            .decode(parts.next().ok_or(STORAGE)?)
            .map_err(|_| STORAGE)?;
        if parts.next().is_some() {
            return Err(STORAGE);
        }
        let plain = self
            .cipher(version)?
            .open_in_place(
                Nonce::try_assume_unique_for_key(&iv).map_err(|_| STORAGE)?,
                Aad::from(format!("edaya:{purpose}:{version}").as_bytes()),
                &mut data,
            )
            .map_err(|_| STORAGE)?;
        String::from_utf8(plain.to_vec()).map_err(|_| STORAGE)
    }
}
impl<S: Store> Service<'_, S> {
    fn pair(&self) -> Result<EcdsaKeyPair> {
        let rng = SystemRandom::new();
        let raw = if let Some(v) = self.store.get("key", "signing")? {
            URL.decode(self.config.open("signing", text(&v)?)?)
                .map_err(|_| STORAGE)?
        } else {
            let pk = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
                .map_err(|_| STORAGE)?;
            self.save(
                "key",
                "signing",
                &json!(self.config.seal("signing", &URL.encode(pk.as_ref()))?),
                0,
            )?;
            pk.as_ref().to_vec()
        };
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &raw, &rng).map_err(|_| STORAGE)
    }
    pub fn jwks(&self) -> Result<Value> {
        let pair = self.pair()?;
        let point = pair.public_key().as_ref();
        Ok(
            json!({"keys":[{"alg":"ES256","use":"sig","kid":sha(point),"kty":"EC","crv":"P-256","x":URL.encode(&point[1..33]),"y":URL.encode(&point[33..65])}]}),
        )
    }
    pub(super) fn issue(&self, account: &Value, session: &Value, resource: &str) -> Result<Value> {
        if resource.trim_end_matches('/') != self.config.origin {
            return Err(bad("invalid_resource"));
        }
        let pair = self.pair()?;
        let head = json!({"alg":"ES256","typ":"JWT","kid":sha(pair.public_key().as_ref())});
        let mut methods = vec![match session["method"].as_str() {
            Some("email") => "email_otp",
            Some("phone") => "phone_otp",
            Some("teacher_code") => "teacher_code",
            _ => return Err(STORAGE),
        }];
        let now = self.now / 1000;
        let mut claims = json!({"sub":account["id"],"sid":session["id"],"auth_time":num(&session["primaryAt"])?/1000,"iat":now,"exp":now+300,"iss":self.config.origin,"aud":self.config.origin});
        if let Some(when) = session["secondAt"].as_i64() {
            claims["mfa_time"] = json!(when / 1000);
            methods.push("totp")
        }
        if session["teacherScope"].is_object() {
            claims["aud"] = json!(format!("{}/teacher", self.config.origin));
            claims["teacherScope"] = session["teacherScope"].clone()
        }
        for id in identifiers(account)? {
            let k = text(&id["kind"])?;
            if claims.get(k).is_none() {
                claims[k] = id["value"].clone();
                claims[format!("{k}_verified")] = json!(true)
            }
        }
        claims["amr"] = json!(methods);
        let body = format!(
            "{}.{}",
            URL.encode(head.to_string()),
            URL.encode(claims.to_string())
        );
        let sig = pair
            .sign(&SystemRandom::new(), body.as_bytes())
            .map_err(|_| STORAGE)?;
        Ok(
            json!({"tokenType":"Bearer","accessToken":format!("{body}.{}",URL.encode(sig.as_ref())),"expiresAt":iso((now+300)*1000)?}),
        )
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn second_factor_vector() {
        let secret = data_encoding::BASE32_NOPAD.encode(b"12345678901234567890");
        assert_eq!(super::verify_totp(&secret, "287082", 59000, -1), Ok(1));
        assert!(super::verify_totp(&secret, "287082", 59000, 1).is_err());
    }
}
