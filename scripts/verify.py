"""Check the entire pinned contract and keep SDK dependencies at the edges."""
from pathlib import Path
import argparse
import hashlib
import json
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
CONTRACT = ROOT / "compatibility"
baseline = json.loads((CONTRACT / "baseline.json").read_text())


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def check_layers():
    allowed = {
        "edaya-domain": {"chrono", "serde", "unicode-normalization", "unicode-segmentation",
                         "chrono-tz", "serde_json", "icu_collator", "icu_locale_core"},
        "edaya-authorization": {"edaya-domain"},
        "edaya-application": {"edaya-domain", "edaya-authorization", "chrono", "serde_json"},
        "edaya-http": {"edaya-domain", "edaya-application", "chrono", "serde",
                       "serde_json", "ring", "png", "base64", "percent-encoding"},
        "edaya-sqlite": {"edaya-identity", "edaya-domain", "edaya-application", "serde", "serde_json",
                         "sha2", "uuid", "chrono"},
        "edaya-identity": {"serde", "serde_json", "chrono", "ring", "base64", "data-encoding", "percent-encoding"},
        "edaya-formats": {"serde_json", "chrono", "base64", "zip", "roxmltree"},
        "edaya-backend-rust": {"scraper", "ring", "edaya-formats", "edaya-identity", "base64", "wasm-bindgen-futures",
                              "edaya-domain", "edaya-application", "edaya-http",
                              "edaya-sqlite", "worker", "chrono", "futures-util",
                              "wasm-bindgen", "serde", "serde_json"},
    }
    packages = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"
    ], cwd=ROOT))["packages"]
    require({p["name"] for p in packages} == set(allowed), "Unclassified workspace package")
    for pkg in packages:
        deps = {d["name"] for d in pkg["dependencies"] if d["kind"] != "dev"}
        forbidden = deps - allowed[pkg["name"]]
        require(not forbidden, f"Forbidden dependencies of {pkg['name']}: {forbidden}")
    print("Cargo dependency boundaries verified")


def siblings():
    for repo, rev in baseline["commits"].items():
        current = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT.parent / repo)
        require(current.decode().strip() == rev, f"{repo} checkout differs from pinned dev revision")
        status = subprocess.check_output(["git", "status", "--porcelain", "--untracked-files=no"], cwd=ROOT.parent / repo)
        require(not status, f"{repo} has tracked edits. Use a clean baseline checkout.")
        if repo == "edaya_backend":
            committed = subprocess.check_output(["git", "show", rev + ":package/api-client/src/openapi.json"], cwd=ROOT.parent / repo)
            require(committed == schema, "Schema differs from pinned dev commit")
            continue
        folder = ROOT.parent / repo / ".generated"
        manifest = json.loads((folder / "client.json").read_bytes())
        require(manifest["schemaFingerprint"] == baseline["schemaSha256"], f"{repo} bindings are stale")
        for name, checksum in manifest["artifacts"].items():
            candidates = [folder / "api-client" / name] if repo == "edaya_frontend" else (ROOT.parent / repo / "packages").glob("*/lib/**/" + name)
            require(any(f.is_file() and hashlib.sha256(f.read_bytes()).hexdigest() == checksum for f in candidates), "Changed generated artifact: " + name)
    print("Pinned checkouts and generated client artifacts verified")


parser = argparse.ArgumentParser()
parser.add_argument("--siblings", action="store_true")
args = parser.parse_args()
schema = (CONTRACT / "openapi.json").read_bytes()
require(hashlib.sha256(schema).hexdigest() == baseline["schemaSha256"], "Unreviewed contract drift")
spec = json.loads(schema)
require(hashlib.sha256((CONTRACT / "onboarding.json").read_bytes()).hexdigest() == baseline["onboardingSha256"],
        "Onboarding dataset or role grants differ from the pinned version")
