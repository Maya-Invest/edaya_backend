"""Run both client registries, including the second one if the first fails."""
import subprocess
import sys
from pathlib import Path

root = Path(__file__).resolve().parents[1]
mobile = subprocess.run(["bash", "scripts/mobile_suites.sh"], cwd=root)
browser = subprocess.run([sys.executable, "scripts/browser_suites.py"], cwd=root)
sys.exit(mobile.returncode or browser.returncode)
