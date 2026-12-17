//! The test inventory is shared between reports, including binaries with no hits.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
const BUSINESS: [&str; 5] = [
    "application",
    "core/identity",
    "core/platform",
    "core/school",
    "kernel",
];
const DEST: &str = ".local/coverage";
const ARGS: [&str; 5] = [
    "test",
    "--locked",
    "--workspace",
    "--all-features",
    "--tests",
];
type Lines = BTreeMap<String, BTreeMap<usize, bool>>;

fn tools() -> Result<PathBuf> {
    let version = output(&["rustc", "-vV"])?;
    let field = |key: &str| {
        version
            .lines()
            .find_map(|s| s.strip_prefix(key))
            .context("Missing rustc metadata")
    };
    let host = field("host: ")?;
    let llvm = field("LLVM version: ")?.split('.').next().unwrap();
    let sys = PathBuf::from(output(&["rustc", "--print", "sysroot"])?);
    let mut paths = vec![
        sys.join("lib/rustlib").join(host).join("bin"),
        PathBuf::from(format!("/opt/homebrew/opt/llvm@{llvm}/bin")),
        PathBuf::new(),
    ];
    if let Some(p) = env::var_os("LLVM_TOOLS_DIR") {
        paths.insert(0, p.into())
    }
    for dir in paths {
        if ["llvm-cov", "llvm-profdata"].iter().all(|t| {
            Command::new(dir.join(t))
                .arg("--version")
                .output()
                .is_ok_and(|o| {
                    o.status.success()
                        && String::from_utf8_lossy(&o.stdout).contains(&format!("version {llvm}."))
                })
        }) {
            return Ok(dir);
        }
    }
    bail!("Install matching LLVM tools with rustup component add llvm-tools-preview")
}

fn measurements(dir: &Path, llvm: &Path, bins: &[PathBuf], label: &str) -> Result<Lines> {
    let profile = dir.join(format!("{label}.profdata"));
    let raw = fs::read_dir(dir)?
        .collect::<std::io::Result<Vec<_>>>()?
        .into_iter()
        .map(|f| f.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|s| s.to_string_lossy().starts_with(&format!("{label}-")))
                && p.extension().is_some_and(|e| e == "profraw")
        })
        .collect::<Vec<_>>();
    ensure!(!raw.is_empty(), "No profiles from {label}");
    execute(
        Command::new(llvm.join("llvm-profdata"))
            .args(["merge", "-sparse", "-o"])
            .arg(&profile)
            .args(raw),
    )?;
    let mut export = Command::new(llvm.join("llvm-cov"));
    export
        .args([
            "export",
            "-format=lcov",
            "-skip-functions",
            "-skip-branches",
            "-instr-profile",
        ])
        .arg(profile)
        .arg(&bins[0]);
    for bin in &bins[1..] {
        export.arg("-object").arg(bin);
    }
    let root = fs::canonicalize("crates")?;
    let data = export.arg(&root).stderr(Stdio::inherit()).output()?;
    ensure!(data.status.success(), "llvm-cov failed");
    let mut files = Lines::new();
    let mut current = None;
    for line in data.stdout.as_slice().lines() {
        let line = line?;
        if let Some(file) = line.strip_prefix("SF:") {
            let path = Path::new(file)
                .strip_prefix(&root)?
                .to_string_lossy()
                .replace('\\', "/");
            current = (path.contains("/src/")
                && !path.contains("/tests/")
                && !path.ends_with("/tests.rs"))
            .then(|| files.entry(path).or_default());
        } else if let Some(row) = line.strip_prefix("DA:")
            && let Some(lines) = &mut current
        {
            let mut fields = row.split(',');
            let n = fields.next().context("Missing line")?.parse::<usize>()?;
            let hit = fields.next().context("Missing count")?.parse::<u64>()? > 0;
            *lines.entry(n).or_default() |= hit;
        }
    }
    for (path, rows) in &mut files {
        let src = fs::read_to_string(root.join(path))?;
        for line in test_lines(&src)? {
            rows.remove(&line);
        }
    }
    Ok(files)
}

// In this workspace inline unit tests are top-level, rustfmt-formatted modules.
// A standalone "mod tests;" is followed by production code in some files.
fn test_lines(source: &str) -> Result<BTreeSet<usize>> {
    let mut excluded = BTreeSet::new();
    let mut previous = "";
    let mut inside = false;
    for (i, line) in source.lines().enumerate() {
        if previous == "#[cfg(test)]" && line == "mod tests {" {
            inside = true;
        }
        if inside {
            excluded.insert(i + 1);
        }
        if line == "}" {
            inside = false;
        }
        previous = line;
    }
    ensure!(!inside, "Unterminated test module");
    Ok(excluded)
}

