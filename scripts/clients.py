"""Index source references in pinned consumer trees. Only tests prove reachability."""
from collections import Counter
import argparse
import json
from pathlib import Path
import re
import subprocess
import tarfile

ROOT = Path(__file__).resolve().parents[1]
BASE = ROOT / "compatibility"
OUTPUT = BASE / "client-references.json"
COMMITS = json.loads((BASE / "baseline.json").read_bytes())["commits"]
TREES = {
    "edaya_frontend": {"apps/webadmin/src": "admin", "apps/webapp/src": "staff",
                       "packages/web-auth/src": "web-shared"},
    "edaya_mobile": {"apps/teacher/lib": "teacher", "apps/guardian/lib": "guardian",
                     "packages/edaya_shared/lib": "mobile-shared"},
}
ALIASES = {
    "authorization.profiles": ["authorizationProfiles"],
    "authorization.getBusinessPreferences": ["businessPreferences"],
    "auth.terms": ["getTerms"], "auth.startOtp": ["sendOtp", "sendEmailOtp"],
    "auth.statusOtp": ["otpStatus"], "auth.accessToken": ["getAccessToken"],
    "auth.verifyOtp": ["verifyIdentifier", "signInWithEmailOtp"],
    "auth.security": ["authenticatorEnabled"],
}
MEMBER = re.compile(r"\.\s*(\w+)\s*\.\s*(\w+)\s*(?:\.\s*bind\s*)?\(")
ENTITY_HELPER = re.compile(r"\b(\w+)Entity\s*\(\s*client\s*\)\s*\.\s*(\w+)\s*\(")
IMPORT_ALIAS = re.compile(r"\bthis\.api\.(\w+)\s*\(")
CALL = re.compile(r"\.\s*(\w+)\s*\(")
STRING = re.compile(r"""['"]([a-z][a-z0-9-]+)['"]""")
ROUTE = re.compile(r"""/(?:core|public|auth/edaya)/[a-zA-Z0-9_/-]+""")
SKIP = re.compile(r"/(?:__tests__|fixtures|mocks|generated|demo)/|\.(?:spec|test|g|d)\.(?:ts|dart)$")


def operations():
    paths = json.loads((BASE / "openapi.json").read_bytes())["paths"]
    for path, endpoints in paths.items():
        for method, op in endpoints.items():
            if method in {"get", "post", "put", "delete", "patch", "options", "head", "trace"}:
                yield method.upper() + " " + path, op


def sources():
    for repo, trees in TREES.items():
        cmd = ["git", "archive", "--format=tar", COMMITS[repo], *trees]
        with subprocess.Popen(cmd, cwd=ROOT.parent / repo, stdout=subprocess.PIPE) as stream:
            with tarfile.open(fileobj=stream.stdout, mode="r|") as archive:
                for item in archive:
                    if not item.isfile() or SKIP.search(item.name):
                        continue
                    if not item.name.endswith((".ts", ".svelte", ".dart")):
                        continue
                    tree = next(t for t in trees if item.name.startswith(t + "/"))
                    yield trees[tree], item.name, archive.extractfile(item).read().decode("utf8")
            if stream.wait():
                raise SystemExit("Cannot read pinned sources for " + repo)


def index():
    pairs, methods, literals, routes = {}, {}, {}, {}
    result = {}
    for op, info in operations():
        result[op] = {}
        name = info.get("operationId")
        if not name:
            continue
        group, key = name.rsplit(".", 1)
        pairs[(group.split(".")[-1], key)] = op
        if group in {"queries", "commands", "auth", "files", "authorization", "public"}:
            methods[key] = op
        for alias in ALIASES.get(name, []):
            methods[alias] = op
        for attr in ["x-edaya-command-public-name","x-edaya-query-public-name"]:
            if "-" in info.get(attr, ""):
                literals[info[attr]] = op
        path = op.split(" ")[1]
        if "{" not in path:
            routes[path] = op
    for client, filename, source in sources():
        mobile = client in {"guardian", "teacher", "mobile-shared"}

        def record(match, op):
            if not op or client in result[op]:
                return
            line = source.count("\n", 0, match.start()) + 1
            result[op][client] = f"{filename}:{line}"

        for m in MEMBER.finditer(source):
            group, action = m.groups()
            if action == "listAll":
                action = "list"
            record(m, pairs.get((group, action)))
        # Staff bulk cleanup passes bound entity callbacks. Finance wraps
        # generated resources and the imports screen aliases the entire client.
        for m in ENTITY_HELPER.finditer(source):
            record(m, pairs.get(m.groups()))
        if "getBrowserSchoolClient().imports" in source:
            for m in IMPORT_ALIAS.finditer(source):
                record(m, pairs.get(("imports", m[1])))
        for m in CALL.finditer(source):
            key = m[1]
            if mobile or key in ALIASES_FLAT or key in AUTH_METHODS or (len(key) >= 10 and any(c.isupper() for c in key)):
                record(m, methods.get(key))
        for m in STRING.finditer(source):
            record(m, literals.get(m[1]))
        for m in ROUTE.finditer(source):
            record(m, routes.get(m[0]))
    return result


def report(refs):
    exercised = {op for case in json.loads((BASE / "workflows.json").read_bytes()).values()
                 for op in case["operations"]}
    totals = Counter(client for row in refs.values() for client in row)
    found = {op for op,row in refs.items() if row}
    print(f"Client source references for {len(found)} operations, {len(found - exercised)} without a successful scenario")
    print(f"{len(refs) - len(found)} operations have no direct source match, including {len(exercised - found)} already exercised")
    for client in sorted(totals):
        hits = [op for op, row in refs.items() if client in row]
        print(f"  {client:14} {len(hits):3} references, {sum(op in exercised for op in hits):3} exercised somewhere")


ALIASES_FLAT = {v for aliases in ALIASES.values() for v in aliases}
AUTH_METHODS = {op["operationId"].split(".")[-1] for _,op in operations()
                if op.get("x-edaya-kind") == "auth"}
if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    refs = index()
    content = json.dumps(refs, ensure_ascii=False, sort_keys=True, indent=2) + "\n"
    if args.write:
        OUTPUT.write_text(content)
    elif OUTPUT.read_text() != content:
        raise SystemExit("Client evidence differs from the pinned source trees")
    report(refs)
