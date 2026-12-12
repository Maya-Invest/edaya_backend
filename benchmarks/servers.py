"""Optional local reference launcher. Never uses an existing database or .env."""
import base64
import json
import os
from pathlib import Path
import secrets
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
TS = Path(os.getenv('EDAYA_REFERENCE_ROOT', ROOT.parent / 'edaya_backend')).resolve()
RUN = ROOT / '.local/bench'
WEB = 'http://127.0.0.1:14173'
TS_PORT, RS_PORT = 14981, 14982
os.umask(0o077)
RUN.mkdir(parents=True, exist_ok=True)
children = []


def launch(command, directory, env, log):
    with (RUN / log).open('w') as handle:
        child = subprocess.Popen(command, cwd=directory, env=env, stdout=handle,
                                 stderr=subprocess.STDOUT)
    children.append(child)
    return child


def ready(child, port):
    for _ in range(1000):
        if child.poll() is not None:
            raise RuntimeError(f'Server on {port} stopped, see {RUN}')
        try:
            with urllib.request.urlopen(f'http://127.0.0.1:{port}/auth/edaya/methods', timeout=2) as response:
                if response.status == 200 and json.load(response)['methods']:
                    return
        except (OSError, ValueError):
            time.sleep(.5)
    raise TimeoutError(f'API on port {port} did not come up')


def fixture_environment(safe, tmp, base, token):
    blank = tmp / 'blank.env'
    blank.touch()
    identity = 'pglite:' + str(tmp / 'identity')
    return dict(
        safe,
        NODE_ENV='test',
        PORT=str(TS_PORT),
        API_ORIGIN=base,
        WEBAPP_ORIGIN=WEB,
        TRUSTED_ORIGINS=','.join([WEB, base, 'http://localhost:5173']),
        EDAYA_LOCAL_ENV_FILE=str(blank),
        DATABASE_URL='pglite:' + str(tmp / 'school'),
        AUTH_DATABASE_URL=identity,
        LOCAL_OPERATIONS_ROOT=str(tmp / 'ops'),
        EDAYA_TEST_PORT=str(TS_PORT),
        EDAYA_TEST_TRUSTED_ORIGINS=WEB,
        EDAYA_TEST_AUTH_DATABASE_URL=identity,
        EDAYA_TEST_OTP_FILE=str(tmp / 'otp.jsonl'),
        EDAYA_TEST_CLOCK_FILE=str(tmp / 'clock'),
        EDAYA_TEST_POLICY_FILE=str(tmp / 'policy.json'),
        EDAYA_FIXTURE_SETTLE_TOKEN=token,
        EDAYA_FIXTURE_READY_TOKEN=token,
        EDAYA_FIXTURE_READY_FILE=str(tmp / 'api-ready.json'),
        PLATFORM_BOOTSTRAP_EMAILS='fixture-admin@edaya.test',
        EDAYA_FIXTURE_PLATFORM_EMAIL='fixture-admin@edaya.test',
        ACCOUNT_INVITATIONS_ENABLED='true',
        ALLOW_PUBLIC_ACCOUNT_REGISTRATION='true',
        LOCAL_FILES_PORT='14983',
        LOCAL_FILES_URL='http://127.0.0.1:14983',
        LOCAL_FILES_ROOT=str(tmp / 'files'),
        LOCAL_FILES_SECRET=secrets.token_hex(32),
        SEED_ENV_FILE=str(blank),
        SEED_APP_ORIGIN=WEB,
        SEED_API_URL=base,
        SEED_REFERENCE_DATE='2026-09-17',
        SEED_DATASET='demo-ci',
        AUTH_TERMS_MODE='off',
        LOCAL_OTP_CAPTURE='true',
        REQUIRE_PRIVILEGED_TOTP='false',
        PHONE_AUTH_MODE='disabled',
        OTP_SMS_ENABLED='false',
        DISABLED_MESSAGING_ADAPTERS='sms,whatsapp',
        EMAIL_TRANSPORT='log',
        SMS_TRANSPORT='log',
        LOG_LEVEL='silent',
        BETTER_AUTH_SECRET=secrets.token_hex(40),
        ACCOUNT_SECURITY_KEYS=json.dumps({'v1': base64.b64encode(secrets.token_bytes(32)).decode()}),
    )


def main(measure=None):
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
    for port in (TS_PORT, RS_PORT, 14983, 14173):
        with socket.socket() as sock:
            sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            sock.bind(('127.0.0.1', port))
    safe = {k: os.environ[k] for k in ['PATH', 'USER', 'HOME', 'TMPDIR', 'LANG'] if k in os.environ}
    safe.update(TZ='UTC', LC_ALL='C', WRANGLER_SEND_METRICS='false')
    with tempfile.TemporaryDirectory(prefix='edaya-perf-', dir='/tmp') as directory:
        tmp = Path(directory)
        try:
            base = f'http://127.0.0.1:{TS_PORT}'
            token = secrets.token_hex(32)
            env = fixture_environment(safe, tmp, base, token)
            rs = launch(['node','tests/client-worker.mjs','bench-rust',str(RS_PORT),'--demo-ci'],
                        ROOT, dict(safe, EDAYA_BENCH_SCRATCH=str(tmp)), 'rust.log')
            launch(['bun','--no-env-file','tooling/repo/dev/local-files.ts'],TS,
                   dict(env, EDAYA_FIXTURE_READY_FILE=str(tmp/'files-ready.json')),'files.log')
            ts = launch(['bun','--no-env-file','apps/api/src/identity/entries/testing.ts'],TS,env,'ts.log')
            (RUN/'private.json').unlink(missing_ok=True)
            (RUN/'cookies.json').unlink(missing_ok=True)
            (RUN/'pids.json').write_text(json.dumps(dict(ts=ts.pid,rust=rs.pid)))
            ready(ts, TS_PORT)
            print('V1 listening, seeding from its own fixtures', flush=True)
            seed = launch(['bun','--no-env-file','tooling/seeding/scripts/seed.ts','--skip-profile-photos','--skip-attachments'],
                          TS, env, 'seed.log')
            if seed.wait(timeout=2400):
                raise RuntimeError(f'V1 seed failed. Inspect {RUN}/seed.log')
            # Wait out the dispatch backlog before measuring the first read or write.
            req = urllib.request.Request(base+'/auth/edaya/testing/settle', method='POST',
                                         headers={'x-edaya-fixture-token':token})
            with urllib.request.urlopen(req, timeout=660) as response:
                json.load(response)
            ready(rs, RS_PORT)
            print('READY', base, 'http://127.0.0.1:'+str(RS_PORT), flush=True)
            if measure:
                return measure()
            while all(p.poll() is None for p in [rs,ts]):
                time.sleep(1)
        finally:
            for name in ['private.json','cookies.json','pids.json']:
                (RUN/name).unlink(missing_ok=True)
            for p in reversed(children):
                if p.poll() is None:
                    p.terminate()
                    try:
                        p.wait(timeout=8)
                    except subprocess.TimeoutExpired:
                        p.kill()
                        p.wait()


if __name__ == '__main__':
    try:
        main()
    except KeyboardInterrupt:
        pass
