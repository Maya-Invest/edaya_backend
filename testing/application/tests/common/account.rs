use edaya_identity::services::Config;
pub(crate) fn config() -> Config {
    Config {
        crypto: &edaya_crypto::Ring,
        origin: "https://staging.api-rs.edayaplus.com".into(),
        secret: edaya_crypto::token().unwrap(),
        version: "v1".into(),
        keys: [(
            "v1".into(),
            "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=".into(),
        )]
        .into(),
        #[cfg(feature = "local-fixtures")]
        fixture_mfa_subjects: None,
        registration: true,
        whatsapp: true,
        privileged_totp: false,
        admin_emails: vec![],
    }
}

pub(crate) fn authenticator(enrollment: &serde_json::Value, now: u64) -> String {
    use ring::hmac;

    let secret = data_encoding::BASE32_NOPAD
        .decode(enrollment["secret"].as_str().unwrap().as_bytes())
        .unwrap();
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, &secret);
    let mac = hmac::sign(&key, &(now / 30000).to_be_bytes());
    let bytes = mac.as_ref();
    let start = usize::from(bytes[19] & 15);
    let n = u32::from_be_bytes(bytes[start..start + 4].try_into().unwrap()) & 0x7fffffff;
    format!("{:06}", n % 1_000_000)
}
