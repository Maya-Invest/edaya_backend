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
pub fn config(target: &str) -> Result<V> {
    ensure!(matches!(target, "staging" | "production"), "Invalid target");
    let mut cfg = load(format!("{APP}/wrangler.{target}.jsonc"))?;
    let staging = target == "staging";
    let host = if staging {
        "staging.api-rs.edayaplus.com"
    } else {
        "api-rs.edayaplus.com"
    };
    let bucket = format!("edaya-{target}");
    let command = if staging {
        "worker-build --release --no-opt . --features staging-seed --locked"
    } else {
        "worker-build --release --no-opt . --locked"
    };
    ensure!(
        cfg["name"] == format!("{bucket}-rs")
            && cfg["routes"] == json!([{"pattern":host,"custom_domain":true}])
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
    let queue = format!("{bucket}-rs-notifications");
    ensure!(
        cfg["queues"]
            == json!({
                "producers":[{"binding":"NOTIFICATION_JOBS","queue":queue}],
                "consumers":[{"queue":queue,"max_batch_size":4,"max_batch_timeout":0,
                  "max_concurrency":4,"max_retries":4,"retry_delay":5,"dead_letter_queue":format!("{queue}-dlq")}]
            }),
        "Unexpected notification queue or consumer policy"
    );
    let bindings = array(&cfg["durable_objects"]["bindings"])?;
    let migrations = array(&cfg["migrations"][0]["new_sqlite_classes"])?;
    ensure!(
        bindings.len() == 3 && migrations.len() == 3,
        "Unexpected DO classes"
    );
    for (k, v) in [
        ("IDENTITY_DB", "Identity"),
        ("SCHOOLS", "School"),
        ("PLATFORM", "Platform"),
    ] {
        ensure!(
            bindings
                .iter()
                .any(|b| b["name"] == k && b["class_name"] == v)
                && migrations.contains(&json!(v)),
            "Missing {v}"
        )
    }
    ensure!(
        cfg["r2_buckets"] == json!([{"binding":"FILES","bucket_name":bucket}])
            && cfg["browser"] == json!({"binding":"BROWSER"})
            && cfg["send_email"] == json!([{"name":"EMAIL"}]),
        "Unexpected storage or provider binding"
    );
    let vars = &cfg["vars"];
    for k in seed::KEYS
        .into_iter()
        .chain(["EDAYA_ACCOUNT_IMPORT", "EDAYA_JWKS"])
    {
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
    ensure!(
        vars["EDAYA_ORIGINS"].is_string()
            && vars["EDAYA_ORIGINS"] == vars["TRUSTED_ORIGINS"]
            && vars["R2_BUCKET_NAME"] == bucket
            && vars["AUTH_TERMS_MODE"] == "live"
            && vars["OTP_SMS_ENABLED"] == "false",
        "Worker policy mismatch"
    );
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
    execute(
        // Wrangler runs its custom build in the process working directory.
        Command::new(env::current_dir()?.join(WRANGLER))
            .current_dir(APP)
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
pub fn deploy(target: &str) -> Result<()> {
    verify(target)?;
    ensure!(
        env::var("GITHUB_REF")?
            == if target == "production" {
                "refs/heads/main"
            } else {
                "refs/heads/staging"
            },
        "Wrong branch"
    );
    seed::credentials()?;
    let cfg = config(target)?;
    let vars = &cfg["vars"];
    let mut cmd = command();
    cmd.args([
        "--message",
        &format!("EDaya Rust {}", output(&["git", "rev-parse", "HEAD"])?),
    ]);
    let tmp = tempfile::tempdir()?;
    if let Ok(data) = env::var("EDAYA_WORKER_SECRETS")
        && !data.is_empty()
    {
        let private = serde_json::from_str(&data).context("Invalid provisioning input")?;
        seed::validate(vars, &private)?;
        let p = tmp.path().join("secrets.json");
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&p)?
            .write_all(data.as_bytes())?;
        cmd.arg("--secrets-file").arg(p);
    } else {
        let secrets: V = serde_json::from_str(&output(&[
            WRANGLER, "secret", "list", "--format", "json", "--config", CONFIG,
        ])?)?;
        for name in seed::KEYS {
            ensure!(
                array(&secrets)?.iter().any(|s| s["name"] == name),
                "Missing required secret {name}"
            )
        }
    }
    execute(&mut cmd)?;
    drop(tmp);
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
        if ok {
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
        ] {
            fs::write(&wasm, format!("\0asm{leak}"))?;
            assert!(modules(root, "staging").is_err());
        }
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
