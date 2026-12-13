"""Assemble one Worker per run and publish only the verified modules."""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time
import urllib.request

from staging import ADMIN, FCM, NEW, SHARED, config, require, settings, validate

RELEASE = Path(".release")
MODULES = RELEASE / "modules"
WRANGLER = "./node_modules/.bin/wrangler"
DEPLOY = [WRANGLER, "deploy", "--config", str(RELEASE / "wrangler.json"), "--no-bundle"]
CONTRACT = Path("compatibility/openapi.json")


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def save(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data, sort_keys=True, indent=2) + "\n")


def identity():
    sha = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    return dict(sourceCommit=sha, environment=os.environ["CI_TARGET"],
                runId=os.getenv("GITHUB_RUN_ID", "local"),
                attempt=os.getenv("GITHUB_RUN_ATTEMPT", "1"))


def release_config(target):
    config(target)
    cfg = settings(Path(f"wrangler.{target}.jsonc"))
    del cfg["build"]
    cfg.update(main="modules/index.js", find_additional_modules=True)
    return cfg


def module_names(folder, target):
    script = (folder / "index.js").read_text()
    imports = re.findall(r'''["']\./([\w-]+\.wasm)["']''', script)
    require(len(imports) == 1, "Expected one local Wasm import")
    wasm = (folder / imports[0]).read_bytes()
    for marker in ("EDAYA_SCHOOL_FIXTURES", "TEST_TRANSPORT", "https://fixture.internal/"):
        require(marker not in script and marker.encode() not in wasm, "Test fixture in release")
    require(("DemoSeed" in script) == (target == "staging"), "Wrong seed entrypoint")
    if target == "production":
        for marker in (b"edaya.internal/demo", b"demo_seeds", b"DemoSeed"):
            require(marker not in wasm, "Staging seed code in production")
    return ("index.js", imports[0])


def manifest():
    target = os.environ["CI_TARGET"]
    names = module_names(MODULES, target)
    cfg = RELEASE / "wrangler.json"
    require(json.loads(cfg.read_text()) == release_config(target), "Worker configuration mismatch")
    files = [cfg, *(MODULES / name for name in names)]
    actual = set(RELEASE.rglob("*"))
    require(not any(p.is_symlink() for p in actual)
            and actual - {MODULES, RELEASE / "manifest.json"} == set(files),
            "Unexpected files in release")
    return {**identity(), "contract": digest(CONTRACT),
            "wrangler": settings(Path("package.json"))["devDependencies"]["wrangler"],
            "files": {str(p.relative_to(RELEASE)): digest(p) for p in files}}


def verify():
    require(json.loads((RELEASE / "manifest.json").read_text()) == manifest(),
            "Candidate hash, revision, target or run mismatch")
    return digest(RELEASE / "manifest.json")


def dry_run():
    verify()
    with tempfile.TemporaryDirectory() as out:
        subprocess.run([*DEPLOY, "--dry-run", "--outdir", out], check=True)
        for path in MODULES.iterdir():
            require(digest(Path(out) / path.name) == digest(path), "Wrangler changed a module")


def build():
    target = os.environ["CI_TARGET"]
    cfg = release_config(target)
    with tempfile.TemporaryDirectory() as out:
        subprocess.run([WRANGLER, "deploy", "--dry-run", "--config",
                        f"wrangler.{target}.jsonc", "--outdir", out], check=True)
        names = module_names(Path(out), target)
        if MODULES.exists():
            shutil.rmtree(MODULES)
        MODULES.mkdir(parents=True)
        for name in names:
            shutil.copyfile(Path(out) / name, MODULES / name)
    save(RELEASE / "wrangler.json", cfg)
    save(RELEASE / "manifest.json", manifest())
    dry_run()


def smoke(origin, web):
    # The first custom domain can take several minutes to obtain its certificate.
    for retry in range(25):
        try:
            for route, key in [("/reference", "service"), ("/auth/edaya/methods", "methods"),
                               ("/.well-known/jwks.json", "keys")]:
                request = urllib.request.Request(origin + route, headers={"Origin": web})
                with urllib.request.urlopen(request, timeout=10) as response:
                    if (response.url != request.full_url or not json.load(response).get(key)
                            or response.headers.get("Access-Control-Allow-Origin") != web):
                        raise ValueError("Unexpected response or CORS policy")
            print("Verified reference, authentication methods, public keys and browser origin")
            return
        except (OSError, ValueError):
            if retry == 24:
                raise
            time.sleep(10)


def deploy():
    verify()
    target = os.environ["CI_TARGET"]
    require(os.environ.get("GITHUB_REF") == ("refs/heads/main" if target == "production"
                                            else "refs/heads/staging"),
            "Release branch does not match the target")
    require(os.getenv("CLOUDFLARE_ACCOUNT_ID") and os.getenv("CLOUDFLARE_API_TOKEN"),
            "Configure CLOUDFLARE_ACCOUNT_ID and CLOUDFLARE_API_TOKEN on the GitHub environment")
    values = config(target)
    args = [*DEPLOY, "--message", "EDaya Rust " + identity()["sourceCommit"]]
    provisioning = os.environ.pop("EDAYA_WORKER_SECRETS", "")
    with tempfile.TemporaryDirectory() as tmp:
        if provisioning:
            try:
                private = json.loads(provisioning)
                validate(values, private)
            except (TypeError, KeyError, ValueError, AttributeError, SystemExit):
                raise SystemExit("Invalid EDAYA_WORKER_SECRETS for the selected target") from None
            path = Path(tmp) / "secrets.json"
            path.touch(mode=0o600)
            path.write_text(provisioning)
            args.extend(["--secrets-file", str(path)])
        else:
            # Existing secrets stay on Cloudflare. Never export their values to Actions.
            result = subprocess.run([WRANGLER, "secret", "list", "--format", "json",
                                     "--config", str(RELEASE / "wrangler.json")],
                                    capture_output=True, text=True)
            require(result.returncode == 0, "Cannot read existing secret names. For a first "
                    "deployment provision EDAYA_WORKER_SECRETS in this GitHub environment.")
            names = {s["name"] for s in json.loads(result.stdout)}
            require(SHARED | NEW | {ADMIN, FCM} <= names, "Missing required Worker secrets")
        subprocess.run(args, check=True)
    smoke(values["EDAYA_PUBLIC_ORIGIN"], values["WEBAPP_ORIGIN"])
