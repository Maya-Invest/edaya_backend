"""Stage the client sources, generated bindings and installed dependencies privately."""
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RUN = ROOT / ".local/app-integration"


def workspace(client):
    if client not in ("frontend", "mobile"):
        raise ValueError("Unknown client")
    override = os.getenv(f"EDAYA_{client.upper()}_ROOT")
    source = Path(override).resolve() if override else ROOT.parent / f"edaya_{client}"
    # Only reuse explicit private workspaces. A path to a regular client
    # checkout is a read-only source, including when supplied by environment.
    if override and RUN in source.parents:
        return source
    if not (source / ".generated/client.json").is_file():
        raise SystemExit(f"Prepare the generated bindings in {source} before running integration tests")
    RUN.mkdir(parents=True, exist_ok=True)
    dest = Path(tempfile.mkdtemp(prefix=f"{client}-", dir=RUN))
    # The mobile evidence writer identifies the client commit with git rev-parse.
    # A separate clone keeps its index and objects independent of the source.
    if client == "mobile":
        subprocess.run(["git", "clone", "--quiet", "--no-checkout", "--no-hardlinks",
                        "--local", str(source), str(dest)], check=True)
    paths = subprocess.check_output(["git", "ls-files", "-z"], cwd=source).split(b"\0")
    tracked = [p for p in paths if p and (source / os.fsdecode(p)).is_file()]
    subprocess.run(["rsync", "-a", "--from0", "--files-from=-", "./", str(dest)],
                   cwd=source, input=b"\0".join(tracked) + b"\0", check=True)
    extra = [".generated"]
    if client == "frontend":
        extra += ["node_modules", "apps/webapp/node_modules", "apps/webadmin/node_modules",
                  "packages/web-auth/node_modules"]
    else:
        extra += [".dart_tool/package_config.json", ".dart_tool/package_graph.json"]
        extra += [str(path.relative_to(source)) for path in (source / "packages").glob("*/lib")]
    subprocess.run(["rsync", "-aR", "--exclude=.vite", "--exclude=.cache",
                    *(p for p in extra if (source / p).exists()), str(dest)], cwd=source, check=True)
    print(f"Private {client} test directory {dest}", file=sys.stderr)
    return dest


if __name__ == "__main__":
    os.umask(0o077)
    print(workspace(sys.argv[1]))
