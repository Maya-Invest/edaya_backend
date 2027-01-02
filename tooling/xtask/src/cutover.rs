//! Compatibility checks for the ten-object cutover. Only synthetic data on loopback.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
mod probes;

const REFERENCE: &str = ".local/cutover/reference";
const BASELINE: &str = "contracts/cutover/phase0.json";
const WIRE: &str = "contracts/cutover/http.json";
const BENCH: &str = "contracts/cutover/benchmark.json";
const INVENTORY: &str = "docs/durable-objects/operations.csv";
const COLUMNS: &str = "method,path,operation_id,proposed_lead,work_package,family,client_inventory,baseline,workflow_keys,resource_fields,review_http_status";

fn check_files(root: &Path, files: &V) -> Result<()> {
    let entries = files.as_object().context("Missing Phase 0 hashes")?;
    ensure!(!entries.is_empty(), "Empty Phase 0 hashes");
    for (name, expected) in entries {
        let path = root.join(name);
        let actual =
            digest(&path).with_context(|| format!("Read baseline input {}", path.display()))?;
        ensure!(
            actual == *expected,
            "Phase 0 digest mismatch for {}",
            path.display()
        );
    }
    Ok(())
}

fn expectations(groups: &V) -> Result<BTreeMap<String, V>> {
    let mut result = BTreeMap::new();
    for group in array(groups)? {
        for case in array(&group["cases"])? {
            let key = strval(case)?;
            ensure!(
                result
                    .insert(key.into(), group["response"].clone())
                    .is_none(),
                "Duplicate HTTP case {key}"
            );
        }
    }
    Ok(result)
}

// The worksheet deliberately has only comma-free, single-line cells. Freeze the
// source evidence separately from the proposed lead, work package and family.
fn inventory(spec: &V, csv: &str, expected: &BTreeMap<String, V>) -> Result<String> {
    let mut lines = csv.lines();
    ensure!(
        lines.next() == Some(COLUMNS),
        "Unexpected operation inventory columns"
    );
    let mut remaining = check::operations(spec)?;
    let mut frozen = BTreeMap::new();
    for line in lines {
        let fields: Vec<_> = line.split(',').collect();
        ensure!(
            fields.len() == 11 && !line.contains('"'),
            "Invalid inventory row {line}"
        );
        let key = format!("{} {}", fields[0], fields[1]);
        ensure!(
            remaining.remove(&key),
            "Duplicate or unknown operation {key}"
        );
        ensure!(
            fields[3..6].iter().all(|v| !v.is_empty()),
            "Missing assignment for {key}"
        );
        let method = fields[0].to_ascii_lowercase();
        let id = spec["paths"][fields[1]][method]["operationId"]
            .as_str()
            .unwrap_or_default();
        ensure!(id == fields[2], "Changed operationId for {key}");
        if fields[7] != "workflow" {
            let row = expected
                .get(&key)
                .with_context(|| format!("Missing HTTP case {key}"))?;
            ensure!(
                row["status"] == fields[10].parse::<u16>()?,
                "HTTP status mismatch for {key}"
            );
        }
        frozen.insert(
            key,
            format!("{},{}\n", fields[..3].join(","), fields[6..].join(",")),
        );
    }
    ensure!(
        remaining.is_empty(),
        "Missing operation {:?}",
        remaining.first()
    );
    Ok(hash(frozen.into_values().collect::<String>()))
}

