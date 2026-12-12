"""Run isolated local fixtures, then publish only the sanitized evidence."""
import argparse
import subprocess
import sys
from servers import ROOT, main


def run(*cmd):
    subprocess.run(cmd, check=True, cwd=ROOT)


def measure():
    run('node', 'benchmarks/api.mjs', '--mobile')
    run('node', 'benchmarks/browser.mjs')
    run('node', 'benchmarks/api.mjs')
    # Registration is deliberately last, after all fixed-size client workloads.
    run('node', 'benchmarks/api.mjs', '--scale')
    run('node', 'benchmarks/report.mjs', '--capture')


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--reuse-builds', action='store_true')
    args = parser.parse_args()
    if not args.reuse_builds:
        run('bun', 'run', 'build:fixtures')
        run(sys.executable, '-B', 'benchmarks/web_build.py')
    main(measure)
