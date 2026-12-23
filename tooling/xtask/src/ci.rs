use super::*;
const STAGES: [&str; 7] = [
    "quality-native",
    "quality-wasm",
    "unit",
    "build",
    "integration-services",
    "integration-adapters-http",
    "integration-seed-native",
];
const QUALIFIED: &str = ".ci-evidence/qualification.json";
const MIGRATION: &str = ".ci-evidence/migration.json";

/// Run the local checks without writing CI evidence or packaging a release.
pub fn check() -> Result<()> {
    quality_native()?;
    quality_wasm()?;
    run(&["cargo", "test", "--workspace", "--locked", "--all-features"])
}

fn quality_native() -> Result<()> {
    check::verify()?;
    for target in ["staging", "production"] {
        release::config(target)?;
    }
    run(&["cargo", "fmt", "--all", "--check"])?;
    run(&[
        "cargo",
        "clippy",
        "--workspace",
        "--locked",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ])
}

fn quality_wasm() -> Result<()> {
    run(&[
        "cargo",
        "clippy",
        "-p",
        "edaya-cloudflare",
        "-p",
        "edaya-sqlite-do",
        "-p",
        "edaya-foundation",
        "--locked",
        "--target",
        "wasm32-unknown-unknown",
        "--all-features",
        "--",
        "-D",
        "warnings",
    ])
}
fn unit() -> Result<()> {
    coverage::run(true)?;
    run(&["cargo", "test", "--workspace", "--locked", "--lib"])?;
    run(&["cargo", "test", "--workspace", "--locked", "--doc"])?;
    run(&["cargo", "test", "--workspace", "--locked", "--bins"])
}
fn diff() -> Result<()> {
    let Ok(base) = env::var("COMPATIBILITY_BASE_SHA") else {
        return Ok(());
    };
    if base.bytes().all(|b| b == b'0') {
        return Ok(());
    }
    ensure!(
        base.len() == 40 && base.bytes().all(|c| c.is_ascii_hexdigit()),
        "Invalid comparison revision"
    );
    let previous = [CONTRACT, "compatibility/openapi.json"]
        .into_iter()
        .find_map(|p| output(&["git", "show", &format!("{base}:{p}")]).ok());
    if let Some(data) = previous {
        let old = check::operations(&serde_json::from_str(&data)?)?;
        let current = check::operations(&load(CONTRACT)?)?;
        save(
            ".ci-evidence/contract-changes.json",
            &json!({"base":base,"added":current.difference(&old).collect::<Vec<_>>(),"removed":old.difference(&current).collect::<Vec<_>>() }),
        )?
    }
    Ok(())
}
fn perform(name: &str, target: &str, evidence: &mut V) -> Result<()> {
    match name {
        "quality-native" => return quality_native(),
        "quality-wasm" => return quality_wasm(),
        "unit" => return unit(),
        "build" => {
            // Exercise the isolated fixture before packaging the release without fixture hooks.
            cutover::http_only()?;
            let comparison = load(".local/behavior/comparison.json")?;
            ensure!(
                comparison["status"] == "passed",
                "Behavior comparison incomplete"
            );
            evidence["behavior"] = comparison;
            build(target)?;
        }
        _ => {}
    }
    let before = release::verify(target)?;
    match name {
        "build" => (),
        "integration-services" => run(&[
            "cargo",
            "test",
            "--locked",
            "-p",
            "edaya-tests",
            "-p",
            "edaya-application-tests",
            "--tests",
        ])?,
        "integration-adapters-http" => {
            diff()?;
            smoke::run_smoke(target)?
        }
        "integration-seed-native" => {
            for (feature, test) in [
                (
                    "staging-seed",
                    "fixtures::staging_demo_reset_is_scoped_to_marked_schools",
                ),
                (
                    "local-fixtures",
                    "fixtures::standalone_client_history_initializes_both_schools",
                ),
            ] {
                run(&[
                    "cargo",
                    "test",
                    "--locked",
                    "-p",
                    "edaya-tests",
                    "--features",
                    feature,
                    "--test",
                    "sqlite",
                    test,
                    "--",
                    "--exact",
                ])?;
            }
            run(&[
                "cargo",
                "test",
                "--locked",
                "-p",
                "edaya-tests",
                "--features",
                "local-fixtures",
                "--test",
                "standalone_identity",
            ])?;
        }
        _ => bail!("Invalid stage"),
    }
    ensure!(
        before == release::verify(target)?,
        "Integration changed artifact"
    );
    evidence["manifest"] = json!(before);
    Ok(())
}
fn receipt(root: &Path, name: &str) -> Result<PathBuf> {
    let mut paths = Vec::new();
    for e in fs::read_dir(root)? {
        let e = e?;
        let path = e.path();
        if e.file_type()?.is_file() && e.file_name() == std::ffi::OsStr::new(name) {
            paths.push(path)
        } else if e.file_type()?.is_dir() && path.join(name).is_file() {
            paths.push(path.join(name))
        }
    }
    ensure!(paths.len() == 1, "Expected one receipt for {name}");
    Ok(paths.pop().unwrap())
}
fn qualify(root: &Path, id: &V, manifest: &str) -> Result<V> {
    let mut record = id.clone();
    record["manifest"] = json!(manifest);
    record["stages"] = json!({});
    for name in STAGES {
        let p = receipt(root, &format!("{name}.json"))?;
        let stage = load(&p)?;
        let valid = id
            .as_object()
            .unwrap()
            .iter()
            .all(|(k, v)| stage.get(k) == Some(v));
        ensure!(
            valid
                && stage["stage"] == name
                && stage["status"] == "success"
                && (matches!(name, "quality-native" | "quality-wasm" | "unit")
                    || stage["manifest"] == manifest),
            "Invalid receipt for {name}"
        );
        record["stages"][name] = json!(digest(p)?);
    }
    Ok(record)
}
fn qualification(target: &str) -> Result<V> {
    qualify(
        Path::new(".ci-evidence/stages"),
        &release::identity(target)?,
        &release::verify(target)?,
    )
}
fn migration(target: &str) -> Result<V> {
    ensure!(
        qualification(target)? == load(QUALIFIED)?,
        "Qualification mismatch"
    );
    let mut v = release::identity(target)?;
    v["qualification"] = json!(digest(QUALIFIED)?);
    v["migrations"] = release::config(target)?["migrations"].take();
    Ok(v)
}
fn maintenance(target: &str) -> Result<()> {
    ensure!(target == "staging", "Staging only");
    let op = env::var("MAINTENANCE_OPERATION")?;
    let dry = env::var("MAINTENANCE_DRY_RUN")?.parse::<bool>()?;
    ensure!(
        matches!(op.as_str(), "reset-reseed" | "recover"),
        "Invalid maintenance operation"
    );
    let mut record = release::identity(target)?;
    record["operation"] = json!(op);
    record["dryRun"] = json!(dry);
    let result = (|| -> Result<()> {
        release::config(target)?;
        seed::binding()?;
        if dry {
            return Ok(());
        }
        ensure!(
            env::var("GITHUB_REF")? == "refs/heads/staging"
                && env::var("MAINTENANCE_CONFIRMATION")? == "STAGING MAINTENANCE"
                && !env::var("EDAYA_STAGING_DEMO")?.is_empty(),
            "Missing staging confirmation or mapping"
        );
        seed::credentials()?;
        if op == "recover" {
            seed::remote(&["seed"])?
        } else {
            seed::remote(&["reset", "--confirm", "edaya-staging-rs"])?
        }
        seed::remote(&["verify"])
    })();
    record["status"] = json!(status(&result));
    save(".ci-evidence/maintenance.json", &record)?;
    result
}
fn status(r: &Result<()>) -> &'static str {
    if r.is_ok() { "success" } else { "failure" }
}
pub fn stage(name: &str) -> Result<()> {
    let target = env::var("CI_TARGET").context("Set CI_TARGET to staging or production")?;
    let mut evidence = release::identity(&target)?;
    match name {
        "quality" => {
            stage("quality-native")?;
            stage("quality-wasm")
        }
        "qualify" => {
            for n in STAGES {
                stage(n)?
            }
            stage("finalize")
        }
        "finalize" => save(QUALIFIED, &qualification(&target)?),
        "migration" => {
            let mut receipt = migration(&target)?;
            run(&[
                "cargo",
                "test",
                "--locked",
                "-p",
                "edaya-tests",
                "--test",
                "migrations",
            ])?;
            release::dry(&target)?;
            save(MIGRATION, &receipt)
        }
        "deploy" => {
            let mut receipt = migration(&target)?;
            ensure!(receipt == load(MIGRATION)?, "Migration mismatch");
            release::deploy(&target)?;
            receipt["phase"] = load(".release/manifest.json")?["phase"].take();
            receipt["status"] = if receipt["phase"] == "paused" {
                json!("uploaded-awaiting-canonical-verification")
            } else {
                json!("uploaded-open-probes-passed")
            };
            save(".ci-evidence/deployment.json", &receipt)
        }
        "maintenance" => maintenance(&target),
        _ if STAGES.contains(&name) => {
            let start = Instant::now();
            let result = perform(name, &target, &mut evidence);
            let seconds = start.elapsed().as_secs_f64();
            evidence["stage"] = json!(name);
            evidence["seconds"] = json!(seconds);
            evidence["status"] = json!(status(&result));
            save(format!(".ci-evidence/stages/{name}.json"), &evidence)?;
            if let Ok(p) = env::var("GITHUB_STEP_SUMMARY") {
                writeln!(
                    fs::OpenOptions::new().append(true).create(true).open(p)?,
                    "{name} {} in {seconds:.3}s",
                    status(&result)
                )?
            }
            result
        }
        _ => bail!("Unknown CI stage"),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_matching_receipts() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let id = json!({"sourceCommit":"a","environment":"staging","attempt":"1","runId":"2"});
        for stage in STAGES {
            let mut e = id.clone();
            e["stage"] = json!(stage);
            e["status"] = json!("success");
            e["manifest"] = json!("hash");
            save(root.join(format!("{stage}/{stage}.json")), &e)?;
        }
        qualify(root, &id, "hash")?;
        assert!(qualify(root, &id, "wrong").is_err());
        for name in ["quality-native", "quality-wasm"] {
            let file = root.join(format!("{name}/{name}.json"));
            let original = load(&file)?;
            fs::remove_file(&file)?;
            assert!(qualify(root, &id, "hash").is_err());
            let mut failed = original.clone();
            failed["status"] = json!("failure");
            save(&file, &failed)?;
            assert!(qualify(root, &id, "hash").is_err());
            save(&file, &original)?;
        }
        let file = root.join("build/build.json");
        let original = load(&file)?;
        for key in [
            "environment",
            "sourceCommit",
            "attempt",
            "runId",
            "stage",
            "status",
            "manifest",
        ] {
            let mut v = original.clone();
            v[key] = json!("different");
            save(&file, &v)?;
            assert!(qualify(root, &id, "hash").is_err());
        }
        fs::remove_file(&file)?;
        assert!(qualify(root, &id, "hash").is_err());
        save(&file, &original)?;
        save(root.join("build.json"), &original)?;
        assert!(qualify(root, &id, "hash").is_err());
        Ok(())
    }
}