fn families(csv: &str, expected: &BTreeMap<String, V>) -> Result<()> {
    let workflows = load("contracts/workflows.json")?;
    let mut assignments = BTreeMap::new();
    for line in csv.lines().skip(1) {
        let row: Vec<_> = line.split(',').collect();
        ensure!(row.len() == 11, "Invalid routing row");
        if let Some((owner, phase)) = assignments.insert(row[5], (row[3], row[4])) {
            ensure!(
                owner == row[3] && phase == row[4],
                "Inconsistent family {}",
                row[5]
            );
        }
    }
    let table = fs::read_to_string("docs/durable-objects/families.csv")?;
    let owners = [
        "Worker",
        "Platform",
        "Account",
        "Identifier",
        "School",
        "SchoolYear",
        "SchoolFinance",
        "SchoolNotifications",
        "SchoolAnalytics",
        "Conversation",
        "DeliveryLimiter",
    ];
    for line in table.lines().skip(1) {
        let row: Vec<_> = line.split(',').collect();
        ensure!(
            row.len() == 8 && row.iter().all(|s| !s.trim().is_empty()),
            "Incomplete handler family {line}"
        );
        let (lead, _) = assignments
            .remove(row[0])
            .with_context(|| format!("Unknown or repeated family {}", row[0]))?;
        let participants: Vec<_> = row[3].split('|').collect();
        ensure!(
            participants.contains(&lead) && participants.iter().all(|name| owners.contains(name)),
            "Invalid owners for {}",
            row[0]
        );
        ensure!(
            expected.contains_key(row[7]) || workflows.get(row[7]).is_some(),
            "Missing scenario for {}",
            row[0]
        );
    }
    ensure!(
        assignments.is_empty(),
        "Unresolved handler families {assignments:?}"
    );
    Ok(())
}

pub fn verify(spec: &V) -> Result<()> {
    let baseline = load(BASELINE)?;
    let inputs = &baseline["inputsSha256"];
    for required in [
        CONTRACT,
        WIRE,
        BENCH,
        "testing/backend/fixtures/contracts/dispatch.jsonl",
        "testing/backend/fixtures/contracts/responses.jsonl",
        "testing/benchmarks/workloads.json",
    ] {
        ensure!(
            inputs[required].is_string(),
            "Missing Phase 0 pin for {required}"
        );
    }
    check_files(Path::new(""), inputs)?;
    let expected = expectations(&load(WIRE)?)?;
    families(&fs::read_to_string(INVENTORY)?, &expected)?;
    ensure!(
        expected.len() == baseline["httpCases"]
            && spec["paths"].as_object().context("Missing paths")?.len() == baseline["paths"]
            && check::operations(spec)?.len() == baseline["operations"],
        "Phase 0 coverage changed"
    );
    ensure!(
        inventory(spec, &fs::read_to_string(INVENTORY)?, &expected)? == baseline["inventorySha256"],
        "Phase 0 operation evidence changed"
    );
    println!(
        "Phase 0 inputs and inventory verified, {} HTTP comparisons pinned",
        expected.len()
    );
    Ok(())
}

fn start(reference: bool, client: &ureq::Agent) -> Result<(worker::Bridge, V)> {
    let (bridge, ready) = if reference {
        worker::launch_with(
            "cutover",
            14989,
            true,
            REFERENCE,
            &format!("{REFERENCE}/wrangler.staging.jsonc"),
        )?
    } else {
        worker::launch("cutover", 14989, true)?
    };
    Ok((bridge, benchmark::local_actors(client, &ready)?))
}

const CALLBACKS: [&str; 2] = [
    "GET /auth/edaya/whatsapp/webhook",
    "POST /auth/edaya/whatsapp/webhook",
];

