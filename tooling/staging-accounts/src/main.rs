//! Validate and seal an account export for the staging importer.
#![forbid(unsafe_code)]

use edaya_identity::services::{
    Config,
    crypto::sha,
    snapshot::{self, Row},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env,
    fs::{self, OpenOptions},
    io::{self, BufRead, Write},
};

fn read_export(source: impl BufRead) -> Result<Vec<Row>, ()> {
    let mut rows: Vec<Row> = vec![];
    let mut end = false;
    for line in source.lines() {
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
    Ok(rows)
}

fn execute() -> Result<(), ()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let sample = args == ["--dry-run"];
    if !sample && (args.len() != 2 || args[0] != "--seal") {
        return Err(());
    }
    let mut config = Config {
        crypto: &edaya_crypto::Ring,
        origin: "https://staging.api-rs.edayaplus.com".into(),
        secret: edaya_crypto::token().map_err(|_| ())?,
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
        // Exercise two full batches and a partial tail, including a verified MFA account.
        let mut export = Vec::new();
        for i in 0..205 {
            let email = format!("sample{i}@example.test");
            let row = json!({
                "account":{"id":format!("synthetic-{i}"),"status":"active","name":"Fixture","securityVersion":3,"createdAt":1000,
                "identifiers":[{"id":format!("id-{i}"),"kind":"email","value":email,"messagingPrimary":true,"recoveryEligible":true,"verifiedAt":1000}]},
                "security":(i==0).then(||json!({"secret":secret,"lastStep":32,"recoveryHashes":[sha("sample")]})),
                "terms":[],"language":{"locale":"fr","version":2},
                "providers":[{"provider":"email","subject":format!("provider-{i}"),"kind":"email","value":email}]
            });
            writeln!(export, "{row}").map_err(|_| ())?;
        }
        if read_export(&export[..]).is_ok() {
            return Err(());
        }
        writeln!(export, "END:205").map_err(|_| ())?;
        read_export(&export[..])?
    } else {
        let file = env::var("EDAYA_STAGING_SECRETS").map_err(|_| ())?;
        let vars: Value =
            serde_json::from_slice(&fs::read(file).map_err(|_| ())?).map_err(|_| ())?;
        config.keys = serde_json::from_str(vars["ACCOUNT_SECURITY_KEYS"].as_str().ok_or(())?)
            .map_err(|_| ())?;
        read_export(io::stdin().lock())?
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
        println!(
            "205 synthetic accounts passed export, encryption, MFA validation and three-batch round trip"
        )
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
