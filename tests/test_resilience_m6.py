"""Unit and negative tests for M6 release engineering and resilience controls."""

from __future__ import annotations

import json
import os
import tempfile
import time
import unittest
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from bench.release import generate_manifest, generate_sbom, verify_manifest


class ResilienceReleaseTests(unittest.TestCase):
    def test_sbom_contains_locked_rust_and_python_dependencies(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            out = Path(td) / "sbom.cdx.json"
            sbom = generate_sbom(output_path=out)
            self.assertEqual(sbom["bomFormat"], "CycloneDX")
            self.assertEqual(sbom["specVersion"], "1.5")
            names = {c["name"] for c in sbom["components"]}
            self.assertIn("render-core", names)
            self.assertIn("ferrink-worker", names)
            self.assertIn("pypdf", names)

    def test_manifest_verification_fails_closed_on_tampering(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            fake_bin = tmp / "pdf-worker"
            fake_bin.write_bytes(b"binary-v1")
            sbom = tmp / "sbom.cdx.json"
            generate_sbom(output_path=sbom)
            manifest = tmp / "manifest.json"
            generate_manifest(binary_path=fake_bin, sbom_path=sbom, output_path=manifest)

            res = verify_manifest(manifest_path=manifest, binary_path=fake_bin, sbom_path=sbom)
            self.assertTrue(res["verified"])

            # Mutate binary -> must fail closed
            fake_bin.write_bytes(b"binary-tampered")
            with self.assertRaises(ValueError):
                verify_manifest(manifest_path=manifest, binary_path=fake_bin, sbom_path=sbom)

            # Mutate rollback target -> must fail closed
            fake_bin.write_bytes(b"binary-v1")
            data = json.loads(manifest.read_text(encoding="utf-8"))
            data["rollback_target"]["sha256"] = "short"
            manifest.write_text(json.dumps(data), encoding="utf-8")
            with self.assertRaises(ValueError):
                verify_manifest(manifest_path=manifest, binary_path=fake_bin, sbom_path=sbom)

class IsolationProbeTests(unittest.TestCase):
    def test_probe_does_not_wait_for_descendant_inheriting_output(self) -> None:
        from unittest.mock import patch
        from tests import resilience_validation

        with tempfile.TemporaryDirectory() as td:
            probe = Path(td) / "bwrap"
            probe.write_text("#!/bin/sh\n/bin/sleep 3 &\nexit 0\n", encoding="utf-8")
            probe.chmod(0o755)
            with patch.dict(os.environ, {"PATH": td}):
                started = time.monotonic()
                self.assertTrue(resilience_validation.has_bwrap_mount_support())
                self.assertLess(time.monotonic() - started, 2)

    def test_unshare_network_support_does_not_imply_mount_isolation(self) -> None:
        from types import SimpleNamespace
        from unittest.mock import patch
        from tests import resilience_validation

        def probe(command, **_kwargs):
            return SimpleNamespace(returncode=0 if command[0] == "unshare" else 1)

        with patch.object(resilience_validation.subprocess, "run", side_effect=probe):
            self.assertTrue(resilience_validation.has_net_ns_support())
            self.assertFalse(resilience_validation.has_bwrap_mount_support())


class RolloutBatchDeadlineTests(unittest.TestCase):
    def test_session_batch_times_out_instead_of_hanging_on_silent_worker(self) -> None:
        from bench.release import _run_session_batch

        started = time.monotonic()
        with self.assertRaises(TimeoutError):
            _run_session_batch(["sleep", "60"], [b"<p>x</p>"], deadline_s=2.0)
        self.assertLess(time.monotonic() - started, 20)


class FuzzReadinessTests(unittest.TestCase):
    def test_oss_fuzz_package_and_target_parity(self) -> None:
        import re
        import subprocess

        fuzz_dir = ROOT / "fuzz"
        cargo_toml = (fuzz_dir / "Cargo.toml").read_text(encoding="utf-8")
        targets = re.findall(r'name = "(fuzz_[^"]+)"', cargo_toml)
        self.assertGreaterEqual(len(targets), 5)

        project_yaml = (fuzz_dir / "oss-fuzz" / "project.yaml").read_text(encoding="utf-8")
        self.assertIn("language: rust", project_yaml)
        self.assertIn("libfuzzer", project_yaml)
        dockerfile = (fuzz_dir / "oss-fuzz" / "Dockerfile").read_text(encoding="utf-8")
        self.assertIn("base-builder-rust", dockerfile)

        build_sh = fuzz_dir / "oss-fuzz" / "build.sh"
        self.assertTrue(build_sh.is_file())
        syntax = subprocess.run(["bash", "-n", str(build_sh)], capture_output=True, check=False)
        self.assertEqual(syntax.returncode, 0, syntax.stderr.decode("utf-8", errors="replace"))
        build_text = build_sh.read_text(encoding="utf-8")

        fuzz_wf = (ROOT / ".github" / "workflows" / "fuzz.yml").read_text(encoding="utf-8")
        for target in targets:
            self.assertTrue((fuzz_dir / "corpus" / target).is_dir(), f"missing corpus/{target}")
            self.assertTrue(
                any((fuzz_dir / "corpus" / target).iterdir()), f"empty corpus/{target}"
            )
            self.assertTrue(
                (fuzz_dir / "regressions" / target).is_dir(), f"missing regressions/{target}"
            )
            self.assertTrue(
                any((fuzz_dir / "regressions" / target).iterdir()), f"empty regressions/{target}"
            )
            self.assertIn(target, build_text, f"{target} missing from oss-fuzz build.sh")
            self.assertIn(target, fuzz_wf, f"{target} missing from fuzz.yml")


class DeterminismCompareTests(unittest.TestCase):
    def test_compare_digests_accepts_match_and_fails_closed_on_mismatch(self) -> None:
        from tests.determinism_privacy_validation import compare_digests

        base = {
            "target": "linux",
            "fixtures": {"a": {"sha256": "11" * 32, "bytes": 100}},
        }
        same = {
            "target": "windows",
            "fixtures": {"a": {"sha256": "11" * 32, "bytes": 100}},
        }
        diff = {
            "target": "macos",
            "fixtures": {"a": {"sha256": "22" * 32, "bytes": 100}},
        }
        missing = {"target": "wasm", "fixtures": {}}

        res = compare_digests([base, same])
        self.assertTrue(res["passed"])
        with self.assertRaises(ValueError):
            compare_digests([base, diff])
        with self.assertRaises(ValueError):
            compare_digests([base, missing])


if __name__ == "__main__":
    unittest.main()
