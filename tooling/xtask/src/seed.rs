use super::*;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
pub const KEYS: [&str; 10] = [
    "BETTER_AUTH_SECRET",
    "WHATSAPP_ACCESS_TOKEN",
    "WHATSAPP_APP_SECRET",
    "WHATSAPP_WEBHOOK_VERIFY_TOKEN",
    "ACCOUNT_SECURITY_KEYS",
    "FCM_SERVICE_ACCOUNT_JSON",
    "PLATFORM_BOOTSTRAP_EMAILS",
    "EDAYA_FILE_SECRET",
    "EDAYA_INVITATION_SECRET",
    "EDAYA_SIGNING_KEY",
];
pub const SOCIAL: [&str; 2] = ["EDAYA_SOCIAL_CLIENTS", "EDAYA_APPLE_CLIENT_SECRETS"];
const TARGET: &str = "edaya-staging-api";
const ADMIN: &str = "PLATFORM_BOOTSTRAP_EMAILS";
const FCM: &str = "FCM_SERVICE_ACCOUNT_JSON";
const DIR: &str = ".local/staging";
pub fn credentials() -> Result<()> {
    for key in ["CLOUDFLARE_ACCOUNT_ID", "CLOUDFLARE_API_TOKEN"] {
        ensure!(
            env::var(key).is_ok_and(|v| !v.trim().is_empty()),
            "Missing {key}"
        )
    }
    Ok(())
}
pub fn signing_key() -> Result<String> {
    use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
    let key = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
        .map_err(|_| anyhow::anyhow!("Generate signing key"))?;
    Ok(URL_SAFE_NO_PAD.encode(key.as_ref()))
}
fn validate(vars: &V, values: &V) -> Result<()> {
    validate_release(vars, values, &[])
}

