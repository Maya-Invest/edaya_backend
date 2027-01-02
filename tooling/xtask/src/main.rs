#![forbid(unsafe_code)]
use anyhow::{Context, Result, bail, ensure};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
mod behavior;
mod benchmark;
mod check;
mod ci;
mod coverage;
mod cutover;
mod provision;
mod release;
mod seed;
mod smoke;
mod worker;

const APP: &str = "apps/cloudflare";
const TOOLS: &str = "tooling/cloudflare";
const WRANGLER: &str = "tooling/cloudflare/node_modules/.bin/wrangler";
const CONTRACT: &str = "contracts/openapi.json";
fn load(p: impl AsRef<Path>) -> Result<V> {
    let p = p.as_ref();
    let raw = fs::read_to_string(p).with_context(|| format!("Read {}", p.display()))?;
    serde_json::from_str(
        &raw.lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .with_context(|| format!("Invalid JSON in {}", p.display()))
}
fn save(path: impl AsRef<Path>, v: &V) -> Result<()> {
    let p = path.as_ref();
    fs::create_dir_all(p.parent().unwrap())?;
    fs::write(p, serde_json::to_string_pretty(v)? + "\n")?;
    Ok(())
}
fn array(x: &V) -> Result<&[V]> {
    Ok(x.as_array().context("Expected array")?)
}
fn strval(x: &V) -> Result<&str> {
    x.as_str().context("Expected string")
}
fn hash(x: impl AsRef<[u8]>) -> String {
    hex::encode(Sha256::digest(x))
}
fn digest(p: impl AsRef<Path>) -> Result<String> {
    Ok(hash(fs::read(p)?))
}
fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    SystemRandom::new().fill(&mut b).expect("OS random source");
    b
}
fn secret() -> String {
    URL_SAFE_NO_PAD.encode(random::<48>())
}
fn execute(cmd: &mut Command) -> Result<()> {
    let status = cmd
        .status()
        .with_context(|| format!("Failed to start {:?}", cmd.get_program()))?;
    ensure!(
        status.success(),
        "{:?} exited with {status}",
        cmd.get_program()
    );
    Ok(())
}
fn run(args: &[&str]) -> Result<()> {
    execute(Command::new(args[0]).args(&args[1..]))
}
fn output(args: &[&str]) -> Result<String> {
    let out = Command::new(args[0]).args(&args[1..]).output()?;
    ensure!(out.status.success(), "{} failed", args[0]);
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}
fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(Duration::from_secs(20))
        .build()
}
fn response(result: Result<ureq::Response, ureq::Error>) -> Result<ureq::Response> {
    match result {
        Ok(r) | Err(ureq::Error::Status(_, r)) => Ok(r),
        Err(e) => Err(e.into()),
    }
}
fn run_worker_build(cmd: &mut Command) -> Result<()> {
    // Rust embeds source locations in Wasm. Keep the checkout name out of the
    // module without exempting any paths from the legacy backend check.
    // Use the same flags for fixtures and releases so Cargo can reuse dependencies.
    let mut flags = env::var_os("CARGO_ENCODED_RUSTFLAGS").unwrap_or_else(|| {
        env::var("RUSTFLAGS")
            .unwrap_or_default()
            .split_ascii_whitespace()
            .collect::<Vec<_>>()
            .join("\x1f")
            .into()
    });
    if !flags.is_empty() {
        flags.push("\x1f");
    }
    flags.push("--remap-path-prefix=");
    flags.push(env::current_dir()?);
    flags.push("=.");
    execute(cmd.current_dir(APP).env("CARGO_ENCODED_RUSTFLAGS", flags))
}
fn build(target: &str) -> Result<()> {
    match target {
        "fixtures" => run_worker_build(Command::new("worker-build").args([
            "--release",
            "--no-opt",
            "--out-dir",
            "../../.local/worker",
            ".",
            "--features",
            "local-fixtures",
            "--locked",
        ])),
        "production" | "staging" => release::build(target),
        _ => bail!("Expected fixtures, production or staging"),
    }
}
const USAGE: &str = "cargo xtask <command>
  check
  behavior
  coverage [--report-only]
  verify
  cutover [--http-only|--reference|--dev|--parity]
  build <fixtures|production|staging>
  serve [--label NAME] [--port PORT] [--demo] [--reuse-build]
  seed local
  seed staging [verify|reset --confirm edaya-staging-api]
  staging <config|check|prepare|dry-run|verify>
  benchmark [--reuse-build|--staging|--do-profile|--do-storage STUDENTS YEARS|--imports]
  smoke <staging|production>
  ci <stage>
  plan <staging|production>
  provision <staging|production> --dry-run INVENTORY.json
  deploy <staging|production>";

fn main() -> Result<()> {
    // Cargo can reuse the binary across checkouts sharing a target directory.
    // Resolve the workspace that invoked it before reading configs or writing artifacts.
    let manifest =
        env::var_os("CARGO_MANIFEST_DIR").unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
    env::set_current_dir(Path::new(&manifest).join("../.."))?;
    let args: Vec<_> = env::args().skip(1).collect();
    let a: Vec<_> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["check"] => ci::check(),
        ["coverage"] => coverage::run(true),
        ["coverage", "--report-only"] => coverage::run(false),
        ["behavior"] => {
            build("fixtures")?;
            behavior::candidate()
        }
        ["verify"] => check::verify(),
        ["cutover"] => cutover::compare(false),
        ["cutover", "--parity"] => cutover::parity(),
        ["cutover", "--dev"] => cutover::dev(),
        ["cutover", "--http-only"] => cutover::http_only(),
        ["cutover", "--reference"] => cutover::compare(true),
        ["build", target] => build(target),
        ["serve", args @ ..] => worker::serve(args),
        ["seed", "local"] => worker::serve(&["--demo", "--label", "local-demo", "--port", "9999"]),
        ["seed", "staging", args @ ..] => seed::remote(args),
        ["staging", mode] => seed::staging(mode),
        ["ci", stage] => ci::stage(stage),
        ["plan", target] => provision::plan(target),
        ["provision", target, "--dry-run", path] => provision::preview(target, path),
        ["deploy", target] => {
            ensure!(env::var("CI_TARGET")? == *target, "Target mismatch");
            ci::stage("deploy")
        }
        ["benchmark", args @ ..] => benchmark::run_bench(args),
        ["smoke", target] => smoke::run_smoke(target),
        [] | ["--help" | "-h" | "help"] => {
            println!("{USAGE}");
            Ok(())
        }
        _ => bail!("{USAGE}"),
    }
}
