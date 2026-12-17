//! Discover the common inventory once. The same Rust bodies either drive both
//! entry points or run inside each target with its own SQLite fixture adapter.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

const OUT: &str = ".local/behavior";
type Observations = BTreeMap<String, V>;

pub const TARGETS: &[&str] = &[
    "behavior",
    "access",
    "administration",
    "effects",
    "dispatch",
    "identity",
    "school",
    "workflows",
    "sqlite",
    "standalone_identity",
];

pub fn case_id(target: &str, name: &str) -> String {
    match target {
        "behavior" => name.to_owned(),
        _ => format!("{target}::{name}"),
    }
}

pub fn binaries() -> Result<BTreeMap<String, PathBuf>> {
    let mut cmd = Command::new("cargo");
    cmd.args([
        "test",
        "--locked",
        "-p",
        "edaya-application-tests",
        "-p",
        "edaya-tests",
    ]);
    for &target in TARGETS {
        cmd.args(["--test", target]);
    }
    let output = cmd
        .args(["--no-run", "--message-format=json-render-diagnostics"])
        .stderr(Stdio::inherit())
        .output()?;
    ensure!(
        output.status.success(),
        "Could not build the behavior suite"
    );
    let mut bins = BTreeMap::new();
    for line in output.stdout.as_slice().lines() {
        let msg: V = serde_json::from_str(&line?)?;
        if msg["reason"] == "compiler-artifact"
            && msg["profile"]["test"] == true
            && let Some(file) = msg["executable"].as_str()
        {
            let name = strval(&msg["target"]["name"])?;
            ensure!(
                TARGETS.contains(&name)
                    && bins.insert(name.to_owned(), PathBuf::from(file)).is_none(),
                "Unexpected or duplicate target {name}"
            );
        }
    }
    ensure!(
        bins.len() == TARGETS.len(),
        "Incomplete behavior targets: {:?}",
        bins.keys()
    );
    Ok(bins)
}

pub fn inventory(exe: &Path) -> Result<BTreeSet<String>> {
    let output = Command::new(exe).arg("--list").output()?;
    ensure!(
        output.status.success(),
        "Could not enumerate behavior tests"
    );
    let cases = String::from_utf8(output.stdout)?
        .lines()
        .filter_map(|line| line.strip_suffix(": test").map(str::to_owned))
        .collect::<BTreeSet<_>>();
    ensure!(!cases.is_empty(), "No behavior tests discovered");
    Ok(cases)
}

fn run_suite(
    exe: &Path,
    cases: &BTreeSet<String>,
    label: &str,
    worker: Option<&Path>,
) -> Result<Observations> {
    let reports = tempfile::tempdir()?;
    let mut command = Command::new(exe);
    command
        .arg("--test-threads=1")
        .env("EDAYA_BEHAVIOR_REPORT", reports.path())
        .env_remove("EDAYA_BEHAVIOR_BUILD");
    if let Some(build) = worker {
        command
            .env("EDAYA_BEHAVIOR_DRIVER", "miniflare")
            .env("EDAYA_BEHAVIOR_BUILD", build.canonicalize()?);
    } else {
        command.env("EDAYA_BEHAVIOR_DRIVER", "native");
    }
    println!("Running {} shared scenarios on {label}", cases.len());
    execute(&mut command).with_context(|| format!("{label} failed the behavior suite"))?;
    let mut results = Observations::new();
    for name in cases {
        let file = reports.path().join(format!("{name}.json"));
        let outcome: V = serde_json::from_slice(
            &fs::read(file).with_context(|| format!("{label} did not report {name}"))?,
        )?;
        results.insert(name.clone(), outcome);
    }
    Ok(results)
}

fn check(expected: &Observations, actual: &Observations) -> Result<()> {
    let names = expected
        .keys()
        .chain(actual.keys())
        .collect::<BTreeSet<_>>();
    ensure!(!names.is_empty(), "Empty behavioral comparison");
    let changed = names
        .into_iter()
        .filter(|name| expected.get(*name) != actual.get(*name))
        .collect::<Vec<_>>();
    ensure!(
        changed.is_empty(),
        "Behavior differed in {changed:?}. Inspect {OUT} for both sets of results"
    );
    Ok(())
}

