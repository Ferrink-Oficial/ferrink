"""Local pilot provenance checks, with temporary Git repositories and worker bytes."""

import json
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tools.validation import pilot


class PilotBuildTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.checkout = self.root / "source"
        self.checkout.mkdir()
        for name in ("Cargo.lock", "requirements.txt", "rust-toolchain.toml", "deny.toml",
                     "release/slo-policy.json"):
            target = self.checkout / name
            target.parent.mkdir(exist_ok=True)
            shutil.copyfile(pilot.REPO_ROOT / name, target)
        (self.checkout / ".gitignore").write_text("/target/\n")
        self.git("init", "-q")
        self.git("add", ".")
        self.git("commit", "-qm", "Initial worker")
        self.policy = self.checkout / "release/slo-policy.json"
        self.bundle = self.root / "baseline"

    def git(self, *args):
        return subprocess.check_output(
            ["git", "-c", "user.name=Pilot Test", "-c", "user.email=pilot@example.org", *args],
            cwd=self.checkout, text=True).strip()

    def test_distinct_workers_require_metadata_before_execution(self):
        baseline = self.root / "old"
        candidate = self.root / "new"
        baseline.write_bytes(b"old")
        candidate.write_bytes(b"new")
        with patch.object(pilot, "run_session_jobs") as run:
            with self.assertRaises(ValueError):
                pilot.run_pilot(worker_bin=candidate, baseline_worker_bin=baseline, cli_bin=candidate)
            run.assert_not_called()

    def build(self):
        actual_run = subprocess.run

        def fake_cargo(args, **kwargs):
            if args[0] != "cargo":
                return actual_run(args, **kwargs)
            if "build" in args:
                worker = Path(args[args.index("--target-dir") + 1]) / "release/pdf-worker"
                worker.parent.mkdir(parents=True, exist_ok=True)
                worker.write_bytes(b"baseline bytes")
            return subprocess.CompletedProcess(args, 0)

        with patch.object(subprocess, "run", side_effect=fake_cargo):
            pilot.build_local_worker(self.checkout, self.bundle)
        return self.bundle / "worker"

    def test_snapshot_binds_checkout_and_inputs(self):
        worker = self.build()
        snapshot = self.root / "recovery"
        shutil.copyfile(worker, snapshot)
        evidence = pilot.verify_local_build(self.bundle, snapshot)
        self.assertEqual(evidence["commit"], self.git("rev-parse", "HEAD"))
        self.assertEqual(evidence["binary_sha256"], pilot.sha256_file(worker))
        for path in [snapshot, self.bundle / "sbom.cdx.json", self.bundle / "manifest.json",
                     self.policy, worker]:
            with self.subTest(path=path):
                original = path.read_bytes()
                path.write_bytes(original + b" ")
                with self.assertRaises(ValueError):
                    pilot.verify_local_build(self.bundle, snapshot)
                path.write_bytes(original)
        self.git("commit", "--allow-empty", "-qm", "Different commit with identical locks")
        with self.assertRaises(ValueError):
            pilot.verify_local_build(self.bundle, snapshot)

    def test_rehashed_wrong_commit_or_sbom_is_rejected(self):
        worker = self.build()
        meta_path = self.bundle / "build.json"
        manifest_path = self.bundle / "manifest.json"
        sbom_path = self.bundle / "sbom.cdx.json"
        meta = json.loads(meta_path.read_text())
        manifest = json.loads(manifest_path.read_text())
        for field in ("commit", "rollback", "sbom"):
            with self.subTest(field=field):
                changed = json.loads(json.dumps(manifest))
                if field == "commit":
                    changed["provenance"]["git_commit"] = "0" * 40
                elif field == "rollback":
                    changed["rollback_target"]["sha256"] = "0" * 64
                else:
                    sbom = json.loads(sbom_path.read_text())
                    sbom["components"].pop()
                    sbom_path.write_text(json.dumps(sbom))
                    meta["sbom_sha256"] = changed["provenance"]["sbom_sha256"] = pilot.sha256_file(sbom_path)
                manifest_path.write_text(json.dumps(changed))
                meta["manifest_sha256"] = pilot.sha256_file(manifest_path)
                meta_path.write_text(json.dumps(meta))
                with self.assertRaises(ValueError):
                    pilot.verify_local_build(self.bundle, worker)

    def test_pins_and_slo_are_checked_before_launch(self):
        worker = self.build()
        pin = pilot.sha256_file(self.bundle / "build.json")
        args = dict(worker_bin=worker, cli_bin=worker, baseline_worker_bin=worker,
                    candidate_build=self.bundle, baseline_build=self.bundle,
                    candidate_build_sha256=pin, baseline_build_sha256=pin)
        other = self.root / "different-policy.json"
        other.write_bytes(self.policy.read_bytes() + b" ")
        with patch.object(pilot, "run_session_jobs") as run:
            for override in [{"baseline_build_sha256": None}, {"candidate_build_sha256": "0"*64},
                             {"slo_policy_path": other}, {"baseline_build": None}]:
                with self.subTest(override=override), self.assertRaises(ValueError):
                    pilot.run_pilot(**(args | override))
            run.assert_not_called()

    def test_archived_run_links_both_builds_and_recovery(self):
        import hashlib
        path = pilot.REPO_ROOT / "tests/evidence/pilot-report-two-builds.json"
        report = json.loads(path.read_text())
        digest = report.pop("evidence_sha256")
        self.assertEqual(digest, hashlib.sha256(json.dumps(report, sort_keys=True).encode()).hexdigest())
        builds = report["local_build_evidence"]
        old, new = builds["baseline"], builds["candidate"]
        self.assertNotEqual(old["commit"], new["commit"])
        self.assertNotEqual(old["binary_sha256"], new["binary_sha256"])
        self.assertEqual(old["binary_sha256"], report["rollback_target_sha256"])
        self.assertEqual(old["binary_sha256"], report["baseline_worker_sha256"])
        self.assertEqual(new["binary_sha256"], report["worker_sha256"])
        self.assertEqual(new["commit"], report["candidate_release_provenance"]["git_commit"])
        for build in (old, new):
            self.assertEqual(build["slo_policy_sha256"], report["slo_policy_sha256"])
        self.assertTrue(report["rollback_binding_checked_before_and_after_recovery"])
        self.assertEqual(len(report["input_sha256"]), report["fault_injection_rollback"]["recovery_valid_count"])
        self.assertFalse(report["deployment_gate_passed"])
