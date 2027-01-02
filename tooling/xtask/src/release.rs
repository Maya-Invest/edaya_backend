use super::*;
use std::collections::BTreeSet;
use std::os::unix::fs::OpenOptionsExt;
const MODULES: &str = ".release/modules";
const CONFIG: &str = ".release/wrangler.json";
const MANIFEST: &str = ".release/manifest.json";
pub fn identity(target: &str) -> Result<V> {
    ensure!(
        matches!(target, "staging" | "production"),
        "Unknown release environment"
    );
    Ok(
        json!({"sourceCommit":output(&["git","rev-parse","HEAD"])?,"environment":target,
 "runId":env::var("GITHUB_RUN_ID").unwrap_or("local".into()),"attempt":env::var("GITHUB_RUN_ATTEMPT").unwrap_or("1".into())}),
    )
}
const OBJECTS: [(&str, &str); 10] = [
    ("PLATFORM", "Platform"),
    ("ACCOUNTS", "Account"),
    ("IDENTIFIERS", "Identifier"),
    ("SCHOOLS", "School"),
    ("SCHOOL_YEARS", "SchoolYear"),
    ("SCHOOL_FINANCE", "SchoolFinance"),
    ("SCHOOL_NOTIFICATIONS", "SchoolNotifications"),
    ("SCHOOL_ANALYTICS", "SchoolAnalytics"),
    ("CONVERSATIONS", "Conversation"),
    ("DELIVERY_LIMITERS", "DeliveryLimiter"),
];

fn topology(cfg: &V, staging: bool) -> Result<()> {
    let classes = OBJECTS.map(|(_, class)| match (staging, class) {
        (true, "Platform") => "PlatformV2",
        (true, "School") => "SchoolV2",
        _ => class,
    });
    let bindings: Vec<_> = OBJECTS
        .iter()
        .zip(classes)
        .map(|((binding, _), class)| json!({"name":binding,"class_name":class}))
        .collect();
    let migrations = if staging {
        json!([
            {"tag":"v1","new_sqlite_classes":["School","Platform","Identity"]},
            {"tag":"v2","new_sqlite_classes":classes}
        ])
    } else {
        json!([{"tag":"v1","new_sqlite_classes":classes}])
    };
    ensure!(
        cfg["durable_objects"] == json!({"bindings":bindings}),
        "Unexpected local Durable Object bindings"
    );
    ensure!(
        cfg["migrations"] == migrations,
        "Unexpected SQLite migration history for this Worker"
    );
    Ok(())
}

pub fn config(target: &str) -> Result<V> {
    ensure!(matches!(target, "staging" | "production"), "Invalid target");
    let mut cfg = package_config(target, load(format!("{APP}/wrangler.{target}.jsonc"))?)?;
    let phase = phase()?;
    if phase != "paused" {
        cfg["vars"]["PAUSE_API"] = json!("false");
    }
    if phase == "active" {
        cfg["vars"]["PAUSE_JOBS"] = json!("false");
        cfg["vars"]["PAUSE_SCHEDULER"] = json!("false");
    }
    Ok(cfg)
}