fn foundation(bins: BTreeMap<String, PathBuf>) -> Result<(Observations, Observations)> {
    let mut native = Observations::new();
    for (target, exe) in bins {
        let cases = inventory(&exe)?;
        let results = run_suite(&exe, &cases, &format!("native {target}"), None)?;
        for (name, result) in results {
            native.insert(case_id(&target, &name), result);
        }
    }
    let names = Path::new(OUT).join("foundation-cases.json");
    save(&names, &json!(native.keys().collect::<Vec<_>>()))?;
    execute(
        Command::new("worker-build")
            .current_dir("testing/foundation")
            .env("CARGO_PROFILE_DEV_DEBUG", "0")
            .args([
                "--dev",
                "--no-opt",
                "--out-dir",
                "../../.local/foundation",
                ".",
                "--locked",
            ]),
    )?;
    let output = tempfile::tempdir()?;
    let file = output.path().join("results.json");
    execute(
        Command::new("node")
            .arg("tooling/cloudflare/foundation.mjs")
            .arg(names)
            .arg(&file),
    )?;
    let worker: Observations = serde_json::from_slice(&fs::read(file)?)?;
    Ok((native, worker))
}

fn record(label: &str, observed: &Observations) -> Result<V> {
    save(
        Path::new(OUT).join(format!("{label}.json")),
        &json!(observed),
    )?;
    Ok(hash(serde_json::to_vec(observed)?).into())
}

pub fn compare(workers: &[(&str, &Path)]) -> Result<V> {
    ensure!(
        workers
            .iter()
            .filter(|(label, _)| *label == "miniflare")
            .count()
            == 1,
        "One candidate build is required"
    );
    let summary = Path::new(OUT).join("comparison.json");
    save(&summary, &json!({"status":"incomplete"}))?;
    let mut bins = binaries()?;
    let exe = bins.remove("behavior").context("Missing journeys")?;
    let cases = inventory(&exe)?;
    let journeys = run_suite(&exe, &cases, "native journeys", None)?;
    let (mut native, companion) = foundation(bins)?;
    let services = native.len();
    check(&native, &companion).inspect_err(|_| {
        let _ = record("foundation-native", &native);
        let _ = record("foundation-miniflare", &companion);
    })?;
    native.extend(journeys.clone());
    ensure!(
        native.len() == services + cases.len(),
        "A journey shadows a foundation case"
    );
    let mut hashes = json!({"native": record("native",&native)?});
    let mut entry_points = json!({"native":hash(serde_json::to_vec(&journeys)?)});
    for &(label, path) in workers {
        let mut results = run_suite(&exe, &cases, label, Some(path))?;
        entry_points[label] = hash(serde_json::to_vec(&results)?).into();
        // The pinned release contains only the deployable entry points. Never
        // attribute current test-only Wasm results to that historical build.
        if label == "miniflare" {
            results.extend(companion.clone());
            hashes[label] = record(label, &results)?;
            check(&native, &results)?;
        } else {
            record(label, &results)?;
            check(&journeys, &results)?;
        }
        println!(
            "All {} scenarios matched native SQLite on {label}",
            results.len()
        );
    }
    let report = json!({"status":"passed","cases":native.keys().collect::<Vec<_>>(),
        "foundation":services,"entryPoints":{"cases":cases,"resultsSha256":entry_points},
        "resultsSha256":hashes});
    save(summary, &report)?;
    Ok(report)
}

pub fn candidate() -> Result<()> {
    compare(&[("miniflare", Path::new(".local/worker"))])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_extra_and_different_outcomes_fail() {
        let cases = Observations::from([("one".into(), json!({"version":1}))]);
        let empty = Observations::new();
        assert!(check(&cases, &cases).is_ok());
        assert!(check(&empty, &empty).is_err());
        assert!(check(&empty, &cases).is_err());
        assert!(check(&cases, &empty).is_err());
        let other = Observations::from([("one".into(), json!({"version":2}))]);
        assert!(check(&cases, &other).is_err());
    }
}
