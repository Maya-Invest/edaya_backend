"""Run the registered frontend suites against disposable Rust Workers."""
import os
import re
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid
from contextlib import contextmanager
from pathlib import Path
from client_workspace import workspace

ROOT = Path(__file__).resolve().parents[1]
RUN = ROOT / ".local/app-integration"
FRONTEND = workspace("frontend")
APP = FRONTEND / "apps/webapp"
CLIENT_PORT = int(os.environ.get("EDAYA_CLIENT_PORT", "14986"))
CLIENT = "client" if CLIENT_PORT == 14986 else f"client-{CLIENT_PORT}"


def environment():
    env = dict(os.environ)
    for key in ("SEED_AUTH_SESSIONS_FILE", "BACKEND_ROOT", "SEED_SCHOOL_ID"):
        env.pop(key, None)
    api = f"http://127.0.0.1:{CLIENT_PORT}"
    site = "http://127.0.0.1:14173"
    env.update(
        EDAYA_FRONTEND_ROOT=str(FRONTEND),
        API_URL=api, EDAYA_API_URL=api, PUBLIC_API_URL=api, EDAYA_TEST_API_URL=api,
        SEED_API_URL=api, SEED_APP_ORIGIN=site, SEED_REFERENCE_DATE="2026-09-17",
        EDAYA_FIXTURE_PLATFORM_EMAIL="fixture-admin@edaya.test",
        EDAYA_FIXTURE_SETTLE_TOKEN=uuid.uuid4().hex,
        EDAYA_INTEGRATION_RUN_ID=env.get("EDAYA_INTEGRATION_RUN_ID") or uuid.uuid4().hex,
        EDAYA_ADMIN_FIXTURE_API="http://127.0.0.1:14987",
        WEBAPP_URL=site, WEBAPP_READINESS_PATH="/login", INTEGRATION_FAIL_ON="not_ok",
        PUBLIC_APP_ENV="staging", PUBLIC_TEST_OTP_ACCESS="true",
        PUBLIC_ALLOW_SCHOOL_REGISTRATION="false", WRANGLER_SEND_METRICS="false",
    )
    return env


@contextmanager
def service(cmd, name, cwd, env, url):
    # Avoid inherited HTTP proxies when probing the test servers.
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    with (RUN / f"{name}.log").open("w") as log:
        child = subprocess.Popen(cmd, cwd=cwd, env=env, stdout=log, stderr=subprocess.STDOUT)
        try:
            for _ in range(120):
                if child.poll() is not None:
                    raise RuntimeError(f"{name} stopped during startup. See {log.name}")
                try:
                    with opener.open(url, timeout=2) as response:
                        if response.status == 200:
                            break
                except (urllib.error.URLError, OSError):
                    pass
                time.sleep(1)
            else:
                raise RuntimeError(f"{name} readiness check timed out. See {log.name}")
            yield
            if child.poll() is not None:
                raise RuntimeError(f"{name} exited during the suite")
        finally:
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()


def main(selected):
    os.umask(0o077)
    RUN.mkdir(parents=True, exist_ok=True)
    env = environment()
    registry = (FRONTEND / "tooling/repo/ops/browser-suites.ts").read_text()
    focused = re.findall(r"name: '([\w-]+)', script: '[^']+', seeded: (true|false)", registry)
    if not focused:
        raise RuntimeError("Could not read the focused browser suite registry")
    static = ["availability", "onboarding", "provisioned"]
    seeded = ["demo"] + [k for k, flag in focused if flag == "true"]
    isolated = [k for k, flag in focused if flag == "false"]
    all_names = static + ["webadmin"] + seeded + isolated
    if not set(selected).issubset(all_names):
        raise SystemExit("Choose from " + ", ".join(all_names))
    wanted = set(selected or all_names)
    failures = []
    # Bun resolves the test imports through the generated SvelteKit tsconfig.
    for app in [APP, FRONTEND / "apps/webadmin"]:
        subprocess.run([str(app / "node_modules/.bin/svelte-kit"), "sync"],
                       cwd=app, env=env, check=True)

    def suite(name, run_env=env):
        if name not in wanted and name != "coverage":
            return
        print("Running", name, flush=True)
        cmd = (["bun", "test", "tests/integration/demo-dry-run/demo-dry-run.test.ts"]
               if name == "demo" else ["bun", "run", f"test:integration:{name}"])
        with (RUN / f"{name}.out").open("w") as log:
            result = subprocess.run(cmd, cwd=APP, env=run_env, stdout=log, stderr=subprocess.STDOUT)
        if result.returncode:
            failures.append(name)
        print(name, "failed" if result.returncode else "passed", flush=True)

    def run_group(label, names, run_env=env, *, port=CLIENT_PORT, demo=False):
        if not wanted.intersection(names):
            return
        cmd = ["node", "tests/client-worker.mjs", label, str(port)]
        if demo:
            cmd.append("--demo-ci")
        directory = RUN / label
        group_env = {
            **run_env,
            "EDAYA_TEST_OTP_FILE": str(directory / "otp.jsonl"),
            "EDAYA_TEST_CLOCK_FILE": str(directory / "clock"),
            "EDAYA_TEST_POLICY_FILE": str(directory / "subjects.json"),
        }
        with service(cmd, label, ROOT, group_env, f"http://127.0.0.1:{port}/reference"):
            for name in names:
                suite(name, group_env)

    run_group("admin", ["webadmin"], port=14987)
    if wanted.difference({"webadmin"}):
        vite = str(APP / "node_modules/.bin/vite")
        # Isolated suites stub individual requests and require the default API shape.
        for group in (static, isolated):
            if not wanted.intersection(group):
                continue
            build = {**env, "NODE_ENV": "production"}
            if group is static:
                build.setdefault("VITE_WORKSPACE_QUERIES", "shell")
            subprocess.run([vite, "build", "--logLevel", "error"], cwd=APP,
                           env=build, check=True)
            cmd = [str(APP / "node_modules/.bin/wrangler"), "dev", "--local",
                   "--ip", "127.0.0.1", "--port", "14173"]
            with service(cmd, "preview", APP, env, env["WEBAPP_URL"] + "/login"):
                if group is static:
                    # Onboarding and provisioning both exercise invitation claims.
                    # Give each suite its own store, rate limits and test mailbox.
                    for name in group:
                        run_group(f"{CLIENT}-{name}", [name])
                else:
                    run_group(f"{CLIENT}-isolated", group)
        if wanted.intersection(seeded):
            dev = {**env, "WEBAPP_URL": "http://127.0.0.1:14174",
                   "DEMO_DRY_RUN_OUT_DIR": str(APP / ".demo-dry-run"),
                   "PUBLIC_APP_ENV": "development", "NODE_ENV": "development"}
            cmd = [vite, "dev", "--host", "127.0.0.1", "--port", "14174", "--strictPort"]
            with service(cmd, "dev", APP, dev, dev["WEBAPP_URL"] + "/login"):
                run_group(CLIENT, seeded, dev, demo=True)
        if not selected:
            suite("coverage")
    if failures:
        print("Unsuccessful suites", ", ".join(failures))
    return int(bool(failures))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
