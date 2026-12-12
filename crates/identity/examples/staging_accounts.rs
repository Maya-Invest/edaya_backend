use edaya_identity::{
    Config,
    crypto::{sha, token},
    snapshot::{self, Row},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env,
    fs::{self, OpenOptions},
    io::{self, BufRead, Write},
};

fn execute() -> Result<(), ()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let sample = args == ["--dry-run"];
    if !sample && (args.len() != 2 || args[0] != "--seal") {
        return Err(());
    }
    let mut config = Config {
        origin: "https://staging.api-rs.edayaplus.com".into(),
        secret: token().map_err(|_| ())?,
        #[cfg(feature = "local-fixtures")]
        fixture_mfa_subjects: None,
        registration: false,
        whatsapp: false,
        privileged_totp: false,
        admin_emails: vec![],
        version: "v1".into(),
        keys: BTreeMap::new(),
    };
    let rows: Vec<Row> = if sample {
        config.keys.insert(
            "v1".into(),
            "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=".into(),
        );
        let secret = config.seal("totp", "JBSWY3DPEHPK3PXP").map_err(|_| ())?;
        vec![serde_json::from_value(json!({
            "account":{"id":"synthetic","status":"active","name":"Fixture","securityVersion":3,"createdAt":1000,
            "identifiers":[{"id":"test","kind":"email","value":"sample@example.test","messagingPrimary":true,"recoveryEligible":true,"verifiedAt":1000}]},
            "security":{"secret":secret,"lastStep":32,"recoveryHashes":[sha("sample")]},
            "terms":[],"language":{"locale":"fr","version":2},"providers":[] })).map_err(|_|())?]
    } else {
        let file = env::var("EDAYA_STAGING_SECRETS").map_err(|_| ())?;
        let vars: Value =
            serde_json::from_slice(&fs::read(file).map_err(|_| ())?).map_err(|_| ())?;
        config.keys = serde_json::from_str(vars["ACCOUNT_SECURITY_KEYS"].as_str().ok_or(())?)
            .map_err(|_| ())?;
        let mut rows: Vec<Row> = vec![];
        let mut end = false;
        for line in io::stdin().lock().lines() {
            let line = line.map_err(|_| ())?;
            if end || line.len() > snapshot::LIMIT {
                return Err(());
            }
            if line == format!("END:{}", rows.len()) {
                end = true;
                continue;
            }
            rows.push(serde_json::from_str(&line).map_err(|_| ())?);
        }
        if !end {
            return Err(());
        }
        rows
    };
    snapshot::validate(&config, &rows).map_err(|_| ())?;
    if !sample {
        fs::create_dir(&args[1]).map_err(|_| ())?
    }
    let mut next: Option<String> = None;
    for chunk in rows.chunks(snapshot::BATCH).rev() {
        let sealed = snapshot::seal(&config, chunk, next.as_deref()).map_err(|_| ())?;
        let digest = sha(&sealed);
        let checked = snapshot::read(&config, &sealed, &digest).map_err(|_| ())?;
        if json!(checked.rows) != json!(chunk) {
            return Err(());
        }
        if !sample {
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let path = std::path::Path::new(&args[1]).join(format!("{digest}.sealed"));
            let mut f = opts.open(path).map_err(|_| ())?;
            f.write_all(sealed.as_bytes())
                .and_then(|()| f.sync_all())
                .map_err(|_| ())?;
        }
        next = Some(digest);
    }
    if sample {
        println!("Synthetic account encryption, MFA validation and round trip passed")
    } else {
        println!(
            "Sealed {} accounts. Snapshot SHA-256 {}",
            rows.len(),
            next.ok_or(())?
        )
    }
    Ok(())
}
fn main() {
    if execute().is_err() {
        eprintln!(
            "Snapshot rejected. Check the full read-only export, keys, limits and new output path."
        );
        std::process::exit(1)
    }
}
