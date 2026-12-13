"""Offline staging configuration and secret preparation. Never echoes values."""
import base64
import json
import os
from pathlib import Path
import secrets
import stat
import sys

ROOT = Path(__file__).resolve().parents[1]
LOCAL = ROOT / ".local/staging"
SOURCE = LOCAL / "inputs"
PRIVATE = LOCAL / "secrets.json"
SHARED = {
    "R2_ACCESS_KEY_ID", "R2_SECRET_ACCESS_KEY", "AFRICAS_TALKING_API_KEY",
    "BETTER_AUTH_SECRET", "WHATSAPP_ACCESS_TOKEN", "WHATSAPP_WEBHOOK_VERIFY_TOKEN",
    "WHATSAPP_APP_SECRET", "ACCOUNT_SECURITY_KEYS",
}
NEW = {"EDAYA_FILE_SECRET", "EDAYA_INVITATION_SECRET"}
FCM = "FCM_SERVICE_ACCOUNT_JSON"
ADMIN = "PLATFORM_BOOTSTRAP_EMAILS"
URL = "https://staging.api-rs.edayaplus.com"


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def settings(path):
    return json.loads("\n".join(line for line in path.read_text().splitlines()
                                if not line.lstrip().startswith("//")))


def config(target="staging"):
    require(target in ("staging", "production"), "Unknown Worker target")
    cfg = settings(ROOT / f"wrangler.{target}.jsonc")
    staging = target == "staging"
    url = URL if staging else "https://api-rs.edayaplus.com"
    bucket = f"edaya-{target}"
    require(cfg["name"] == f"edaya-{target}-rs" and cfg["routes"] == [
        {"pattern": url[8:], "custom_domain": True}], "Unexpected Worker or route")
    command = "bun run staging:build" if staging else "worker-build --release --no-opt . --locked"
    require(not cfg["workers_dev"] and not cfg["preview_urls"] and
            cfg["build"] == {"command": command} and
            cfg["main"] == ("staging/index.js" if staging else "build/index.js"),
            "Unexpected release entrypoint or build")
    if staging:
        require(settings(ROOT / "package.json")["scripts"]["staging:build"] ==
                "worker-build --release --no-opt . --features staging-seed --locked",
                "Staging must only enable the staging-seed feature")
    else:
        require("staging" not in json.dumps(cfg), "Staging settings in production")
    require(not set(cfg).intersection({"services", "hyperdrive", "queues", "d1_databases", "kv_namespaces"}),
            "Only standalone bindings are allowed")
    objects = {"IDENTITY_DB": "Identity", "PLATFORM": "Platform", "SCHOOLS": "School"}
    require({b["name"]: b["class_name"] for b in cfg["durable_objects"]["bindings"]} == objects and
            set(cfg["migrations"][0]["new_sqlite_classes"]) == set(objects.values()), "Wrong DO bindings")
    require(cfg["r2_buckets"] == [{"binding": "FILES", "bucket_name": bucket}] and
            cfg["browser"] == {"binding": "BROWSER"} and cfg["send_email"] == [{"name":"EMAIL"}],
            "Unexpected staging storage, renderer or email binding")
    values = cfg["vars"]
    require(not set(values).intersection(SHARED | NEW | {FCM, ADMIN, "EDAYA_ACCOUNT_IMPORT", "EDAYA_JWKS"}),
            "Private settings, trust overrides and snapshot pins must stay out of the public config")
    require(all(values[key] == url for key in ("EDAYA_ISSUER","EDAYA_AUDIENCE","API_ORIGIN","EDAYA_PUBLIC_ORIGIN"))
            and values["EDAYA_ORIGINS"] == values["TRUSTED_ORIGINS"], "Check client origins")
    require(values["R2_BUCKET_NAME"] == bucket and values["AUTH_TERMS_MODE"] == "live"
            and values["OTP_SMS_ENABLED"] == "false", "Worker policy mismatch")
    print("Verified standalone Worker, domain, SQLite objects, R2 and provider bindings")
    return values


def validate(values, private):
    require(set(private) == SHARED | NEW | {FCM, ADMIN}, "Wrong set of staging secrets")
    require(all(isinstance(v,str) and v.strip() for v in private.values()), "Missing credential")
    require(all(len(private[k]) >= 32 for k in NEW | {"BETTER_AUTH_SECRET"}), "Signing secret too short")
    keys = json.loads(private["ACCOUNT_SECURITY_KEYS"])
    require(len(base64.b64decode(keys[values["ACCOUNT_SECURITY_KEY_VERSION"]], validate=True)) == 32,
            "Invalid active account key")
    service = json.loads(private[FCM])
    require(service["type"] == "service_account" and service["client_email"] and service["project_id"]
            and "BEGIN PRIVATE KEY" in service["private_key"], "Invalid FCM service account")
    require(all("@" in s for s in private[ADMIN].split(",")), "Invalid bootstrap email setting")


def read_inputs(values):
    reference = settings(Path(os.getenv("EDAYA_STAGING_CONFIG", SOURCE / "config.staging.jsonc")))
    reference["SMS_ROUTES"] = json.dumps(reference.pop("sms_routes"), separators=(",", ":"))
    emails = reference.pop(ADMIN)
    reference["API_ORIGIN"] = URL
    require(all(values.get(k) == v for k, v in reference.items()), "Staging settings have drifted")
    inputs = json.loads(Path(os.getenv("EDAYA_STAGING_SECRETS", SOURCE / "secrets.staging.json")).read_text())
    result = {key: inputs[key] for key in SHARED}
    result[ADMIN] = emails
    if os.getenv("EDAYA_FCM_FILE"):
        result[FCM] = Path(os.environ["EDAYA_FCM_FILE"]).read_text().strip()
    elif FCM in inputs:
        result[FCM] = inputs[FCM]
    else:
        raw = next(line.split("=",1)[1].strip() for line in (SOURCE / ".env").read_text().splitlines()
                   if line.startswith(FCM + "="))
        if raw.startswith("'") and raw.endswith("'"):
            raw = raw[1:-1]
        elif raw.startswith('"'):
            raw = json.loads(raw)
        result[FCM] = raw
    return result


def main():
    mode = sys.argv[1]
    values = config()
    if mode == "config":
        return
    require(mode in {"check","prepare"}, "Use config, check or prepare")
    if PRIVATE.exists():
        require(not PRIVATE.is_symlink() and stat.S_IMODE(PRIVATE.stat().st_mode) == 0o600,
                "Protect .local/staging/secrets.json with mode 0600")
        private = json.loads(PRIVATE.read_text())
        validate(values,private)
        if mode == "prepare":
            require(all(private[k] == v for k,v in read_inputs(values).items()),
                    "Prepared inputs differ from staging. Resolve the drift before release.")
    else:
        private = read_inputs(values)
        private.update({k: secrets.token_urlsafe(48) for k in NEW})
        validate(values,private)
        if mode == "prepare":
            os.umask(0o077)
            LOCAL.mkdir(parents=True,mode=0o700,exist_ok=True)
            require(not LOCAL.is_symlink() and LOCAL.resolve().is_relative_to(ROOT), "Unsafe output path")
            with PRIVATE.open("x") as handle:
                json.dump(private,handle)
            print("Created private provisioning input in .local/staging/secrets.json (0600)")
    print("Validated eight staging credentials, FCM, operator allowlist and two Rust-only signing keys")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, StopIteration, TypeError, IndexError):
        sys.exit("Staging check failed. Check local input paths, JSON and required credential names.")