#[derive(Default)]
struct Counts {
    lines: usize,
    all: usize,
    shared: usize,
}
impl Counts {
    fn record(&mut self, a: bool, b: bool) {
        self.lines += 1;
        self.all += usize::from(a);
        self.shared += usize::from(b);
    }
    fn meets_target(&self) -> bool {
        self.lines > 0 && self.all * 10 >= self.lines * 9
    }
    fn value(&self) -> V {
        json!({"lines":self.lines,"covered":self.all,"shared":self.shared,
        "percent":100.0*self.all as f64/self.lines.max(1) as f64,
        "sharedPercent":100.0*self.shared as f64/self.lines.max(1) as f64})
    }
}
fn report(all: Lines, shared: Lines, gate: bool, cases: BTreeSet<String>) -> Result<()> {
    ensure!(
        all.keys().eq(shared.keys()),
        "Coverage file inventories differ"
    );
    let mut totals = BTreeMap::<String, Counts>::new();
    let mut groups = BTreeMap::<String, Counts>::new();
    let mut files = json!({});
    let mut business = Counts::default();
    let mut details = String::new();
    let mut html = String::from(
        "<!doctype html><meta charset=utf-8><title>EDaya coverage</title><style>body{font:16px system-ui;margin:2em}summary{cursor:pointer;padding:.25em}pre{line-height:1.5}span{display:block}table{border-collapse:collapse;margin:1em 0}th,td{text-align:left;padding:.35em 1em;border-bottom:1px solid #bbb}.miss{background:#ffe4df}.native{background:#fff2c5}.shared{background:#d6f7e7}</style><h1>EDaya executable lines</h1><p>Red indicates uncovered lines. Yellow indicates native coverage only. Green indicates shared scenario coverage.</p>",
    );
    for (file, rows) in all {
        let other = &shared[&file];
        ensure!(
            rows.keys().eq(other.keys()),
            "Different line inventories in {file}"
        );
        let (pkg, rel) = file.split_once("/src/").unwrap();
        let mut parts = rel.trim_end_matches(".rs").split('/');
        let section = parts.next().unwrap();
        let group = if matches!(section, "domain" | "services" | "ports") {
            parts.next().unwrap_or(section)
        } else {
            section
        };
        let mut count = Counts::default();
        let mut body = String::new();
        let mut missed = vec![];
        let source = fs::read_to_string(Path::new("crates").join(&file))?;
        for (i, text) in source.lines().enumerate() {
            let n = i + 1;
            let Some(&hit) = rows.get(&n) else { continue };
            let common = other[&n];
            count.record(hit, common);
            totals
                .entry(pkg.to_owned())
                .or_default()
                .record(hit, common);
            groups
                .entry(format!("{pkg}/{group}"))
                .or_default()
                .record(hit, common);
            if BUSINESS.contains(&pkg) {
                business.record(hit, common);
            }
            if !hit {
                missed.push(n);
            }
            let color = if common {
                "shared"
            } else if hit {
                "native"
            } else {
                "miss"
            };
            let escaped = text
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            body.push_str(&format!("<span class={color}>{n:5}  {escaped}</span>"));
        }
        ensure!(count.lines == rows.len(), "Stale coverage map in {file}");
        files[&file] = count.value();
        files[&file]["uncovered"] = json!(missed);
        details.push_str(&format!("<details><summary>{file} — {}/{} covered, {} shared</summary><pre>{body}</pre></details>",count.all,count.lines,count.shared));
    }
    let mut failed = Vec::new();
    html.push_str("<h2>Business crates</h2><p>Each crate must reach 90% across the native suite.</p><table><tr><th>Crate</th><th>All native tests</th><th>Shared scenarios alone</th><th>Gate</th></tr>");
    for name in BUSINESS {
        let c = totals
            .get(name)
            .with_context(|| format!("Missing crate {name}"))?;
        println!(
            "{name:18} {:5}/{:5}  {:6.2}%   shared {:6.2}%",
            c.all,
            c.lines,
            c.value()["percent"].as_f64().unwrap(),
            c.value()["sharedPercent"].as_f64().unwrap()
        );
        html.push_str(&format!(
            "<tr><td>{name}</td><td>{}/{} ({:.2}%)</td><td>{}/{} ({:.2}%)</td><td>{}</td></tr>",
            c.all,
            c.lines,
            c.value()["percent"].as_f64().unwrap(),
            c.shared,
            c.lines,
            c.value()["sharedPercent"].as_f64().unwrap(),
            if c.meets_target() {
                "Passed"
            } else {
                "Below 90%"
            }
        ));
        if !c.meets_target() {
            failed.push(name);
        }
    }
    let export = |rows: BTreeMap<String, Counts>| {
        rows.into_iter()
            .map(|(k, c)| (k, c.value()))
            .collect::<BTreeMap<_, _>>()
    };
    html.push_str("</table><h2>Source files</h2>");
    html.push_str(&details);
    fs::write(Path::new(DEST).join("index.html"), html)?;
    save(
        Path::new(DEST).join("summary.json"),
        &json!({"status":if failed.is_empty(){"passed"}else{"below target"},"sharedCases":cases,"belowTarget":failed,"business":business.value(),"crates":export(totals),"groups":export(groups),"files":files}),
    )?;
    ensure!(
        !gate || failed.is_empty(),
        "Below 90%: {}. See {DEST}/index.html",
        failed.join(", ")
    );
    Ok(())
}

