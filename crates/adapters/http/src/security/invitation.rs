use crate::platform::PlatformRequest;
use crate::request::body;
use crate::response::render;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use edaya_platform::domain::{
    Error, Instant, Result,
    onboarding::invitation::*,
    support::{Filter, Manager},
};
use edaya_platform::{
    ports::{Administration, onboarding::Vault},
    services::onboarding::invitation::{self, Invitations},
};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use serde_json::{Value, json};

pub struct Security<'a>(pub Option<&'a str>);
impl Security<'_> {
    fn key(&self, purpose: &str) -> Result<hmac::Tag> {
        let secret = self.0.filter(|s| !s.is_empty()).ok_or(Error::Storage)?;
        let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
        Ok(hmac::sign(
            &key,
            format!("edaya/invitations/v1/{purpose}").as_bytes(),
        ))
    }
    fn cipher(&self) -> Result<LessSafeKey> {
        UnboundKey::new(&AES_256_GCM, self.key("envelope")?.as_ref())
            .map(LessSafeKey::new)
            .map_err(|_| Error::Storage)
    }
}

impl Vault for Security<'_> {
    fn digest(&self, token: &str) -> Result<String> {
        let key = hmac::Key::new(hmac::HMAC_SHA256, self.key("lookup")?.as_ref());
        let tag = hmac::sign(&key, token.trim().as_bytes());
        let hex: String = tag.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        Ok(format!("l1:{hex}"))
    }
    fn seal(&self, id: &str) -> Result<Sealed> {
        let rng = SystemRandom::new();
        let mut bytes = [0; 32];
        let mut iv = [0; 12];
        rng.fill(&mut bytes).map_err(|_| Error::Storage)?;
        rng.fill(&mut iv).map_err(|_| Error::Storage)?;
        let token = B64.encode(bytes);
        let digest = self.digest(&token)?;
        let mut text = token.into_bytes();
        let tag = self
            .cipher()?
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(iv),
                Aad::from(id.as_bytes()),
                &mut text,
            )
            .map_err(|_| Error::Storage)?;
        let envelope = B64.encode([iv.as_slice(), tag.as_ref(), text.as_slice()].concat());
        Ok(Sealed { digest, envelope })
    }
    fn open(&self, id: &str, envelope: &str) -> Result<String> {
        let bytes = B64.decode(envelope).map_err(|_| Error::Storage)?;
        if bytes.len() < 28 {
            return Err(Error::Storage);
        }
        let nonce = Nonce::try_assume_unique_for_key(&bytes[..12]).map_err(|_| Error::Storage)?;
        let mut ciphertext = [&bytes[28..], &bytes[12..28]].concat();
        let text = self
            .cipher()?
            .open_in_place(nonce, Aad::from(id.as_bytes()), &mut ciphertext)
            .map_err(|_| Error::Storage)?;
        String::from_utf8(text.to_vec()).map_err(|_| Error::Storage)
    }
}

pub fn dispatch(
    repo: &impl Administration,
    req: PlatformRequest,
    secret: Option<&str>,
    now: Instant,
) -> Result<Value> {
    let vault = Security(secret);
    let (manager, action, input) = match req.path.as_str() {
        "internal-mail-claim" => return render(invitation::claim(repo, &vault, now)?),
        "internal-mail-complete" => {
            invitation::complete(repo, body(req.body)?)?;
            return Ok(Value::Null);
        }
        "internal-ownership" => {
            let (m, a, v): (Manager, String, Value) = body(req.body)?;
            (Some(m), a, v)
        }
        _ => (
            None,
            req.path
                .strip_prefix("/core/platform/creation-invitations/")
                .ok_or(Error::Missing)?
                .to_string(),
            req.body,
        ),
    };
    let transfer = manager.is_some();
    let service = Invitations::open(repo, &req.principal, manager, action != "list", now)?;
    let cmd = match action.as_str() {
        "list" => {
            let q = if transfer {
                if input != json!({}) {
                    return Err(Error::Invalid("Invalid transfer query"));
                }
                Filter {
                    limit: Some(100),
                    ..Default::default()
                }
            } else {
                body(input)?
            };
            return Ok(json!({"items":service.list(q)?}));
        }
        "issue" if !transfer => {
            if input.get("retainOutgoingStaff").is_some() {
                return Err(Error::Invalid("Invalid invitation"));
            }
            Command::Issue(body(input)?)
        }
        "start" if transfer => Command::Issue(body(input)?),
        "act" => Command::Act(body(input)?),
        _ => return Err(Error::Missing),
    };
    render(service.execute(cmd, &vault)?)
}

#[cfg(test)]
mod tests {
    use super::{Security, Vault};
    #[test]
    fn token_matches_pinned_invitation_codec_and_is_bound_to_its_record() {
        let v = Security(Some("fixture-key"));
        let envelope = "Nc_2cNQMqEx_REj5_a_HgdXCf3MM2---jXdFC6BJSMry_A";
        assert_eq!(v.open("administration:test", envelope).unwrap(), "signup");
        assert_eq!(
            v.digest(" signup ").unwrap(),
            "l1:cce7fb300abbe9c669abbccf10e5989e0c9b1cfd08033cca779cabe7ca1a39d4"
        );
        assert!(v.open("other", envelope).is_err());
        assert!(Security(None).seal("test").is_err());
        let sealed = v.seal("test").unwrap();
        let token = v.open("test", &sealed.envelope).unwrap();
        assert_eq!(v.digest(&token).unwrap(), sealed.digest);
        assert_eq!(token.len(), 43);
        assert!(!sealed.envelope.contains(&token));
    }
}