fn package_config(target: &str, mut cfg: V) -> Result<V> {
    let staging = target == "staging";
    let host = if staging {
        "staging.api.edayaplus.com"
    } else {
        "api.edayaplus.com"
    };
    let (worker, bucket) = if staging {
        ("edaya-staging-api", "edaya-staging")
    } else {
        ("edaya-production-rs-v2", "edaya-production-rs-v2")
    };
    let command = if staging {
        "worker-build --release --no-opt . --features staging-seed --locked"
    } else {
        "worker-build --release --no-opt . --locked"
    };
    ensure!(
        cfg["name"] == worker
            && cfg.get("routes").is_none()
            && cfg.get("route").is_none()
            && cfg["workers_dev"] == false
            && cfg["preview_urls"] == false,
        "Unexpected Worker route"
    );
    ensure!(
        cfg["build"] == json!({"command":command})
            && cfg["main"]
                == if staging {
                    "staging/index.js"
                } else {
                    "build/index.js"
                }
            && (staging || !cfg.to_string().contains("staging")),
        "Unexpected Worker build"
    );
    for k in [
        "services",
        "hyperdrive",
        "d1_databases",
        "kv_namespaces",
        "env",
    ] {
        ensure!(cfg.get(k).is_none(), "Unexpected binding {k}");
    }
    // Staging queues predate the Worker rename. Keep their existing messages and consumer.
    let queue = if staging {
        "edaya-staging-rs-notifications".to_owned()
    } else {
        format!("{worker}-notifications")
    };
    ensure!(
        cfg["queues"]
            == json!({
                "producers":[{"binding":"NOTIFICATION_JOBS","queue":queue}],
                "consumers":[{"queue":queue,"max_batch_size":4,"max_batch_timeout":0,
                  "max_concurrency":4,"max_retries":4,"retry_delay":5,"dead_letter_queue":format!("{queue}-dlq")}]
            }),
        "Unexpected notification queue or consumer policy"
    );
    topology(&cfg, staging)?;
    // Keep the lines written by the Worker. Invocation logs would also store
    // request URLs, and signed file links carry their token in the path.
    ensure!(
        !staging
            || cfg["observability"]
                == json!({
                    "enabled":true,"redact_query_string":true,
                    "logs":{"enabled":true,"invocation_logs":false}
                }),
        "Unexpected log storage"
    );
    ensure!(
        cfg["triggers"] == json!({"crons":["*/5 * * * *"]}),
        "Unexpected schedule"
    );
    for flag in ["PAUSE_JOBS", "PAUSE_API", "PAUSE_SCHEDULER"] {
        ensure!(
            cfg["vars"][flag] == "true",
            "Initial cutover package must pause {flag}"
        );
    }
    ensure!(
        cfg["r2_buckets"] == json!([{"binding":"FILES","bucket_name":bucket}])
            && cfg["browser"] == json!({"binding":"BROWSER"})
            && cfg["send_email"] == json!([{"name":"EMAIL"}]),
        "Unexpected storage or provider binding"
    );
    let vars = &cfg["vars"];
    for k in seed::KEYS.into_iter().chain([
        "EDAYA_PLATFORM_BOOTSTRAP",
        "EDAYA_APPLE_CLIENT_SECRETS",
        "EDAYA_SOCIAL_CLIENTS",
        "EDAYA_JWKS",
    ]) {
        ensure!(vars.get(k).is_none(), "Private value in public config")
    }
    for k in [
        "EDAYA_ISSUER",
        "EDAYA_AUDIENCE",
        "API_ORIGIN",
        "EDAYA_PUBLIC_ORIGIN",
    ] {
        ensure!(vars[k] == format!("https://{host}"), "Incorrect {k}")
    }
    let web = if staging {
        "https://staging.app.edayaplus.com"
    } else {
        "https://app.edayaplus.com"
    };
    let origins = if staging {
        "https://staging.app.edayaplus.com,https://staging.admin.edayaplus.com,https://staging.admin-dart.edayaplus.com,https://staging.app-dart.edayaplus.com,https://staging.staff.edayaplus.com,https://staging.guardian.edayaplus.com,https://staging.teacher.edayaplus.com"
    } else {
        "https://app.edayaplus.com,https://admin.edayaplus.com,https://admin-dart.edayaplus.com,https://app-dart.edayaplus.com"
    };
    let invitations: V = serde_json::from_str(strval(&vars["WHATSAPP_INVITATION_TEMPLATES"])?)?;
    for language in ["fr", "en"] {
        ensure!(
            invitations[language]["buttonBaseUrl"] == format!("{web}/account_linking/"),
            "Wrong invitation destination"
        );
    }
    let methods: V = serde_json::from_str(strval(&vars["EDAYA_PHONE_METHODS"])?)?;
    ensure!(
        vars["EDAYA_ORIGINS"] == origins
            && vars["TRUSTED_ORIGINS"] == origins
            && vars["WEBAPP_ORIGIN"] == web
            && vars["PHONE_AUTH_MODE"] == "whatsapp_first"
            && vars["DISABLED_MESSAGING_ADAPTERS"] == "sms"
            && methods == json!({"business":["whatsapp"],"invitation":["whatsapp"]})
            && vars["ALLOW_PUBLIC_ACCOUNT_REGISTRATION"] == "true"
            && vars["ALLOW_PUBLIC_SCHOOL_REGISTRATION"] == "true"
            && vars["ACCOUNT_INVITATIONS_ENABLED"] == "true"
            && vars["ACCOUNT_SECURITY_KEY_VERSION"] == "v1"
            && vars["SMS_TRANSPORT"] == "unimplemented"
            && vars["EMAIL_TRANSPORT"] == "cloudflare"
            && vars["EMAIL_FROM"] == "EDAYA <noreply@edayaplus.com>"
            && vars["REQUIRE_EMAIL_VERIFICATION"] == "true"
            && vars["EDAYA_ORIGINS"] == vars["TRUSTED_ORIGINS"]
            && vars["R2_BUCKET_NAME"] == bucket
            && vars["AUTH_TERMS_MODE"] == "live"
            && vars["OTP_SMS_ENABLED"] == "false",
        "Worker policy mismatch"
    );
    for key in ["WHATSAPP_PHONE_NUMBER_ID", "WHATSAPP_BUSINESS_ACCOUNT_ID"] {
        let value = strval(&vars[key])?;
        ensure!(
            !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()),
            "Missing {key}"
        );
    }
    let other: V = serde_json::from_str(if staging {
        include_str!("../../../apps/cloudflare/wrangler.production.jsonc")
    } else {
        include_str!("../../../apps/cloudflare/wrangler.staging.jsonc")
    })?;
    for key in [
        "WHATSAPP_AUTH_TEMPLATES",
        "WHATSAPP_BUSINESS_TEMPLATES",
        "WHATSAPP_API_VERSION",
    ] {
        ensure!(
            !strval(&vars[key])?.is_empty() && vars[key] == other["vars"][key],
            "Inconsistent {key}"
        );
    }
    cfg.as_object_mut().unwrap().remove("build");
    cfg["main"] = json!("modules/index.js");
    cfg["find_additional_modules"] = json!(true);
    Ok(cfg)
}
fn modules(folder: &Path, target: &str) -> Result<[String; 2]> {
    let js = fs::read_to_string(folder.join("index.js"))?;
    let pattern = regex::Regex::new(r#"["']\./([\w-]+\.wasm)["']"#)?;
    let names: Vec<_> = pattern
        .captures_iter(&js)
        .map(|c| c[1].to_string())
        .collect();
    ensure!(names.len() == 1, "Expected exactly one local Wasm import");
    let wasm = fs::read(folder.join(&names[0]))?;
    ensure!(wasm.starts_with(b"\0asm"), "Invalid Worker Wasm");
    let mut markers = vec![
        "EDAYA_SCHOOL_FIXTURES",
        "EDAYA_FIXTURES",
        "EDAYA_PLATFORM_FIXTURES",
        "TEST_TRANSPORT",
        "EDAYA_TEST_OTP",
        "https://fixture.internal/",
        "edaya_backend/",
        "https://accounts.internal",
        "https://documents.internal",
        "https://notifications.internal",
    ];
    if target == "production" {
        markers.extend(["edaya.internal/demo", "demo_seeds", "DemoSeed"])
    }
    ensure!(
        js.contains("DemoSeed") == (target == "staging"),
        "Wrong seed entry point"
    );
    let bytes = String::from_utf8_lossy(&wasm);
    for m in markers {
        ensure!(
            !js.contains(m) && !bytes.contains(m),
            "Forbidden release marker {m}"
        )
    }
    Ok(["index.js".to_owned(), names[0].clone()])
}
fn inventory(p: &Path) -> Result<BTreeSet<String>> {
    let mut files = BTreeSet::new();
    for item in fs::read_dir(p)? {
        let entry = item?;
        ensure!(!entry.file_type()?.is_symlink(), "Symlink in release");
        files.insert(
            entry
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("Invalid name"))?,
        );
    }
    Ok(files)
}
fn upload_files(root: &Path, target: &str) -> Result<V> {
    ensure!(!root.is_symlink(), "Unsafe release directory");
    let mut expected = BTreeSet::from(["modules".to_string(), "wrangler.json".to_string()]);
    if root.join("manifest.json").exists() {
        expected.insert("manifest.json".to_string());
    }
    ensure!(inventory(root)? == expected, "Unexpected files in release");
    let folder = root.join("modules");
    let present = inventory(&folder)?;
    let names = modules(&folder, target)?;
    ensure!(
        present == BTreeSet::from(names.clone()),
        "Unexpected Worker modules"
    );
    let mut files = json!({"wrangler.json":digest(root.join("wrangler.json"))?});
    for n in names {
        files[format!("modules/{n}")] = json!(digest(folder.join(&n))?);
    }
    Ok(files)
}
fn manifest(target: &str) -> Result<V> {
    let files = upload_files(Path::new(".release"), target)?;
    ensure!(
        load(CONFIG)? == config(target)?,
        "Worker configuration mismatch"
    );
    let mut m = identity(target)?;
    m["phase"] = json!(phase()?);
    m["contract"] = json!(digest(CONTRACT)?);
    m["wrangler"] = load(format!("{TOOLS}/package.json"))?["devDependencies"]["wrangler"].take();
    m["files"] = files;
    Ok(m)
}
pub fn verify(target: &str) -> Result<String> {
    ensure!(
        load(MANIFEST)? == manifest(target)?,
        "Release hash, revision, target or run mismatch"
    );
    digest(MANIFEST)
}
fn command() -> Command {
    let mut c = Command::new(WRANGLER);
    c.args(["deploy", "--config", CONFIG, "--no-bundle"])
        .env_remove("EDAYA_WORKER_SECRETS");
    c
}
pub fn dry(target: &str) -> Result<()> {
    verify(target)?;
    let out = tempfile::tempdir()?;
    execute(command().arg("--dry-run").arg("--outdir").arg(out.path()))?;
    for n in inventory(Path::new(MODULES))? {
        ensure!(
            digest(out.path().join(&n))? == digest(Path::new(MODULES).join(&n))?,
            "Wrangler changed {n}"
        )
    }
    Ok(())
}
pub fn build(target: &str) -> Result<()> {
    let cfg = config(target)?;
    let out = tempfile::tempdir()?;
    run_worker_build(
        // Wrangler runs its custom build in the process working directory.
        Command::new(env::current_dir()?.join(WRANGLER))
            .args([
                "deploy",
                "--dry-run",
                "--config",
                &format!("wrangler.{target}.jsonc"),
                "--outdir",
            ])
            .arg(out.path())
            .env_remove("EDAYA_WORKER_SECRETS"),
    )?;
    package(target, &cfg, out.path())
}
fn package(target: &str, cfg: &V, out: &Path) -> Result<()> {
    let names = modules(out, target)?;
    ensure!(!Path::new(".release").is_symlink(), "Unsafe release path");
    if Path::new(".release").exists() {
        inventory(Path::new(".release"))?;
    }
    if Path::new(MODULES).exists() {
        fs::remove_dir_all(MODULES)?
    }
    fs::create_dir_all(MODULES)?;
    for n in names {
        fs::copy(out.join(&n), Path::new(MODULES).join(&n))?;
    }
    save(CONFIG, cfg)?;
    save(MANIFEST, &manifest(target)?)?;
    dry(target)
}
// A missing signing key on an existing Worker is an incident. Do not rotate
// or recreate any private input as a side effect of upgrading a package.
fn existing_secrets(secrets: &V, social: &[&str]) -> Result<()> {
    let names = array(secrets)?;
    for name in seed::SOCIAL {
        let present = names.iter().any(|s| s["name"] == name);
        ensure!(
            present == social.contains(&name),
            "Unexpected secret state for {name}"
        );
    }
    for name in seed::KEYS {
        if name != "PLATFORM_BOOTSTRAP_EMAILS" {
            ensure!(
                names.iter().any(|s| s["name"] == name),
                "Missing required secret {name}"
            );
        }
    }
    Ok(())
}

