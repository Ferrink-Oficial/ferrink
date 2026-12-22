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


class PilotAndEvidenceTests(unittest.TestCase):
    @staticmethod
    def _load_policy() -> dict:
        return json.loads((ROOT / "release" / "slo-policy.json").read_text(encoding="utf-8"))

    def test_evaluate_canary_step_accepts_compliant_and_rejects_breaches(self) -> None:
        from tools.validation.pilot import evaluate_canary_step

        policy = self._load_policy()
        ok_jobs = [{"status": "ok", "_valid_pdf": True, "duration_ms": 20.0} for _ in range(5)]
        passed = evaluate_canary_step(
            percent=10,
            candidate_results=ok_jobs,
            baseline_p95_ms=25.0,
            slo_policy=policy,
            candidate_class_durations_ms={"short": [20.0] * 3, "long": [20.0], "graphical": [20.0]},
        )
        self.assertTrue(passed["slo_passed"])
        self.assertFalse(passed["rollback_triggered"])
        self.assertEqual(passed["breaches"], [])

        # Too few samples -> fail closed
        too_few = evaluate_canary_step(
            percent=10,
            candidate_results=ok_jobs[:2],
            baseline_p95_ms=25.0,
            slo_policy=policy,
        )
        self.assertFalse(too_few["slo_passed"])
        self.assertTrue(too_few["rollback_triggered"])

        # Invalid PDF count > 0 -> fail closed
        invalid_jobs = list(ok_jobs)
        invalid_jobs[0] = {"status": "ok", "_valid_pdf": False, "duration_ms": 20.0}
        invalid_res = evaluate_canary_step(
            percent=50,
            candidate_results=invalid_jobs,
            baseline_p95_ms=25.0,
            slo_policy=policy,
        )
        self.assertFalse(invalid_res["slo_passed"])
        self.assertTrue(invalid_res["rollback_triggered"])
        self.assertTrue(any("invalid_pdf_count" in b for b in invalid_res["breaches"]))

        # p95 regression > 1.25x -> fail closed
        slow_jobs = [{"status": "ok", "_valid_pdf": True, "duration_ms": 100.0} for _ in range(5)]
        slow_res = evaluate_canary_step(
            percent=100,
            candidate_results=slow_jobs,
            baseline_p95_ms=50.0,
            slo_policy=policy,
        )
        self.assertFalse(slow_res["slo_passed"])
        self.assertTrue(any("p95_regression_ratio" in b for b in slow_res["breaches"]))

        # Class p95 ceiling breach -> fail closed
        ceiling_res = evaluate_canary_step(
            percent=100,
            candidate_results=ok_jobs,
            baseline_p95_ms=25.0,
            slo_policy=policy,
            candidate_class_durations_ms={"short": [300.0] * 5},
        )
        self.assertFalse(ceiling_res["slo_passed"])
        self.assertIn("class_p95_ceiling_exceeded", ceiling_res["breaches"])

    def test_missing_classes_and_stratified_sampling(self) -> None:
        import random
        from tools.validation.pilot import evaluate_canary_step, stratified_indices
        policy = self._load_policy()
        jobs = [{"status": "ok", "_valid_pdf": True, "duration_ms": 20.0}] * 5
        for classes in (None, {}, {"short": [20.0] * 5}, {"short": [20.0], "long": [], "graphical": [20.0]}):
            result = evaluate_canary_step(percent=10, candidate_results=jobs, baseline_p95_ms=25,
                slo_policy=policy, candidate_class_durations_ms=classes)
            self.assertFalse(result["slo_passed"])
            self.assertTrue(any(b.startswith("missing_latency_classes:") for b in result["breaches"]))
        workload = [{"latency_class": c} for c in ["short"] * 6 + ["long"] * 2 + ["graphical"] * 2]
        indices = stratified_indices(workload, 10, 5, random.Random(42))
        self.assertEqual(indices, stratified_indices(workload, 10, 5, random.Random(42)))
        self.assertEqual(len(set(indices)), 5)
        self.assertEqual({workload[i]["latency_class"] for i in indices}, {"short", "long", "graphical"})

    def test_rollback_binding_rejects_changed_files_and_wrong_target(self) -> None:
        from bench.release import sha256_file
        from tools.validation.pilot import verify_rollback_binding
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            candidate, baseline, sbom, manifest = (tmp / n for n in ("candidate", "baseline", "sbom", "manifest"))
            candidate.write_bytes(b"candidate")
            baseline.write_bytes(b"baseline")
            generate_sbom(output_path=sbom)
            policy = ROOT / "release" / "slo-policy.json"
            def create(target):
                generate_manifest(binary_path=candidate, sbom_path=sbom, slo_policy_path=policy,
                                  rollback_target_sha256=sha256_file(target), output_path=manifest)
                return sha256_file(manifest)
            def verify(digest, target):
                verify_rollback_binding(manifest_path=manifest, expected_manifest_sha=digest,
                    candidate=candidate, baseline=target, sbom=sbom, policy=policy)
            digest = create(baseline)
            verify(digest, baseline)
            baseline.write_bytes(b"altered")
            with self.assertRaises(ValueError): verify(digest, baseline)
            baseline.write_bytes(b"baseline")
            candidate.write_bytes(b"altered")
            with self.assertRaises(ValueError): verify(digest, baseline)
            candidate.write_bytes(b"candidate")
            wrong = create(candidate)
            with self.assertRaises(ValueError): verify(wrong, baseline)
            with self.assertRaises(ValueError): verify(digest, baseline)
            same = create(candidate)
            verify(same, candidate)
            manifest.write_text("{}")
            with self.assertRaises(ValueError): verify(same, candidate)

    def test_evaluate_rollback_fails_closed_on_missing_trigger_or_bad_recovery(self) -> None:
        from tools.validation.pilot import evaluate_rollback

        policy = self._load_policy()
        faulty = [{"status": "error", "_valid_pdf": False} for _ in range(5)]
        healthy = [{"status": "ok", "_valid_pdf": True} for _ in range(5)]

        ok_rb = evaluate_rollback(faulty_results=faulty, recovery_results=healthy, slo_policy=policy)
        self.assertTrue(ok_rb["passed"])
        self.assertTrue(ok_rb["rollback_triggered"])

        no_trigger = evaluate_rollback(
            faulty_results=healthy, recovery_results=healthy, slo_policy=policy
        )
        self.assertFalse(no_trigger["passed"])
        self.assertFalse(no_trigger["rollback_triggered"])

        bad_recovery = evaluate_rollback(
            faulty_results=faulty, recovery_results=faulty, slo_policy=policy
        )
        self.assertFalse(bad_recovery["passed"])
        self.assertFalse(bad_recovery["recovery_all_valid"])

    def test_p95_uses_nearest_rank_without_dropping_outliers(self) -> None:
        from tools.validation.pilot import _p95_ms

        self.assertEqual(_p95_ms([10.0, 20.0, 30.0, 40.0, 100.0]), 100.0)
        self.assertEqual(_p95_ms([1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 99.0]), 99.0)

    def test_structural_check_fails_closed_when_qpdf_missing(self) -> None:
        from unittest.mock import patch
        from types import SimpleNamespace
        from tools.validation.pilot import _verify_structural

        fake_ok = SimpleNamespace(returncode=0, stdout=b'{"errors": []}', stderr=b"")
        with patch("tools.validation.pilot.subprocess.run", return_value=fake_ok):
            res = _verify_structural(ROOT / "target" / "release" / "ferrink", None, Path("dummy.pdf"))
        self.assertFalse(res["qpdf_checked"])
        self.assertIsNone(res["qpdf_passed"])
        self.assertFalse(res["passed"])

    def test_visual_check_fails_closed_above_threshold(self) -> None:
        from unittest.mock import patch
        from PIL import Image
        from tools.validation.pilot import _verify_visual_vs_weasyprint

        white = Image.new("RGB", (20, 20), "white")
        black = Image.new("RGB", (20, 20), "black")
        with (
            patch("tools.validation.pilot.weasyprint.HTML") as mock_html,
            patch("tools.validation.pilot._render_pdf_pages_pil", side_effect=[[black], [white]]),
        ):
            mock_html.return_value.write_pdf.return_value = b"%PDF-1.7"
            res = _verify_visual_vs_weasyprint(
                b"%PDF-1.7", b"<p>x</p>", max_visual_diff=0.05
            )
        self.assertTrue(res["page_count_match"])
        self.assertEqual(res["max_page_diff_fraction"], 1.0)
        self.assertFalse(res["passed"])

    def test_pilot_and_evidence_reports_are_consistent_and_hashed(self) -> None:
        import hashlib

        pilot_path = ROOT / "tests" / "evidence" / "pilot-report.json"
        evidence_path = ROOT / "tests" / "evidence" / "resilience-verification.json"
        local_res_path = ROOT / "tests" / "evidence" / "resilience-local.json"
        reg_path = ROOT / "fuzz" / "regressions" / "fuzz_asset_decoders" / "crash-data-uri-utf8-boundary"

        pilot = json.loads(pilot_path.read_text(encoding="utf-8"))
        self.assertTrue(pilot["passed"])
        expected_pilot_sha = pilot["evidence_sha256"]
        pilot_unsigned = {k: v for k, v in pilot.items() if k != "evidence_sha256"}
        computed_pilot_sha = hashlib.sha256(
            json.dumps(pilot_unsigned, sort_keys=True).encode("utf-8")
        ).hexdigest()
        self.assertEqual(computed_pilot_sha, expected_pilot_sha)
        self.assertEqual(
            pilot["slo_policy_sha256"],
            hashlib.sha256((ROOT / "release" / "slo-policy.json").read_bytes()).hexdigest(),
        )
        self.assertEqual(
            pilot["catalog_sha256"],
            hashlib.sha256((ROOT / "tests" / "corpus" / "real" / "catalog.json").read_bytes()).hexdigest(),
        )
        self.assertEqual(pilot["workload_summary"]["real_corpus_templates"], 6)
        self.assertEqual(pilot["workload_summary"]["deterministic_fixtures"], 4)
        self.assertTrue(pilot["observability_and_privacy"]["pii_probes_triggered"])
        self.assertEqual(pilot["observability_and_privacy"]["pii_probe_leaks"], [])
        self.assertTrue(pilot["fault_injection_rollback"]["recovery_structurally_valid"])
        self.assertTrue(pilot["separate_fidelity_verification"]["passed"])
        for fixture in pilot["separate_fidelity_verification"]["deterministic_fixtures"]:
            self.assertTrue(fixture["visual"]["passed"])

        evidence = json.loads(evidence_path.read_text(encoding="utf-8"))
        self.assertTrue(evidence["passed"])
        self.assertTrue(evidence["determinism"]["all_targets_matched"])
        self.assertEqual(evidence["determinism"]["divergences"], [])
        targets = evidence["determinism"]["targets"]
        self.assertEqual(len(targets), 4)
        fixture_sets = [t["fixtures"] for t in targets.values()]
        for fs in fixture_sets[1:]:
            self.assertEqual(fs, fixture_sets[0])
        self.assertTrue(len(evidence["determinism"]["artifacts"]) == 5)
        self.assertTrue(evidence["fuzzing"]["post_fix_run"]["all_targets_passed"])
        self.assertEqual(evidence["fuzzing"]["post_fix_run"]["target_count"], 5)
        self.assertEqual(len(evidence["fuzzing"]["post_fix_run"]["head_sha"]), 40)
        self.assertEqual(
            evidence["fuzzing"]["initial_run"]["regression_input_sha256"],
            hashlib.sha256(reg_path.read_bytes()).hexdigest(),
        )
        self.assertTrue(evidence["resilience"]["local_namespace_verified"]["net_ns_available"])
        self.assertTrue(evidence["resilience"]["local_namespace_verified"]["mount_ns_verified"])
        self.assertTrue(evidence["resilience"]["local_namespace_verified"]["qpdf_checked"])
        self.assertTrue(evidence["resilience"]["local_namespace_verified"]["pdfium_checked"])
        self.assertEqual(
            evidence["resilience"]["local_namespace_verified"]["report_sha256"],
            hashlib.sha256(local_res_path.read_bytes()).hexdigest(),
        )
        pilot_file_sha = hashlib.sha256(pilot_path.read_bytes()).hexdigest()
        self.assertEqual(evidence["pilot"]["report_sha256"], pilot_file_sha)
        self.assertEqual(
            evidence["determinism"]["separate_fidelity_source"]["report_sha256"], pilot_file_sha
        )
        self.assertEqual(evidence["pilot"]["evidence_sha256"], pilot["evidence_sha256"])
        self.assertTrue(len(evidence["gaps_and_limitations"]) >= 5)


if __name__ == "__main__":
    unittest.main()

