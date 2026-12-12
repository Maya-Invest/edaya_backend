"""Build one web client from a single snapshot, keeping the source checkout untouched."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from servers import ROOT, RUN, TS_PORT

frontend = Path(os.getenv('EDAYA_FRONTEND_ROOT', ROOT.parent / 'edaya_frontend')).resolve()
source = frontend / 'apps/webapp'
names = subprocess.check_output(['git', 'ls-files', '--cached', '--others', '--exclude-standard',
                                 '-z'], cwd=source).decode().split('\0')
with tempfile.TemporaryDirectory(dir=RUN) as staging:
    target = Path(staging) / 'apps/webapp'
    target.mkdir(parents=True)
    (Path(staging)/'design-system').symlink_to(frontend/'design-system')
    (target/'node_modules').symlink_to(source/'node_modules')
    for name in names:
        if not name or name.startswith('.env') or not (source/name).is_file():
            continue
        (target/name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source/name, target/name)
    key, port = "ts", TS_PORT
    env = dict(PATH=os.environ['PATH'], HOME=os.environ['HOME'], NODE_ENV='production',
               PUBLIC_APP_ENV='local', PUBLIC_API_URL=f'http://127.0.0.1:{port}',
               PUBLIC_ALLOW_SCHOOL_REGISTRATION='false', PUBLIC_TEST_OTP_ACCESS='false',
               VITE_CONTEXT_QUERY='false', VITE_WORKSPACE_QUERIES='shell')
    subprocess.run([str(target/'node_modules/.bin/vite'), 'build', '--logLevel', 'error'],
                   env=env, cwd=target, check=True)
    if not (target/'build/200.html').is_file():
        raise RuntimeError('Web build missing')
    output = RUN/('web-'+key)
    if output.exists():
        output.rename(Path(staging)/('previous-'+key))
    (target/'build').rename(output)
    print('Built web client for',key,flush=True)