pub fn run(gate: bool) -> Result<()> {
    save(
        Path::new(DEST).join("summary.json"),
        &json!({"status":"incomplete"}),
    )?;
    fs::write(
        Path::new(DEST).join("index.html"),
        "<!doctype html><title>Coverage incomplete</title><p>Coverage did not finish.</p>",
    )?;
    let llvm = tools()?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().canonicalize()?;
    let cargo = |label: &str| {
        let mut cmd = Command::new("cargo");
        cmd.args(ARGS)
            .env("CARGO_TARGET_DIR", "target/coverage")
            .env("CARGO_INCREMENTAL", "0")
            .env("RUSTFLAGS", "-C instrument-coverage")
            .env("CARGO_PROFILE_TEST_DEBUG", "0")
            .env_remove("EDAYA_BEHAVIOR_REPORT")
            .env("EDAYA_BEHAVIOR_DRIVER", "native")
            .env(
                "LLVM_PROFILE_FILE",
                path.join(format!("{label}-%p-%m.profraw")),
            );
        cmd
    };
    let output = cargo("build")
        .args(["--no-run", "--message-format=json-render-diagnostics"])
        .stderr(Stdio::inherit())
        .output()?;
    ensure!(output.status.success(), "Instrumented build failed");
    let mut bins = vec![];
    let mut shared = BTreeMap::new();
    for row in output.stdout.as_slice().lines() {
        let m: V = serde_json::from_str(&row?)?;
        if m["profile"]["test"] == true
            && let Some(exe) = m["executable"].as_str()
        {
            bins.push(PathBuf::from(exe));
            if m["target"]["kind"] == json!(["test"])
                && let Some(name) = m["target"]["name"].as_str()
                && behavior::TARGETS.contains(&name)
            {
                ensure!(
                    shared.insert(name.to_owned(), PathBuf::from(exe)).is_none(),
                    "Duplicate test target {name}"
                );
            }
        }
    }
    // Only the default-feature inventory that passes through the dual-target
    // runner counts. In particular, omit feature-only seed and transport tests.
    let mut measured = BTreeSet::new();
    for (target, executable) in behavior::binaries()? {
        let cases = behavior::inventory(&executable)?;
        measured.extend(cases.iter().map(|name| behavior::case_id(&target, name)));
        let bin = shared.get(&target).context("Missing instrumented target")?;
        ensure!(
            cases.is_subset(&behavior::inventory(bin)?),
            "Missing cases in {target}"
        );
        execute(
            Command::new(bin)
                .arg("--exact")
                .args(cases)
                .env("EDAYA_BEHAVIOR_DRIVER", "native")
                .env_remove("EDAYA_BEHAVIOR_REPORT")
                .env("LLVM_PROFILE_FILE", path.join("shared-%p-%m.profraw")),
        )?;
    }
    execute(&mut cargo("all"))?;
    report(
        measurements(&path, &llvm, &bins, "all")?,
        measurements(&path, &llvm, &bins, "shared")?,
        gate,
        measured,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inline_test_exclusion_preserves_following_production_functions() {
        let s = "#[cfg(test)]\nmod tests;\nfn before() {}\n#[cfg(test)]\nmod tests {\n    fn test() {}\n}\nfn after() {}";
        assert_eq!(test_lines(s).unwrap(), BTreeSet::from([5, 6, 7]));
    }
    #[test]
    fn thresholds_use_actual_counts_and_reject_empty_reports() {
        let mut c = Counts::default();
        assert!(!c.meets_target());
        for i in 0..10 {
            c.record(i > 0, false);
        }
        assert!(c.meets_target());
        c.record(false, false);
        assert!(!c.meets_target());
    }
}
