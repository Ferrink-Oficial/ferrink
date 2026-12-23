from __future__ import annotations

import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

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
            tmpl.write_text(preflight.DEFAULT_TEMPLATE.read_text())
            report = preflight.run_preflight(
                template_path=tmpl,
                candidate_path=Path(tmp) / "missing-pdf-worker",
            )
            self.assertFalse(report["gate_approved"])
            self.assertEqual(report["status"], "not_dedicated_runner")
            self.assertIn("tools", report["failed_checks"])
            self.assertEqual(report["template_id"], "m5-dedicated-gate-v1")

    def test_template_fail_closed_with_healthy_host_and_cli_status(self) -> None:
        original = json.loads(preflight.DEFAULT_TEMPLATE.read_text())
        variants = [None, "{", "[]", json.dumps({}), json.dumps({**original, "schema_version": 2}),
                    json.dumps({**original, "acceptance_criteria": {"x": 1}}),
                    json.dumps({**original, "execution_commands": []}),
                    json.dumps({**original, "execution_commands": ["echo hi"]}),
                    json.dumps({**original, "execution_commands": original["execution_commands"][:-1] + ["python3 -m bench nope"]}),
                    json.dumps({**original, "execution_commands": original["execution_commands"][:-1] + ["python3 -m bench archive --bad"]})]
        with tempfile.TemporaryDirectory() as td, \
             patch.object(preflight, "_check_cgroup", return_value={"ok": True}), \
             patch.object(preflight, "_check_cpu_affinity", return_value={"ok": True}), \
             patch.object(preflight, "_check_cpu_governor", return_value={"ok": True}), \
             patch.object(preflight, "_check_loadavg", return_value={"ok": True}), \
             patch.object(preflight, "_check_tools", return_value={"ok": True}):
            p = Path(td)/"template.json"
            for text in variants:
                if p.exists(): p.unlink()
                if text is not None: p.write_text(text)
                report = preflight.run_preflight(template_path=p)
                self.assertEqual(report["status"], "not_dedicated_runner", text)
                self.assertIn("template", report["failed_checks"])
                self.assertFalse(report["gate_approved"])
                with patch("builtins.print"):
                    self.assertEqual(preflight.main(["--template", str(p)]), 1)
            p.write_text(json.dumps(original))
            report = preflight.run_preflight(template_path=p)
            self.assertEqual(report["status"], "ready_for_dedicated_gate")
            self.assertFalse(report["gate_approved"])
            with patch("builtins.print"):
                self.assertEqual(preflight.main(["--template", str(p)]), 0)


if __name__ == "__main__":
    unittest.main()
