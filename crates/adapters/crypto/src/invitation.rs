use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use edaya_kernel::{
    Error, Result,
    onboarding::{Sealed, Vault},
};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    hmac,
    rand::{SecureRandom, SystemRandom},
};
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
