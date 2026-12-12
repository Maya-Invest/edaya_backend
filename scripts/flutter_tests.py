"""Run the pinned mobile controllers with the sibling SDK and package graph.

Only our test entry point is staged. Flutter writes build output to .local.
"""
import json
from pathlib import Path
import shutil
import subprocess
from urllib.parse import urljoin, urlparse, unquote

root = Path(__file__).resolve().parents[1]
config = root.parent / "edaya_mobile/.dart_tool/package_config.json"
graph = config.with_name("package_graph.json")
packages = json.loads(config.read_text())
sdk = Path(unquote(urlparse(packages["flutterRoot"]).path))
stage = root / ".local/mobile-tests"
stage.mkdir(parents=True, exist_ok=True)
target = stage / ".dart_tool"
target.mkdir(exist_ok=True)
for package in packages["packages"]:
    package["rootUri"] = urljoin(config.as_uri(), package["rootUri"])
packages["packages"].append({"name": "edaya_api_checks", "rootUri": "../", "packageUri": "lib/", "languageVersion": "3.11"})
(target / config.name).write_text(json.dumps(packages))
dependencies = json.loads(graph.read_text())
dependencies["roots"] = ["edaya_api_checks"]
dependencies["packages"].append({"name":"edaya_api_checks","version":"0.1.0","dependencies":["edaya_teacher_v2","edaya_guardian_v2","flutter"],"devDependencies":["flutter_test"]})
(target / graph.name).write_text(json.dumps(dependencies))
(stage / "pubspec.yaml").write_text("""name: edaya_api_checks
version: 0.1.0
publish_to: none
flutter:
  uses-material-design: true
environment:
  sdk: ^3.11.0
dependencies:
  flutter:
    sdk: flutter
  edaya_teacher_v2:
    path: ../../../edaya_mobile/apps/teacher
  edaya_guardian_v2:
    path: ../../../edaya_mobile/apps/guardian
dev_dependencies:
  flutter_test:
    sdk: flutter
""")
(stage / "test").mkdir(exist_ok=True)
tests=[]
shutil.copyfile(root / "tests/guardian_controller.dart", stage / "test/guardian_controller.dart")
for source in sorted((root / "tests").glob("*_test.dart")):
    filename = f"test/{source.name}"
    shutil.copyfile(source, stage / filename)
    tests.append(filename)
raise SystemExit(subprocess.run([str(sdk / "bin/flutter"), "test", "--no-pub", "--reporter=expanded", *tests],cwd=stage).returncode)
