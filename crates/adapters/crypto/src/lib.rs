#![forbid(unsafe_code)]
//! Operating-system / WebCrypto-backed entropy and ES256 signing.
use edaya_identity::{
    domain::{Result, STORAGE},
    ports::{Crypto, Signer},
};
use ring::{
    rand::{SecureRandom, SystemRandom},
    signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair},
};
pub mod bearer;
pub mod invitation;
pub mod social;
pub struct Ring;
struct SigningKey(EcdsaKeyPair);
impl Crypto for Ring {
    fn fill(&self, bytes: &mut [u8]) -> Result<()> {
        SystemRandom::new().fill(bytes).map_err(|_| STORAGE)
    }
    fn generate_signing_key(&self) -> Result<Vec<u8>> {
        EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
            .map(|key| key.as_ref().to_vec())
            .map_err(|_| STORAGE)
    }
    fn signer(&self, bytes: &[u8]) -> Result<Box<dyn Signer>> {
        Ok(Box::new(SigningKey(
            EcdsaKeyPair::from_pkcs8(
                &ECDSA_P256_SHA256_FIXED_SIGNING,
                bytes,
                &SystemRandom::new(),
            )
            .map_err(|_| STORAGE)?,
        )))
    }
}
impl Signer for SigningKey {
    fn public_key(&self) -> &[u8] {
        self.0.public_key().as_ref()
    }
    fn sign(&self, data: &[u8]) -> Result<Vec<u8>> {
        self.0
            .sign(&SystemRandom::new(), data)
            .map(|s| s.as_ref().to_vec())
            .map_err(|_| STORAGE)
    }
}
pub fn token() -> Result<String> {
    edaya_identity::services::crypto::token(&Ring)
}