fn phase() -> Result<String> {
    let phase = env::var("EDAYA_RELEASE_PHASE").unwrap_or_else(|_| "paused".to_owned());
    ensure!(
        matches!(phase.as_str(), "paused" | "api" | "active"),
        "Unknown release phase"
    );
    Ok(phase)
}

pub fn deploy(target: &str) -> Result<()> {
    let manifest = verify(target)?;
    ensure!(
        env::var("GITHUB_REF")?
            == if target == "production" {
                "refs/heads/main"
            } else {
                "refs/heads/staging"
            },
        "Wrong branch"
    );
    let commit = output(&["git", "rev-parse", "HEAD"])?;
    let phase = phase()?;
    ensure!(
        env::var("EDAYA_RELEASE_APPROVAL")? == format!("{target}:{phase}:{commit}"),
        "Missing release approval for this target, phase and commit"
    );
    seed::credentials()?;
    let cfg = config(target)?;
    let vars = &cfg["vars"];
    let mut cmd = command();
    cmd.args(["--message", &format!("EDaya Rust {commit} {phase}")]);
    let tmp = tempfile::tempdir()?;
    let social = provision::deployment(
        target,
        &cfg,
        &manifest,
        env::var("EDAYA_WORKER_SECRETS").is_ok_and(|data| !data.is_empty()),
        &commit,
        &phase,
    )?;
    let provision = if let Ok(data) = env::var("EDAYA_WORKER_SECRETS")
        && !data.is_empty()
    {
        let mut input: V = serde_json::from_str(&data).context("Invalid provisioning input")?;
        ensure!(
            target == "production"
                && phase == "paused"
                && input["environment"] == target
                && input["worker"] == cfg["name"],
            "Only initial, isolated production provisioning is supported"
        );
        let private = input["secrets"].take();
        seed::validate_release(vars, &private, &social)?;
        Some(private)
    } else {
        let secrets: V = serde_json::from_str(&output(&[
            WRANGLER, "secret", "list", "--format", "json", "--config", CONFIG,
        ])?)?;
        existing_secrets(&secrets, &social)?;
        None
    };
    if let Some(private) = provision {
        let p = tmp.path().join("secrets.json");
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&p)?
            .write_all(&serde_json::to_vec(&private)?)?;
        cmd.arg("--secrets-file").arg(p);
    }
    execute(&mut cmd)?;
    drop(tmp);
    if phase == "paused" {
        println!(
            "Paused upload only. Verify the deployed version and route separately before opening."
        );
        return Ok(());
    }
    let origin = strval(&vars["EDAYA_PUBLIC_ORIGIN"])?;
    let web = strval(&vars["WEBAPP_ORIGIN"])?;
    let a = agent();
    for retry in 0..25 {
        let ok = [
            ("/reference", "service"),
            ("/auth/edaya/methods", "methods"),
            ("/.well-known/jwks.json", "keys"),
        ]
        .iter()
        .all(|(path, key)| {
            a.get(&format!("{origin}{path}"))
                .set("Origin", web)
                .call()
                .ok()
                .is_some_and(|r| {
                    r.status() == 200
                        && r.header("access-control-allow-origin") == Some(web)
                        && r.into_json::<V>().ok().is_some_and(|v| match &v[*key] {
                            V::String(x) => !x.is_empty(),
                            V::Array(x) => !x.is_empty(),
                            _ => false,
                        })
                })
        });
        // The first paused upload cannot verify the still-legacy domain.
        // An activated package must now admit unauthenticated requests.
        if ok
            && response(
                a.get(&format!("{origin}/core/authorization/profiles"))
                    .set("Origin", web)
                    .call(),
            )
            .is_ok_and(|r| {
                r.status() == 401 && r.header("access-control-allow-origin") == Some(web)
            })
        {
            return Ok(());
        }
        if retry < 24 {
            std::thread::sleep(Duration::from_secs(10))
        }
    }
    bail!("Upload completed but live verification failed")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_keys_never_trigger_rotation() -> Result<()> {
        let all = seed::KEYS.map(|name| json!({"name":name}));
        existing_secrets(&json!(all), &[])?;
        assert!(existing_secrets(&json!(&all[..all.len() - 1]), &[]).is_err());
        Ok(())
    }
    #[test]
    fn existing_social_secrets_must_match_the_reviewed_inventory() -> Result<()> {
        let mut listed = seed::KEYS.map(|name| json!({"name":name})).to_vec();
        assert!(existing_secrets(&json!(listed), &seed::SOCIAL).is_err());
        listed.push(json!({"name":"EDAYA_SOCIAL_CLIENTS","type":"secret_text"}));
        assert!(existing_secrets(&json!(listed), &[]).is_err());
        existing_secrets(&json!(listed), &seed::SOCIAL[..1])?;
        assert!(existing_secrets(&json!(listed), &seed::SOCIAL).is_err());
        listed.push(json!({"name":"EDAYA_APPLE_CLIENT_SECRETS","type":"secret_text"}));
        existing_secrets(&json!(listed), &seed::SOCIAL)
    }
    #[test]
    fn isolates_seed_and_fixture_code() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let path = root.join("index.js");
        let wasm = root.join("worker.wasm");
        let module = "import source mod from './worker.wasm';";
        fs::write(&path, module)?;
        fs::write(&wasm, b"\0asm")?;
        modules(root, "production")?;
        assert!(modules(root, "staging").is_err());
        fs::write(&path, format!("{module} export class DemoSeed {{}}"))?;
        modules(root, "staging")?;
        assert!(modules(root, "production").is_err());
        for leak in [
            "EDAYA_FIXTURES",
            "TEST_TRANSPORT",
            "https://fixture.internal/",
            "../edaya_backend/src/index.ts",
        ] {
            fs::write(&wasm, format!("\0asm{leak}"))?;
            assert!(modules(root, "staging").is_err());
        }
        fs::write(&wasm, b"\0asm")?;
        fs::write(
            &path,
            format!("{module} import '../edaya_backend/src/index.ts';"),
        )?;
        assert!(modules(root, "production").is_err());
        fs::write(&path, "import source mod from '../worker.wasm';")?;
        assert!(modules(root, "production").is_err());
        Ok(())
    }
    #[test]
    fn rejects_extra_files_and_detects_changed_upload_bytes() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let folder = root.join("modules");
        fs::create_dir(&folder)?;
        fs::write(root.join("wrangler.json"), "{}")?;
        fs::write(
            folder.join("index.js"),
            "import source mod from './worker.wasm';",
        )?;
        fs::write(folder.join("worker.wasm"), b"\0asm")?;
        let first = upload_files(root, "production")?;
        fs::write(folder.join("worker.wasm"), b"\0asmchanged")?;
        assert_ne!(first, upload_files(root, "production")?);
        fs::write(folder.join("private.json"), "{}")?;
        assert!(upload_files(root, "production").is_err());
        fs::remove_file(folder.join("private.json"))?;
        fs::write(root.join("private.json"), "{}")?;
        assert!(upload_files(root, "production").is_err());
        Ok(())
    }
    #[test]
    fn release_files_cannot_be_symlinks() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("package");
        fs::create_dir(&path)?;
        fs::write(tmp.path().join("private"), "sample")?;
        std::os::unix::fs::symlink("../private", path.join("index.js"))?;
        assert!(inventory(&path).is_err());
        Ok(())
    }
}

