"""Validation tests for the M5 intermediate static native baseline (#38)."""
import json
import math
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

from bench import archive

ROOT = Path(__file__).resolve().parents[1]
BASELINE_DIR = ROOT / "bench/baseline/static-native"
INDEX_PATH = ROOT / "bench/baseline/static-native-index.json"
GATE_TEMPLATE_PATH = ROOT / "bench/baseline/m5-dedicated-gate-template.json"


class M5StaticBaselineTests(unittest.TestCase):
    def test_archive_sha256_index_verifies_and_rejects_tampering(self) -> None:
        proc = subprocess.run(
            [sys.executable, "-m", "bench", "archive", str(BASELINE_DIR), "--verify", str(INDEX_PATH)],
            cwd=str(ROOT),
            capture_output=True,
            text=True,
            timeout=30,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertEqual(list(BASELINE_DIR.rglob("*.pdf")), [], "no binary PDFs may live in baseline archive")

        # Real negative tests against bench.archive.verify_index on temp copy.
        with tempfile.TemporaryDirectory() as tmp:
            copy_dir = Path(tmp) / "static-native"
            shutil.copytree(BASELINE_DIR, copy_dir)
            index = json.loads(INDEX_PATH.read_text(encoding="utf-8"))

            # Tampered byte must fail verification.
            summary = copy_dir / "summary.md"
            summary.write_text(summary.read_text(encoding="utf-8") + "\ntampered\n", encoding="utf-8")
            with self.assertRaises(ValueError):
                archive.verify_index(copy_dir, index)

            # Restoring summary and adding an extra PDF must fail verification.
            shutil.copy2(BASELINE_DIR / "summary.md", summary)
            (copy_dir / "unexpected.pdf").write_bytes(b"%PDF-1.7\n%%EOF\n")
            with self.assertRaises(ValueError):
                archive.verify_index(copy_dir, index)

    def test_raw_results_csv_and_job_metrics_are_complete_and_finite(self) -> None:
        data = json.loads((BASELINE_DIR / "results.json").read_text(encoding="utf-8"))
        rows = data["results"]
        self.assertEqual(len(rows), 102)
        csv_lines = (BASELINE_DIR / "results.csv").read_text(encoding="utf-8").strip().splitlines()
        self.assertEqual(len(csv_lines), 103)  # header + 102 rows

        engines = {r["engine"] for r in rows}
        self.assertEqual(engines, {"candidate", "weasyprint", "chromium"})
        for row in rows:
            self.assertGreaterEqual(row["attempts"], 1)
            self.assertEqual(row["audit"]["attempts"], row["attempts"])
            self.assertEqual(row["audit"]["audited"], row["attempts"])
            for field in ("p50_ms", "p95_ms", "p99_ms", "valid_pdf_per_s", "peak_pss_mib", "peak_rss_mib"):
                val = row[field]
                self.assertIsNotNone(val, f"missing {field} in {row['case']}/{row['engine']}")
                self.assertTrue(math.isfinite(val), f"non-finite {field} in {row['case']}/{row['engine']}")
            self.assertEqual(len(row["jobs"]), row["attempts"])
            for job in row["jobs"]:
                self.assertEqual(job["audit_status"], "valid")
                self.assertTrue(math.isfinite(job["service_ms"]))
                self.assertTrue(math.isfinite(job["queue_ms"]))

    def test_separate_fidelity_audit_ledger_comparison_and_gate_preservation(self) -> None:
        results = json.loads((BASELINE_DIR / "results.json").read_text(encoding="utf-8"))
        ledger = json.loads((BASELINE_DIR / "ledger.json").read_text(encoding="utf-8"))
        comparison = json.loads((BASELINE_DIR / "comparison/comparison.json").read_text(encoding="utf-8"))
        audit = json.loads((BASELINE_DIR / "fidelity-audit.json").read_text(encoding="utf-8"))

        # Plan hash consistency across artifacts.
        self.assertEqual(results["plan_sha256"], ledger["plan_sha256"])
        self.assertEqual(results["plan_sha256"], comparison["plan_sha256"])

        # Fail-closed coverage and comparison state preserved.
        for case_name, eng_map in ledger["coverage"].items():
            for eng_name, cov in eng_map.items():
                self.assertIsNone(cov, f"expected conservative null coverage for {case_name}/{eng_name}")
        self.assertEqual(len(comparison["comparisons"]), 34)
        for comp in comparison["comparisons"]:
            self.assertEqual(comp["status"], "inconclusive")

        # Intermediate baseline metadata must explicitly keep M5 open.
        self.assertIs(audit["dedicated_runner"], False)
        self.assertIs(audit["m8_js_runtime_included"], False)
        self.assertIs(audit["m5_gate_closed"], False)
        self.assertEqual(audit["case_count"], 17)
        self.assertTrue(audit["all_structural_ok"])
        for case in audit["cases"]:
            self.assertTrue(case["textual"]["pypdf_nonempty"])
            self.assertTrue(case["textual"]["pdfium_nonempty"])
            self.assertTrue(case["structural"]["iso32000_valid"])
            self.assertTrue(case["structural"]["qpdf_ok"])
            self.assertEqual(case["structural"]["pypdf_pages"], case["structural"]["pdfium_pages"])
            vis = case["visual_vs_weasyprint"]
            self.assertIn("same_text_by_page", vis)
            self.assertIsNotNone(vis["visual_changed_fraction_max"])
            self.assertIsNotNone(vis["word_position_displacement_p95_pt"])
            self.assertIsNotNone(vis["matched_word_positions_ratio"])

        # Dedicated gate template keeps #39 and #5 open and requires #36.
        tpl = json.loads(GATE_TEMPLATE_PATH.read_text(encoding="utf-8"))
        self.assertIn("#39", tpl["blocks_issues"])
        self.assertIn("#5", tpl["blocks_issues"])
        self.assertEqual(tpl["acceptance_criteria"]["cost_ratio_upper_bound"], 0.8)
        self.assertEqual(tpl["acceptance_criteria"]["p95_ratio_upper_bound"], 1.0)
        self.assertIn("scripted-summary", tpl["population"]["dynamic_cases_pending_m8"])


if __name__ == "__main__":
    unittest.main()
