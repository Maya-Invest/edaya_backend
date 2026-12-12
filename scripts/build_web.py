"""Build the pinned web UIs in an ignored staging directory for local browser tests."""
import argparse
import json
import os
from pathlib import Path
import subprocess

root = Path(__file__).resolve().parents[1]
web = root.parent / "edaya_frontend"
rev = json.loads((root / "compatibility/baseline.json").read_text())["commits"]["edaya_frontend"]
parser = argparse.ArgumentParser()
parser.add_argument("--staff", action="store_true")
args = parser.parse_args()
app = "apps/webapp" if args.staff else "apps/webadmin"
source = web / app
kind = "staff" if args.staff else "admin"
subprocess.run(["python3", "scripts/verify.py", "--siblings"], cwd=root, check=True)
tracked = subprocess.check_output(["git", "ls-files", "-z"], cwd=source).decode().strip("\0").split("\0")
for variant in (["default", "combined"] if args.staff else ["off", "on"]):
    checkout = root / ".local" / kind / rev / variant
    target = checkout / app
    target.mkdir(parents=True, exist_ok=True)
    shared = ["design-system"]
    if not args.staff:
        shared.append("apps/webapp/src/lib")
    for name in shared:
        ref = checkout / name
        ref.parent.mkdir(parents=True, exist_ok=True)
        if not ref.is_symlink():
            ref.symlink_to(web / name, target_is_directory=True)
    for name in tracked:
        dest = target / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes((source / name).read_bytes())
    if not (target / "node_modules").is_symlink():
        (target / "node_modules").symlink_to(source / "node_modules", target_is_directory=True)
    switch = "true" if variant == "on" else "false"
    env = dict(os.environ, NODE_ENV="production", PUBLIC_API_URL="", PUBLIC_TEST_OTP_ACCESS="false",
               VITE_PLATFORM_OVERVIEW_QUERY=switch, VITE_TENANT_LABELS_QUERY=switch)
    if args.staff:
        env.update(PUBLIC_API_URL="http://127.0.0.1:14986", PUBLIC_APP_ENV="local",
                   PUBLIC_ALLOW_SCHOOL_REGISTRATION="false",
                   VITE_CONTEXT_QUERY="false" if variant == "combined" else "true",
                   VITE_WORKSPACE_QUERIES="shell" if variant == "combined" else "")
    subprocess.run([str(target / "node_modules/.bin/vite"), "build", "--logLevel", "error"],
                   cwd=target, env=env, check=True)
    if not (target / "build/200.html").is_file():
        raise SystemExit("Web build missing")
    print("Built pinned", kind, "client", variant)