#[cfg(test)]
mod topology_tests {
    use super::*;
    #[test]
    fn validation_packages_are_paused_and_cannot_claim_routes() -> Result<()> {
        for (target, raw) in [
            (
                "staging",
                include_str!("../../../apps/cloudflare/wrangler.staging.jsonc"),
            ),
            (
                "production",
                include_str!("../../../apps/cloudflare/wrangler.production.jsonc"),
            ),
        ] {
            let source: V = serde_json::from_str(raw)?;
            let cfg = package_config(target, source.clone())?;
            assert!(cfg.get("routes").is_none() && cfg.get("route").is_none());
            for forbidden in ["route", "routes", "hyperdrive"] {
                let mut drift = source.clone();
                drift[forbidden] = json!(["api.edayaplus.com"]);
                assert!(package_config(target, drift).is_err());
            }
            for key in [
                "PAUSE_API",
                "PAUSE_SCHEDULER",
                "PAUSE_JOBS",
                "WHATSAPP_WEBHOOK_VERIFY_TOKEN",
                "WHATSAPP_APP_SECRET",
                "TRUSTED_ORIGINS",
                "WHATSAPP_PHONE_NUMBER_ID",
                "WHATSAPP_BUSINESS_ACCOUNT_ID",
                "ALLOW_PUBLIC_ACCOUNT_REGISTRATION",
                "EDAYA_ORIGINS",
                "EDAYA_AUDIENCE",
                "EDAYA_SOCIAL_CLIENTS",
                "EDAYA_ISSUER",
                "WEBAPP_ORIGIN",
                "EDAYA_PHONE_METHODS",
                "EDAYA_PUBLIC_ORIGIN",
            ] {
                let mut drift = source.clone();
                drift["vars"][key] = json!("false");
                assert!(package_config(target, drift).is_err(), "{key}");
            }
        }
        Ok(())
    }