// Phase 0 had no callback route. Keep both archived probes intact. On today's
// fixture Worker neither secret is installed, so both probes must fail closed.
fn wire(reference: bool) -> Result<BTreeMap<String, V>> {
    let mut expected = expectations(&load(WIRE)?)?;
    if !reference {
        for key in CALLBACKS {
            ensure!(expected[key]["status"] == 404, "Review callback baseline");
            expected.insert(
                key.to_string(),
                json!({
                    "status":503,
                    "headers":{"cache-control":"no-store","content-type":"application/json"},
                    "bodySha256":hash(br#"{"success":false}"#)
                }),
            );
        }
    }
    Ok(expected)
}

fn check_wire(expected: &BTreeMap<String, V>, observed: &V) -> Result<()> {
    let actual = observed.as_object().context("Missing HTTP comparisons")?;
    let keys: BTreeSet<_> = expected.keys().chain(actual.keys()).collect();
    let changed: Vec<_> = keys
        .into_iter()
        .filter(|k| expected.get(*k) != actual.get(*k))
        .collect();
    ensure!(
        changed.is_empty(),
        "Changed HTTP cases {changed:?}. Inspect the local HTTP report"
    );
    Ok(())
}

fn http(reference: bool, output: &Path) -> Result<()> {
    if reference {
        let hashes = load(BASELINE)?["referenceSha256"].take();
        for file in ["index.js", "index_bg.wasm", "wrangler.staging.jsonc"] {
            ensure!(hashes[file].is_string(), "Unpinned reference module {file}");
        }
        check_files(Path::new(REFERENCE), &hashes)?;
    } else {
        build("fixtures")?;
        run(&["node", "tooling/cloudflare/partition-test.mjs"])?;
        run(&["node", "tooling/cloudflare/annual-test.mjs"])?;
        run(&["node", "tooling/cloudflare/mobile-upgrade-test.mjs"])?;
        run(&["node", "tooling/cloudflare/whatsapp-test.mjs"])?;
        run(&["node", "tooling/cloudflare/otp-alarm-overlap-test.mjs"])?;
        behavior::candidate()?;
    }
    let client = agent();
    let (_worker, actors) = start(reference, &client)?;
    let observed = probes::capture(&client, &actors)?;
    let file = output.join("http.json");
    save(&file, &observed)?;
    let expected = wire(reference)?;
    check_wire(&expected, &observed)
        .with_context(|| format!("HTTP comparison in {}", file.display()))?;
    println!(
        "{} HTTP cases matched the selected expectations",
        expected.len()
    );
    Ok(())
}

/// Iterate on a local Wasm build without changing the reference or the release gate.
pub fn dev() -> Result<()> {
    verify(&load(CONTRACT)?)?;
    let build = ".local/cutover/dev";
    run(&["node", "tooling/cloudflare/partition-test.mjs", build])?;
    let client = agent();
    let (_bridge, ready) = worker::launch_with(
        "cutover-dev",
        14982,
        true,
        build,
        "apps/cloudflare/wrangler.staging.jsonc",
    )?;
    let actors = benchmark::local_actors(&client, &ready)?;
    let observed = probes::capture(&client, &actors)?;
    save(".local/cutover/dev-http.json", &observed)?;
    let expected = wire(false)?;
    check_wire(&expected, &observed)?;
    println!(
        "{} development HTTP cases matched the selected expectations",
        expected.len()
    );
    Ok(())
}

pub fn http_only() -> Result<()> {
    verify(&load(CONTRACT)?)?;
    http(false, Path::new(".local/cutover/candidate"))
}

fn comparisons(baseline: &[V], measured: &[V], threshold: f64) -> Result<Vec<V>> {
    ensure!(
        !baseline.is_empty() && baseline.len() == measured.len(),
        "Benchmark block count changed"
    );
    baseline.iter().zip(measured).map(|(before,after)|{
        for field in ["name","requests","concurrency"] {
            ensure!(before[field]==after[field] && !after[field].is_null(), "Workload mismatch on {field} for {}",before["name"]);
        }
        ensure!(before["errors"]==0 && after["errors"]==0, "Failed requests in {}",before["name"]);
        let mut row = json!({"name":after["name"],"requests":after["requests"],"concurrency":after["concurrency"]});
        for key in ["p50Ms","p95Ms","p99Ms","successPerSecond"] {
            let old = before[key].as_f64().context("Missing reference measurement")?;
            let new = after[key].as_f64().context("Missing current measurement")?;
            ensure!(old>0. && new>0., "Invalid {key} measurement");
            let change = (new-old)/old*100.;
            row[key] = json!({"baseline":old,"current":new,"changePercent":change});
            if key=="p95Ms" {
                row["reviewP95"]=json!(change > threshold);
            }
        }
        Ok(row)
    }).collect()
}

pub fn compare(reference: bool) -> Result<()> {
    check::verify()?;
    if !reference {
        run(&[
            "cargo",
            "test",
            "--locked",
            "-p",
            "edaya-tests",
            "-p",
            "edaya-application-tests",
            "--tests",
        ])?;
    }
    let output = Path::new(".local/cutover").join(if reference { "replay" } else { "candidate" });
    http(reference, &output)?;
    // A fresh database keeps registration, sign-out and cache probes out of the timings.
    let base = load(BASELINE)?;
    let client = agent();
    let (_worker, mut actors) = start(reference, &client)?;
    let count = base["samples"].as_u64().context("Missing samples")? as usize;
    let rows = benchmark::measure(&client, &mut actors, false, count, strval(&base["sizes"])?)?;
    save(output.join("benchmark.json"), &json!(rows))?;
    let report = comparisons(
        array(&load(BENCH)?)?,
        &rows,
        base["p95ReviewPercent"]
            .as_f64()
            .context("Missing review threshold")?,
    )?;
    let review = report.iter().filter(|r| r["reviewP95"] == true).count();
    let file = output.join("comparison.json");
    save(&file, &json!(report))?;
    println!(
        "{review} of {} p95 measurements flagged for review in {}",
        rows.len(),
        file.display()
    );
    Ok(())
}

/// Compare the two ten-object builds independently of the frozen Phase 0 gate.
/// Recreate the reference from a Git archive, leaving the working tree alone.
pub fn parity() -> Result<()> {
    const REV: &str = "85eca6513caec93be19ae791cf5736eb80020ba2";
    const CONFIG: &str = "apps/cloudflare/wrangler.staging.jsonc";
    verify(&load(CONTRACT)?)?;
    let out = Path::new(".local/hexagonal");
    fs::create_dir_all(out)?;
    let archive = tempfile::tempdir()?;
    let tar = archive.path().join("reference.tar");
    execute(Command::new("git").args(["archive", REV, "-o"]).arg(&tar))?;
    execute(
        Command::new("tar")
            .arg("-xf")
            .arg(&tar)
            .arg("-C")
            .arg(archive.path()),
    )?;
    // Both builds run with the same candidate fixture bindings. Pin each
    // manifest independently since the archived one has a live route, old
    // identity origins, SMS settings and no maintenance window.
    let archived_config = digest(archive.path().join(CONFIG))?;
    let candidate_config = digest(CONFIG)?;
    ensure!(
        archived_config == "502fec497c0407694608e91230b5ea3567304e36e19ba4cd7822f9115b4bb39e"
            && candidate_config
                == "bd1a5ea757e8d6de4b56d3c93447fa05c9164d810e29a0cefa392c011c3da0af",
        "Review fixture configuration changes before comparing Workers"
    );
    execute(
        Command::new("worker-build")
            .current_dir(archive.path().join(APP))
            .args([
                "--release",
                "--no-opt",
                "--out-dir",
                "../../.local/worker",
                ".",
                "--features",
                "local-fixtures",
                "--locked",
            ]),
    )?;
    // The module paths handed to Miniflare must be inside the repository.
    let reference = tempfile::tempdir_in(out)?;
    for module in ["index.js", "index_bg.wasm"] {
        fs::copy(
            archive.path().join(".local/worker").join(module),
            reference.path().join(module),
        )?;
    }
    build("fixtures")?;
    let behavior = behavior::compare(&[
        ("reference", reference.path()),
        ("miniflare", Path::new(".local/worker")),
    ])?;
    let mut report = json!({
        "reference":REV, "behavior":behavior,
        "referenceConfig":archived_config, "fixtureConfig":candidate_config
    });
    // Provider and failure-injection scenarios evolved after REV. Run each
    // revision's own Node suites with its own fixture configuration. The
    // shared behavior inventory and HTTP probes still use today's harness
    // on both builds, with only the two declared callback differences.
    let dependencies = Path::new(TOOLS).join("node_modules").canonicalize()?;
    std::os::unix::fs::symlink(
        dependencies,
        archive.path().join(TOOLS).join("node_modules"),
    )?;
    for (label, path) in [
        ("before", reference.path()),
        ("after", Path::new(".local/worker")),
    ] {
        let module = path.to_str().context("Invalid build path")?;
        for suite in ["partition", "annual", "dispatch"] {
            let script = format!("{TOOLS}/{suite}-test.mjs");
            if label == "before" {
                execute(
                    Command::new("node")
                        .current_dir(archive.path())
                        .arg(&script),
                )?;
            } else {
                run(&["node", &script, module])?;
            }
        }
        let client = agent();
        let (_bridge, ready) = worker::launch_with(label, 14982, true, module, CONFIG)?;
        let actors = benchmark::local_actors(&client, &ready)?;
        let cases = probes::capture(&client, &actors)?;
        save(out.join(format!("{label}.json")), &cases)?;
        report[label] = json!({"wasm":digest(path.join("index_bg.wasm"))?,"js":digest(path.join("index.js"))?,"cases":hash(serde_json::to_vec(&cases)?)});
        check_wire(&wire(label == "before")?, &cases)?;
    }
    save(out.join("parity.json"), &report)?;
    run(&["node", "tooling/cloudflare/whatsapp-test.mjs"])?;
    run(&["node", "tooling/cloudflare/otp-alarm-overlap-test.mjs"])?;
    println!("Both ten-object Workers passed partition, annual, delivery and HTTP comparisons");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_or_missing_inputs_fail_even_with_no_route_changes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("api.json");
        let pins = json!({"api.json":hash("original")});
        assert!(check_files(dir.path(), &pins).is_err());
        fs::write(&file, "original")?;
        check_files(dir.path(), &pins)?;
        fs::write(&file, "changed")?;
        assert!(check_files(dir.path(), &pins).is_err());
        Ok(())
    }

    #[test]
    fn inventory_is_keyed_by_method_and_path_and_keeps_routing_editable() -> Result<()> {
        let spec = json!({"paths":{"/a":{"get":{},"post":{"operationId":"add"}}}});
        let get = "GET,/a,,Worker,W0,edge,no,other-consumer,,,404";
        let post = "POST,/a,add,School,W4,placement,yes,workflow,example,body.classGroupId,";
        let cases = BTreeMap::from([("GET /a".into(), json!({"status":404}))]);
        let rows = format!("{COLUMNS}\n{get}\n{post}");
        let verify = |s: &str| inventory(&spec, s, &cases);
        let digest = verify(&rows)?;
        assert_eq!(digest, verify(&format!("{COLUMNS}\n{post}\n{get}"))?);
        assert_eq!(digest, verify(&rows.replace("School", "SchoolYear"))?);
        assert_ne!(digest, verify(&rows.replace("classGroupId", "schoolId"))?);
        assert!(verify(&rows.replace("404", "200")).is_err());
        assert!(verify(&rows.replace("add", "different")).is_err());
        assert!(verify(&format!("{rows}\n{post}")).is_err());
        assert!(verify(&format!("{COLUMNS}\n{post}")).is_err());
        Ok(())
    }

    #[test]
    fn http_checks_match_case_set_status_headers_and_body() -> Result<()> {
        let row = json!({"status":200,"headers":{"vary":"Origin"},"bodySha256":"a"});
        let group = json!({"cases":["probe"],"response":row});
        let expected = expectations(&json!([group]))?;
        check_wire(&expected, &json!({"probe":row}))?;
        assert!(expectations(&json!([group, group])).is_err());
        assert!(check_wire(&expected, &json!({})).is_err());
        assert!(check_wire(&expected, &json!({"probe":row, "extra":row})).is_err());
        for field in ["status", "headers", "bodySha256"] {
            let mut changed = row.clone();
            changed[field] = V::Null;
            assert!(check_wire(&expected, &json!({"probe":changed})).is_err());
        }
        Ok(())
    }

    #[test]
    fn compare_matching_successful_workloads_and_flag_latency_changes() -> Result<()> {
        let baseline = [
            json!({"name":"directory","concurrency":1,"requests":20,"errors":0,
            "p50Ms":5,"p95Ms":10,"p99Ms":15,"successPerSecond":120}),
        ];
        let mut measured = baseline.clone();
        measured[0]["p95Ms"] = json!(11);
        assert_eq!(
            comparisons(&baseline, &measured, 10.)?[0]["reviewP95"],
            false
        );
        measured[0]["p95Ms"] = json!(12);
        let report = comparisons(&baseline, &measured, 10.)?;
        assert_eq!(report[0]["p95Ms"]["changePercent"], 20.);
        assert_eq!(report[0]["reviewP95"], true);
        assert!(comparisons(&baseline, &[], 10.).is_err());
        for field in ["name", "concurrency", "requests", "errors"] {
            let mut changed = baseline.clone();
            changed[0][field] = json!(9);
            assert!(comparisons(&baseline, &changed, 10.).is_err());
        }
        Ok(())
    }
}