require(hashlib.sha256((CONTRACT / "document-templates.json").read_bytes()).hexdigest() == baseline["documentTemplatesSha256"],
        "Document templates differ from the pinned catalog")
require(hashlib.sha256((CONTRACT / "permission-presets.json").read_bytes()).hexdigest() == baseline["permissionPresetsSha256"],
        "Staff permission presets differ from the pinned catalog")
require(hashlib.sha256((CONTRACT / "document-labels.json").read_bytes()).hexdigest() == baseline["documentLabelsSha256"],
        "Unreviewed document catalog drift")
require(hashlib.sha256((CONTRACT / "import-templates.json").read_bytes()).hexdigest() == baseline["importTemplatesSha256"],
        "Import templates differ from the pinned catalog")
catalog = (CONTRACT / "permissions.json").read_bytes()
require(hashlib.sha256(catalog).hexdigest() == baseline["permissionCatalogSha256"],
        "Permission catalog has changed from the pinned service")
permissions = [entry["permission"] for entry in json.loads(catalog)["items"]]
owner = [f"{entry['permission']} {entry['minimumAssurance']}" for entry in json.loads(catalog)["items"]
         if entry["scopePolicy"]["mode"] != "platform"]
require((CONTRACT / "owner-grants.txt").read_text().splitlines() == owner,
        "Owner grants differ from the pinned school catalog")
expected = spec["components"]["schemas"]["PermissionCatalogEntry"]["properties"]["permission"]["enum"]
require(len(permissions) == len(set(permissions)) and set(permissions) == set(expected),
        "Permission catalog differs from the pinned contract")
ops = {(method, path) for path, data in spec["paths"].items()
       for method in data if method in {"get", "put", "post", "patch", "delete", "options", "head", "trace"}}
print(f"Verified {len(ops)} baseline HTTP operations")
refs = json.loads((CONTRACT / "client-references.json").read_bytes())
require(set(refs) == {f"{method.upper()} {path}" for method, path in ops},
        "Client index differs from baseline operations")
workflows = json.loads((CONTRACT / "workflows.json").read_text())
exercised = set()
for workflow, details in workflows.items():
    require(details["tests"] and details["operations"], f"Empty workflow {workflow}")
    for test in details["tests"]:
        require((ROOT / test).is_file(), f"{workflow} has missing test {test}")
    for op in details["operations"]:
        method, path = op.split(" ", 1)
        require((method.lower(), path) in ops, f"Operation outside baseline: {op}")
        exercised.add(op)
print(f"Client scenarios track {len(exercised)} operations across {len(workflows)} workflows")
review = json.loads((CONTRACT / "operation-review.json").read_bytes())
classified = set()
for label, group in review.items():
    require(group["evidence"] and group["operations"], f"Empty review {label}")
    for op in group["operations"]:
        require(op in refs and op not in exercised | classified, f"Incorrect classification for {op}")
        if group["classification"] == "expected-rejection":
            require(refs[op] and group["code"] in (ROOT / group["test"]).read_text(),
                    f"No verified rejection case for {op}")
        else:
            require(not refs[op], f"Client call found for {op}. Add a workflow test.")
        classified.add(op)
require(classified | exercised == set(refs), "Incomplete operation review")
print(f"Reviewed {len(classified)} remaining operations including expected rejections")
delegated = {op for op in exercised if op.split(" ")[1].startswith("/auth/edaya/")}
shared = {op for op in exercised if op.split(" ")[1].startswith("/public/invitation-claims/")}
status = (CONTRACT / "STATUS.md").read_text()
require(f"{len(exercised - delegated - shared)} operations implemented in Rust" in status
        and f"{len(delegated)} generated account operations" in status
        and f"{len(shared)} invitation claim operations" in status,
        "Update STATUS.md to match the tested Rust and account service operations")
check_layers()
if args.siblings:
    siblings()
    subprocess.run([sys.executable, str(ROOT / "scripts/clients.py")], check=True)
