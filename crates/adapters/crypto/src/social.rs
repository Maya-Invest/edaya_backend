//! Only RS256 ID tokens from configured issuers and their pinned JWKS endpoints.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ring::signature::{RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents};
use serde_json::Value;

fn decode(s: &str) -> Option<Value> {
    serde_json::from_slice(&B64.decode(s).ok()?).ok()
}

pub fn verify(
    jwt: &str,
    keys: &Value,
    provider: &str,
    audience: &str,
    nonce: &str,
    now: i64,
) -> Option<Value> {
    let claims = signed(jwt, keys)?;
    let issuer = claims["iss"].as_str()?;
    let valid = matches!(
        (provider, issuer),
        (
            "google",
            "accounts.google.com" | "https://accounts.google.com"
        ) | ("apple", "https://appleid.apple.com")
    );
    if !valid
        || audience.is_empty()
        || nonce.is_empty()
        || claims["aud"] != audience
        || claims["nonce"] != nonce
        || claims["exp"].as_i64()? <= now
        || claims["iat"].as_i64()? > now + 60
        || claims["iat"].as_i64()? < now - 960
        || !(1..=255).contains(&claims["sub"].as_str()?.len())
    {
        return None;
    }
    Some(claims)
}

fn signed(jwt: &str, keys: &Value) -> Option<Value> {
    let (message, sig) = jwt.rsplit_once('.')?;
    let (h, p) = message.split_once('.')?;
    let header = decode(h)?;
    let kid = header["kid"].as_str()?;
    if header["alg"] != "RS256" || header.get("crit").is_some() {
        return None;
    }
    let key = keys["keys"].as_array()?.iter().find(|k| {
        k["kid"] == kid && k["kty"] == "RSA" && k["alg"] == "RS256" && k["use"] == "sig"
    })?;
    let rsa = RsaPublicKeyComponents {
        n: B64.decode(key["n"].as_str()?).ok()?,
        e: B64.decode(key["e"].as_str()?).ok()?,
    };
    rsa.verify(
        &RSA_PKCS1_2048_8192_SHA256,
        message.as_bytes(),
        &B64.decode(sig).ok()?,
    )
    .ok()?;
    decode(p)
}

pub fn apple_event(jwt: &str, keys: &Value, audience: &str, now: i64) -> Option<Value> {
    let c = signed(jwt, keys)?;
    let issued = c["iat"].as_i64()?;
    if c["iss"] != "https://appleid.apple.com"
        || audience.is_empty()
        || c["aud"] != audience
        || issued > now + 60
        || issued < now - 604800
        || c["jti"].as_str()?.is_empty()
    {
        return None;
    }
    let event: Value = if let Some(raw) = c["events"].as_str() {
        serde_json::from_str(raw).ok()?
    } else {
        c["events"].clone()
    };
    let at = event["event_time"].as_i64()?;
    if at <= 0 || at > issued + 60 || event["sub"].as_str()?.is_empty() {
        return None;
    }
    Some(event)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_tokens_are_bound_to_provider_client_nonce_and_time() {
        let fixture: Value = serde_json::from_str(include_str!("social_test.json")).unwrap();
        let token = fixture["token"].as_str().unwrap();
        let event = fixture["event"].as_str().unwrap();
        assert_eq!(
            verify(token, &fixture, "apple", "test", "test_nonce", 1000).unwrap()["sub"],
            "abc"
        );
        for (p, a, n, t) in [
            ("google", "test", "test_nonce", 1000),
            ("apple", "other", "test_nonce", 1000),
            ("apple", "test", "other", 1000),
            ("apple", "test", "test_nonce", 1300),
        ] {
            assert!(verify(token, &fixture, p, a, n, t).is_none());
        }
        assert!(
            verify(
                &format!("{token}x"),
                &fixture,
                "apple",
                "test",
                "test_nonce",
                1000
            )
            .is_none()
        );
        assert!(verify(event, &fixture, "apple", "test", "test_nonce", 1000).is_none());
        assert!(apple_event(token, &fixture, "test", 1000).is_none());
        assert_eq!(
            apple_event(event, &fixture, "test", 1000).unwrap()["type"],
            "consent-revoked"
        );
    }
}
