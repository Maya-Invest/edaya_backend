"""Exercise the release gates without credentials or a network."""
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import ci
import release


class ReleaseTest(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        folder = root / "release"
        self.modules = folder / "modules"
        self.modules.mkdir(parents=True)
        self.evidence = root / "evidence"
        self.enterContext(patch.dict(os.environ, CI_TARGET="staging", GITHUB_RUN_ID="10",
                                     GITHUB_RUN_ATTEMPT="1", GITHUB_REF="refs/heads/staging"))
        self.enterContext(patch.object(release, "RELEASE", folder))
        self.enterContext(patch.object(release, "MODULES", self.modules))
        self.enterContext(patch.object(ci, "RELEASE", folder))
        self.enterContext(patch.object(ci, "EVIDENCE", self.evidence))
        self.enterContext(patch.object(release.subprocess, "check_output", return_value="1" * 40))
        self.js = self.modules / "index.js"
        self.js.write_text('import source mod from "./worker.wasm"; export class DemoSeed {}')
        (self.modules / "worker.wasm").write_bytes(b"synthetic")
        release.save(folder / "wrangler.json", release.release_config("staging"))
        release.save(folder / "manifest.json", release.manifest())
        manifest = release.verify()
        for stage in ci.STAGES:
            release.save(self.receipt(stage), {
                **release.identity(), "stage": stage, "status": "success", "manifest": manifest,
            })

    def receipt(self, stage):
        return self.evidence / "stages" / ("stage-" + stage + "-10-1") / (stage + ".json")

    def test_complete_run_and_migration_required(self):
        ci.main("finalize")
        with patch.object(release, "deploy") as deploy:
            with self.assertRaises(FileNotFoundError):
                ci.main("deploy")
            deploy.assert_not_called()
            release.save(self.evidence / "migration.json", ci.migration())
            ci.main("deploy")
            deploy.assert_called_once()
            os.environ["GITHUB_RUN_ATTEMPT"] = "2"
            with self.assertRaises(SystemExit):
                ci.main("deploy")

    def test_reject_changed_or_extra_modules(self):
        extra = self.modules / "private.json"
        extra.write_text("{}")
        with self.assertRaises(SystemExit):
            release.verify()
        extra.unlink()
        self.js.write_text(self.js.read_text() + "// changed")
        with self.assertRaises(SystemExit):
            release.verify()

    def test_reject_wrong_environment_and_seed_leaks(self):
        os.environ["CI_TARGET"] = "production"
        with self.assertRaises(SystemExit):
            release.verify()
        cfg = release.release_config("production")
        self.assertEqual(cfg["name"], "edaya-production-rs")
        self.assertNotIn("build", cfg)

    def test_reject_missing_duplicate_failed_or_mixed_receipts(self):
        file = self.receipt("integration-services")
        data = json.loads(file.read_text())
        for change in ({"status": "failure"}, {"environment": "production"}, {"runId": "11"},
                       {"attempt": "3"}, {"sourceCommit": "0" * 40}, {"manifest": "old"}):
            with self.subTest(change=change), self.assertRaises(SystemExit):
                release.save(file, {**data, **change})
                ci.qualification()
        file.unlink()
        with self.assertRaises(SystemExit):
            ci.qualification()
        release.save(file, data)
        release.save(file.parents[1] / file.name, data)
        with self.assertRaises(SystemExit):
            ci.qualification()

    def test_guard_maintenance_and_deployment(self):
        os.environ.update(MAINTENANCE_OPERATION="reset-reseed", MAINTENANCE_DRY_RUN="false",
                          MAINTENANCE_CONFIRMATION="", GITHUB_REF="refs/heads/main")
        with patch.object(ci, "run") as command:
            with self.assertRaises(SystemExit):
                ci.maintenance()
            with self.assertRaises(SystemExit):
                release.deploy()
            os.environ["GITHUB_REF"] = "refs/heads/staging"
            with self.assertRaises(SystemExit):
                ci.maintenance()
            command.assert_not_called()
            os.environ["MAINTENANCE_DRY_RUN"] = "true"
            ci.maintenance()
            command.assert_called_once()
            self.assertNotIn("reset", command.call_args.args)