pub fn validate_release(vars: &V, values: &V, social: &[&str]) -> Result<()> {
    ensure!(
        values
            .as_object()
            .is_some_and(|o| o.len() == KEYS.len() + social.len()),
        "Wrong secret set"
    );
    if !social.is_empty() {
        let clients: V = serde_json::from_str(strval(&values["EDAYA_SOCIAL_CLIENTS"])?)?;
        let apps = clients
            .as_object()
            .filter(|apps| !apps.is_empty())
            .context("Missing social clients")?;
        let apple = if social.contains(&"EDAYA_APPLE_CLIENT_SECRETS") {
            Some(serde_json::from_str::<V>(strval(
                &values["EDAYA_APPLE_CLIENT_SECRETS"],
            )?)?)
        } else {
            None
        };
        for app in apps.values() {
            ensure!(app.is_object(), "Invalid social client");
            for provider in ["google", "apple"] {
                if app[provider]["enabled"] == true {
                    for field in ["clientId", "iosClientId"] {
                        let id = strval(&app[provider][field])?;
                        ensure!(!id.trim().is_empty(), "Missing social client ID");
                        if provider == "apple" {
                            let keys = apple.as_ref().context("Missing Apple secrets")?;
                            ensure!(
                                !strval(&keys[id])?.trim().is_empty(),
                                "Missing Apple secret"
                            );
                        }
                    }
                }
            }
        }
    }
    for k in KEYS {
        ensure!(!strval(&values[k])?.trim().is_empty(), "Missing {k}")
    }
    for k in [
        "BETTER_AUTH_SECRET",
        "EDAYA_FILE_SECRET",
        "EDAYA_INVITATION_SECRET",
    ] {
        ensure!(strval(&values[k])?.len() >= 32, "Invalid signing secret")
    }
    ring::signature::EcdsaKeyPair::from_pkcs8(
        &ring::signature::ECDSA_P256_SHA256_FIXED_SIGNING,
        &URL_SAFE_NO_PAD.decode(strval(&values["EDAYA_SIGNING_KEY"])?)?,
        &SystemRandom::new(),
    )
    .map_err(|_| anyhow::anyhow!("Invalid ES256 key"))?;
    let keys: V = serde_json::from_str(strval(&values["ACCOUNT_SECURITY_KEYS"])?)?;
    ensure!(
        STANDARD
            .decode(strval(
                &keys[strval(&vars["ACCOUNT_SECURITY_KEY_VERSION"])?]
            )?)?
            .len()
            == 32,
        "Invalid account key"
    );
    let fcm: V = serde_json::from_str(strval(&values[FCM])?)?;
    ensure!(
        fcm["type"] == "service_account"
            && !strval(&fcm["client_email"])?.is_empty()
            && !strval(&fcm["project_id"])?.is_empty()
            && strval(&fcm["private_key"])?.contains("BEGIN PRIVATE KEY"),
        "Invalid FCM account"
    );
    ensure!(
        regex::Regex::new(r"^[^@,\s]+@[^@,\s]+\.[^@,\s]+$")?.is_match(strval(&values[ADMIN])?),
        "Invalid operator emails"
    );
    Ok(())
}
fn inputs(vars: &V) -> Result<V> {
    let path = env::var("EDAYA_STAGING_SECRETS")
        .unwrap_or_else(|_| format!("{DIR}/inputs/secrets.staging.json"));
    let mut input = load(path)?;
    ensure!(
        input["environment"] == "staging" && input["worker"] == TARGET,
        "Wrong staging input"
    );
    let values = input["secrets"].take();
    validate(vars, &values)?;
    Ok(values)
}
fn provision(vars: &V, prepare: bool) -> Result<()> {
    let p = Path::new(DIR).join("secrets.json");
    ensure!(
        !p.is_symlink() && !Path::new(DIR).is_symlink(),
        "Unsafe private path"
    );
    if p.exists() {
        ensure!(
            p.canonicalize()?.starts_with(env::current_dir()?)
                && fs::metadata(&p)?.permissions().mode() & 0o777 == 0o600,
            "Expected private file mode 0600"
        );
        let existing = load(&p)?;
        validate(vars, &existing)?;
        if prepare {
            let data = inputs(vars)?;
            ensure!(
                data.as_object()
                    .unwrap()
                    .iter()
                    .all(|(k, v)| existing[k] == *v),
                "Prepared inputs have drifted"
            )
        }
    } else {
        let data = inputs(vars)?;
        if prepare {
            ensure!(!Path::new(".local").is_symlink(), "Unsafe output path");
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(DIR)?;
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&p)?
                .write_all(data.to_string().as_bytes())?;
        }
    }
    Ok(())
}
pub fn recipe() -> Result<String> {
    let content = fs::read_to_string("testing/backend/fixtures/staging.json")?;
    ensure!(
        !content.contains('@')
            && !content.contains("+225")
            && fs::read_to_string(format!("{APP}/src/runtime/demo.rs"))?
                .contains(&format!("const RECIPE: &str = \"{}\";", hash(&content))),
        "Unexpected staging fixture"
    );
    Ok(content)
}
pub fn binding() -> Result<()> {
    let cfg = load(format!("{TOOLS}/wrangler.seed.jsonc"))?;
    ensure!(
        cfg["name"] == "edaya-seed-cli"
            && cfg.get("env").is_none()
            && cfg["services"]
                == json!([{"binding":"DEMO","service":TARGET,"entrypoint":"DemoSeed","remote":true}]),
        "Unexpected remote service"
    );
    Ok(())
}
fn action(args: &[&str]) -> Result<&'static str> {
    match args {
        [] | ["seed"] => Ok("seed"),
        ["verify"] => Ok("verify"),
        ["reset", "--confirm", TARGET] => Ok("reset"),
        _ => bail!("Expected seed, verify or reset --confirm edaya-staging-api"),
    }
}
pub fn command(action: &str, data: &V) -> Result<V> {
    let address = regex::Regex::new(r"^[^@\s]+@[^@\s]+\.[^@\s]+$")?;
    let mut emails = vec![];
    for role in ["staff", "teacher", "guardian"] {
        let email = strval(&data[role])?.trim().to_lowercase();
        ensure!(
            address.is_match(&email) && !emails.contains(&email),
            "Expected three distinct demo accounts"
        );
        emails.push(email);
    }
    Ok(json!({"action":action,"emails":emails,"dataset":recipe()?}))
}
pub fn remote(args: &[&str]) -> Result<()> {
    let action = action(args)?;
    binding()?;
    release::config("staging")?;
    let data = match env::var("EDAYA_STAGING_DEMO") {
        Ok(s) => serde_json::from_str(&s)?,
        Err(_) => load(".local/staging/demo.json")?,
    };
    let reply = worker::Bridge::start("seed")?.send(&command(action, &data)?)?;
    let result = &reply["body"];
    let status = reply["status"].as_u64().context("Missing seed status")?;
    if !(200..300).contains(&status) {
        let code = result["code"]
            .as_str()
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 64
                    && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            })
            .unwrap_or("seed_failed");
        if code == "demo_account_missing" {
            for role in ["staff", "teacher", "guardian"] {
                if result["message"] == format!("Register and verify the {role} email first") {
                    bail!("Register and verify the {role} email first on staging")
                }
            }
        }
        bail!(
            "Staging demo {action} failed (HTTP {status}, {code}). See docs/staging.md for recovery."
        )
    }
    ensure!(
        result["target"] == TARGET
            && result["action"] == action
            && result["portraits"] == 30
            && array(&result["schools"])?.len() == 2,
        "Staging demo {action} failed"
    );
    println!("{TARGET} {action} verified two schools and 30 portraits");
    Ok(())
}
pub fn staging(mode: &str) -> Result<()> {
    let cfg = release::config("staging")?;
    match mode {
        "config" => Ok(()),
        "check" | "prepare" => provision(&cfg["vars"], mode == "prepare"),
        "dry-run" => {
            build("staging")?;
            smoke::run_smoke("staging")
        }
        "verify" => {
            staging("check")?;
            check::verify()?;
            run(&["cargo", "fmt", "--all", "--check"])?;
            run(&[
                "cargo",
                "test",
                "--workspace",
                "--locked",
                "--features",
                "staging-seed",
            ])?;
            staging("dry-run")
        }
        _ => bail!("Unknown staging action"),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_provisioning_without_revealing_values() -> Result<()> {
        assert!(!KEYS.contains(&"AFRICAS_TALKING_API_KEY"));
        let mut values = json!({});
        for name in KEYS {
            values[name] = json!(secret());
        }
        values[ADMIN] = json!("owner@example.test");
        values[FCM]=json!(json!({"type":"service_account","client_email":"fcm@example.test","project_id":"example","private_key":"BEGIN PRIVATE KEY"}).to_string());
        values["ACCOUNT_SECURITY_KEYS"] = json!(json!({"v1":STANDARD.encode([0;32])}).to_string());
        let vars = json!({"ACCOUNT_SECURITY_KEY_VERSION":"v1"});
        assert!(validate(&vars, &values).is_err());
        values["EDAYA_SIGNING_KEY"] = json!(signing_key()?);
        validate(&vars, &values)?;
        let mut enabled = values.clone();
        assert!(validate_release(&vars, &enabled, &SOCIAL).is_err());
        enabled["EDAYA_SOCIAL_CLIENTS"] = json!("{}");
        assert!(validate_release(&vars, &enabled, &SOCIAL[..1]).is_err());
        enabled["EDAYA_SOCIAL_CLIENTS"] = json!(
            json!({"guardian":{
                "apple":{"enabled":true,"clientId":"web","iosClientId":"ios"}
            }})
            .to_string()
        );
        assert!(validate_release(&vars, &enabled, &SOCIAL[..1]).is_err());
        enabled["EDAYA_APPLE_CLIENT_SECRETS"] = json!(r#"{"web":"test","ios":"test"}"#);
        validate_release(&vars, &enabled, &SOCIAL)?;
        assert!(validate(&vars, &enabled).is_err());
        assert!(validate(&json!({"ACCOUNT_SECURITY_KEY_VERSION":"v2"}), &values).is_err());
        for name in KEYS {
            let mut missing = values.clone();
            missing.as_object_mut().unwrap().remove(name);
            assert!(validate(&vars, &missing).is_err());
        }
        values["EDAYA_INVITATION_SECRET"] = json!("short");
        assert!(validate(&vars, &values).is_err());
        Ok(())
    }
    #[test]
    fn guarded_reset() {
        assert!(action(&["reset"]).is_err());
        assert!(action(&["reset", "--confirm", "edaya-production-rs"]).is_err());
        assert!(action(&["reset", "--confirm", "edaya-staging-api-v2"]).is_err());
        assert!(action(&["reset", "--confirm", "edaya-staging-rs"]).is_err());
        assert!(action(&["reset", "--confirm", "edaya-production-rs-v2"]).is_err());
        assert!(action(&["seed", "--url", "x"]).is_err());
        assert_eq!(action(&["reset", "--confirm", TARGET]).unwrap(), "reset");
        assert!(
            command(
                "seed",
                &json!({"staff":"a@b.c","teacher":"A@b.c","guardian":"c@d.e"})
            )
            .is_err()
        );
    }
}
