from __future__ import annotations

import json
from pathlib import Path
import tempfile
import unittest

from bench import preflight


class PreflightTests(unittest.TestCase):
    def test_cpu_governor_reports_non_performance_and_missing(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            missing = preflight._check_cpu_governor(root)
            self.assertFalse(missing["ok"])

            gov = root / "cpu0" / "cpufreq" / "scaling_governor"
            gov.parent.mkdir(parents=True)
            gov.write_text("powersave\n")
            non_perf = preflight._check_cpu_governor(root)
            self.assertFalse(non_perf["ok"])
            self.assertIn("powersave", non_perf["reason"])

            gov.write_text("performance\n")
            perf = preflight._check_cpu_governor(root)
            self.assertTrue(perf["ok"])

    def test_loadavg_thresholds(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "loadavg"
            p.write_text("0.12 0.20 0.15 1/100 1234\n")
            self.assertTrue(preflight._check_loadavg(p)["ok"])

            p.write_text("2.45 1.80 1.20 4/100 1234\n")
            self.assertFalse(preflight._check_loadavg(p)["ok"])

    def test_run_preflight_never_approves_gate(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmpl = Path(tmp) / "gate.json"
            tmpl.write_text(
                json.dumps(
                    {
                        "template_id": "test-gate",
                        "blocks_issues": ["#39", "#5"],
                        "execution_commands": ["echo hi"],
                    }
                )
            )
            report = preflight.run_preflight(
                template_path=tmpl,
                candidate_path=Path(tmp) / "missing-pdf-worker",
            )
            self.assertFalse(report["gate_approved"])
            self.assertEqual(report["status"], "not_dedicated_runner")
            self.assertIn("tools", report["failed_checks"])
            self.assertEqual(report["template_id"], "test-gate")


if __name__ == "__main__":
    unittest.main()