    #[test]
    fn staging_worker_rename_preserves_existing_queues() -> Result<()> {
        let source: V = serde_json::from_str(include_str!(
            "../../../apps/cloudflare/wrangler.staging.jsonc"
        ))?;
        assert_eq!(source["name"], "edaya-staging-api");
        package_config("staging", source.clone())?;
        let mut old = source.clone();
        old["name"] = json!("edaya-staging-rs");
        assert!(package_config("staging", old).is_err());

        let mut drift = source;
        drift["queues"]["producers"][0]["queue"] = json!("edaya-staging-api-notifications");
        drift["queues"]["consumers"][0]["queue"] = json!("edaya-staging-api-notifications");
        drift["queues"]["consumers"][0]["dead_letter_queue"] =
            json!("edaya-staging-api-notifications-dlq");
        assert!(package_config("staging", drift).is_err());
        Ok(())
    }

    #[test]
    fn staging_stores_worker_logs_without_request_urls() -> Result<()> {
        let source: V = serde_json::from_str(include_str!(
            "../../../apps/cloudflare/wrangler.staging.jsonc"
        ))?;
        package_config("staging", source.clone())?;
        for (path, value) in [
            ("/observability", V::Null),
            ("/observability/enabled", json!(false)),
            ("/observability/redact_query_string", json!(false)),
            ("/observability/logs/enabled", json!(false)),
            ("/observability/logs/invocation_logs", json!(true)),
        ] {
            let mut drift = source.clone();
            *drift.pointer_mut(path).context("Missing setting")? = value;
            assert!(package_config("staging", drift).is_err(), "{path}");
        }
        Ok(())
    }
    #[test]
    fn rejects_foreign_classes_and_unreviewed_migrations() {
        for config in [
            include_str!("../../../apps/cloudflare/wrangler.staging.jsonc"),
            include_str!("../../../apps/cloudflare/wrangler.production.jsonc"),
        ] {
            let valid: V = serde_json::from_str(config).unwrap();
            let staging = valid["name"] == "edaya-staging-api";
            topology(&valid, staging).unwrap();
            assert!(topology(&valid, !staging).is_err());
            if staging {
                let mut deletion = valid.clone();
                deletion["migrations"][1]["deleted_classes"] = json!(["Identity"]);
                assert!(topology(&deletion, true).is_err());
                let mut reused = valid.clone();
                reused["durable_objects"]["bindings"][0]["class_name"] = json!("Platform");
                assert!(topology(&reused, true).is_err());
            }
            for path in [
                "/durable_objects/bindings",
                "/migrations",
                "/migrations/0/new_sqlite_classes",
            ] {
                let mut copy = valid.clone();
                copy.pointer_mut(path)
                    .unwrap()
                    .as_array_mut()
                    .unwrap()
                    .push(json!("unexpected"));
                assert!(topology(&copy, staging).is_err())
            }
            let mut foreign = valid;
            foreign["durable_objects"]["bindings"][0]["script_name"] = json!("another-worker");
            assert!(topology(&foreign, staging).is_err())
        }
    }
}
