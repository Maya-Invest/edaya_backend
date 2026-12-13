"""Local and GitHub Actions entrypoints for the standalone Rust backend."""
import json
import os
from pathlib import Path
import subprocess
import sys
import time

import release
from release import CONTRACT, RELEASE, digest, identity, require, save

EVIDENCE = Path(".ci-evidence")
STAGES = ("quality", "unit", "build", "integration-services",
          "integration-adapters-http", "integration-seed-native")


def run(*args):
    print("+", *args, flush=True)
    subprocess.run(args, check=True)


def quality():
    run("python3", "scripts/verify.py")
    for target in ("production", "staging"):
        release.release_config(target)
    run("cargo", "fmt", "--all", "--check")
    run("cargo", "clippy", "--workspace", "--locked", "--all-targets", "--", "-D", "warnings")
    run("cargo", "clippy", "--workspace", "--locked", "--target", "wasm32-unknown-unknown",
        "--all-features", "--", "-D", "warnings")


def unit():
    run("cargo", "test", "--workspace", "--locked", "--lib")
    run("cargo", "test", "--workspace", "--locked", "--doc")
    run("bun", "run", "benchmark:test")
    run("python3", "-m", "unittest", "discover", "-s", "scripts", "-p", "test_ci.py")


def contract_changes():
    base = os.getenv("COMPATIBILITY_BASE_SHA")
    if not base or set(base) == {"0"}:
        return
    result = subprocess.run(["git", "show", f"{base}:{CONTRACT}"], capture_output=True)
    if result.returncode:
        print("No contract at the baseline commit")
        return

    def operations(document):
        return {f"{method.upper()} {path}" for path, methods in document["paths"].items()
                for method in methods if method in ("get", "put", "post", "patch", "delete")}

    old = operations(json.loads(result.stdout))
    new = operations(json.loads(CONTRACT.read_text()))
    save(EVIDENCE / "contract-changes.json", dict(baseline=base, added=sorted(new - old),
                                                 removed=sorted(old - new)))


def integration(group):
    if group == "integration-services":
        run("cargo", "test", "--workspace", "--locked", "--test", "*")
    elif group == "integration-adapters-http":
        contract_changes()
        target = os.environ["CI_TARGET"]
        run("bun", "--no-env-file", f"tests/{target}.mjs", "--release")
    elif group == "integration-seed-native":
        run("bun", "run", "staging:accounts:dry-run")
        run("cargo", "test", "--locked", "--features", "staging-seed",
            "--test", "sqlite", "staging_demo_reset_is_scoped_to_marked_schools", "--", "--exact")
        run("cargo", "test", "--locked", "--features", "local-fixtures",
            "--test", "sqlite", "standalone_client_history_initializes_both_schools", "--", "--exact")
        run("cargo", "test", "--locked", "--features", "local-fixtures",
            "--test", "standalone_identity")
    else:
        raise SystemExit("Unknown integration group")


def run_stage(stage):
    status = "failure"
    start = time.monotonic()
    evidence = {**identity(), "stage": stage}
    try:
        if stage == "quality":
            quality()
        elif stage == "unit":
            unit()
        elif stage == "build":
            release.build()
            evidence["manifest"] = release.verify()
        else:
            evidence["manifest"] = release.verify()
            integration(stage)
            require(evidence["manifest"] == release.verify(), "Integration modified the release")
        status = "success"
    finally:
        evidence.update(status=status, seconds=round(time.monotonic() - start, 3))
        save(EVIDENCE / "stages" / (stage + ".json"), evidence)
        if os.getenv("GITHUB_STEP_SUMMARY"):
            with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as summary:
                print(f"{stage} {status} in {evidence['seconds']}s", file=summary)


def qualification():
    expected = identity()
    manifest = release.verify()
    stages = {}
    for stage in STAGES:
        files = list((EVIDENCE / "stages").rglob(stage + ".json"))
        require(len(files) == 1, f"Expected exactly one receipt for {stage}")
        receipt = json.loads(files[0].read_text())
        match = {**expected, "stage": stage, "status": "success"}
        if stage not in ("quality", "unit"):
            match["manifest"] = manifest
        require(match.items() <= receipt.items(), f"Invalid or unsuccessful receipt for {stage}")
        stages[stage] = digest(files[0])
    return {**expected, "manifest": manifest, "stages": stages}


def migration():
    record = EVIDENCE / "qualification.json"
    require(qualification() == json.loads(record.read_text()), "Qualification mismatch")
    cfg = json.loads((RELEASE / "wrangler.json").read_text())
    return {**identity(), "qualification": digest(record), "migrations": cfg["migrations"]}


def maintenance():
    operation = os.environ["MAINTENANCE_OPERATION"]
    dry = os.environ["MAINTENANCE_DRY_RUN"]
    require(operation in ("reset-reseed", "recover") and dry in ("true", "false"),
            "Invalid maintenance request")
    require(os.environ["CI_TARGET"] == "staging", "Staging only")
    release.config("staging")
    result = dict(**identity(), operation=operation, dryRun=dry == "true", status="failure")
    try:
        if dry == "true":
            run("node", "--input-type=module", "-e",
                "import {validateTarget} from './scripts/seed.mjs'; validateTarget()")
            print("Dry run. No account or school data was accessed.")
        else:
            require(os.environ.get("GITHUB_REF") == "refs/heads/staging",
                    "Run maintenance from the staging branch")
            require(os.getenv("MAINTENANCE_CONFIRMATION") == "STAGING MAINTENANCE",
                    "Type STAGING MAINTENANCE to apply changes")
            require(os.getenv("CLOUDFLARE_API_TOKEN") and os.getenv("CLOUDFLARE_ACCOUNT_ID"),
                    "Missing staging Cloudflare credentials")
            # Keep the mapping in memory, outside caches and artifacts.
            require(os.getenv("EDAYA_STAGING_DEMO"), "Missing EDAYA_STAGING_DEMO")
            if operation == "recover":
                run("node", "scripts/seed.mjs", "seed")
            else:
                run("node", "scripts/seed.mjs", "reset", "--confirm", "edaya-staging-rs")
            run("node", "scripts/seed.mjs", "verify")
        result["status"] = "success"
    finally:
        save(EVIDENCE / "maintenance.json", result)


def main(command):
    require(os.environ.get("CI_TARGET") in ("production", "staging"), "Set CI_TARGET")
    if command in STAGES:
        run_stage(command)
    elif command == "finalize":
        save(EVIDENCE / "qualification.json", qualification())
    elif command == "migration":
        record = migration()
        # Wrangler applies class migrations on publish. SQLite DDL runs on object wake.
        run("cargo", "test", "--locked", "--test", "migrations")
        release.dry_run()
        save(EVIDENCE / "migration.json", record)
    elif command == "deploy":
        require(json.loads((EVIDENCE / "migration.json").read_text()) == migration(),
                "Missing or mismatched migration receipt")
        release.deploy()
        save(EVIDENCE / "deployment.json", migration())
    elif command == "maintenance":
        maintenance()
    elif command == "qualify":
        for stage in STAGES:
            run_stage(stage)
        main("finalize")
    else:
        raise SystemExit("Unknown CI command")


if __name__ == "__main__":
    main(sys.argv[1])
