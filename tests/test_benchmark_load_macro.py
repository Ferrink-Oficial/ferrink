"""Macro load tests exercising all M5 load classes with real worker subprocesses.

Covers closed, open (Poisson, burst, ramp/saturation), cold, warm, sustained
duration, and variable concurrency, verifying useful throughput, queue/service
and end-to-end p50/p95/p99, cgroup memory fields, failures, and raw job data.
"""

from pathlib import Path
import shlex
import sys
import tempfile
import unittest

from reportlab.pdfgen import canvas

from pdfbench.audit import audit_result
from pdfbench.corpus import Fixture
from pdfbench.performance import open_trial, trial


LOAD_WORKER = '''
import json, sys, time
from pathlib import Path

valid_pdf = Path(sys.argv[1]).read_bytes()
delay_s = float(sys.argv[2])
for line in sys.stdin:
    json.loads(line)
    if delay_s > 0:
        time.sleep(delay_s)
    sys.stdout.buffer.write(str(len(valid_pdf)).encode() + b"\\n" + valid_pdf)
    sys.stdout.buffer.flush()
'''


def _make_valid_pdf(path: Path) -> None:
    pdf = canvas.Canvas(str(path))
    pdf.drawString(50, 750, "LOAD_OK")
    pdf.showPage()
    pdf.save()


class LoadMacroTests(unittest.TestCase):
    def test_all_load_classes_report_metrics_and_raw_data(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            valid_pdf = base / "valid.pdf"
            _make_valid_pdf(valid_pdf)
            script = base / "load_worker.py"
            script.write_text(LOAD_WORKER, encoding="utf-8")
            html = base / "doc.html"
            html.write_text("<p>LOAD_OK</p>", encoding="utf-8")
            fixture = Fixture("doc", "load test", html, min_pages=1, max_pages=1,
                              required_text=("LOAD_OK",), page_counter=False)

            fast_cmd = shlex.join([sys.executable, str(script), str(valid_pdf), "0.0"])
            slow_cmd = shlex.join([sys.executable, str(script), str(valid_pdf), "0.03"])

            base_opts = {
                "candidate": fast_cmd, "chromium": None, "warmup": 0, "jobs": 4,
                "seconds": 0, "timeout": 15, "sample_ms": 10, "vcpus": 1, "memory_gib": 1,
                "cpu_rate": 0.0, "memory_rate": 0.0, "temperature": "warm",
            }

            # 1. Closed warm, sustained (--seconds > 0), variable concurrency (1 and 2 workers).
            for workers, seconds in [(1, 0.2), (2, 0.0)]:
                audit_dir = base / f"closed-{workers}"
                audit_dir.mkdir()
                opts = {**base_opts, "seconds": seconds, "audit_directory": str(audit_dir)}
                res = trial("candidate", [html], workers, opts)
                audit = audit_result(res, [fixture])
                self.assertFalse(res["timed_out"])
                self.assertIsNone(res["batch_error"])
                self.assertGreaterEqual(res["elapsed_s"], seconds)
                self.assertEqual(audit["valid"], res["attempts"])
                self.assertGreater(res["pdf_per_s"], 0)
                for key in ("p50_ms", "p95_ms", "p99_ms", "cgroup_memory", "jobs"):
                    self.assertIn(key, res)
                    self.assertIsNotNone(res[key])

            # 2. Cold closed workload.
            cold_dir = base / "cold"
            cold_dir.mkdir()
            cold_res = trial("candidate", [html], 1, {**base_opts, "temperature": "cold",
                                                      "jobs": 2, "audit_directory": str(cold_dir)})
            cold_audit = audit_result(cold_res, [fixture])
            self.assertEqual(cold_audit["valid"], 2)
            self.assertIsNotNone(cold_res["startup_ms_by_worker"])
            self.assertIsNotNone(cold_res["first_pdf_ms_by_worker"])

            # 3. Open workloads: Poisson, burst, and ramp (with queueing/saturation on slow worker).
            for pattern, cmd, rate in [
                ("poisson", fast_cmd, 50.0),
                ("burst", slow_cmd, 100.0),
                ("ramp", fast_cmd, 80.0),
            ]:
                open_dir = base / f"open-{pattern}"
                open_dir.mkdir()
                opts = {**base_opts, "candidate": cmd, "jobs": 4, "arrival_rate": rate,
                        "arrival_pattern": pattern, "seed": 11, "audit_directory": str(open_dir)}
                res = open_trial("candidate", [html], 1, opts)
                audit = audit_result(res, [fixture])
                self.assertFalse(res["timed_out"])
                self.assertEqual(audit["valid"], 4)
                self.assertEqual(len(res["jobs"]), 4)
                for key in ("p50_ms", "p95_ms", "p99_ms",
                            "service_p50_ms", "service_p95_ms", "service_p99_ms",
                            "queue_p50_ms", "queue_p95_ms", "queue_p99_ms",
                            "cgroup_memory"):
                    self.assertIn(key, res)
                    self.assertIsNotNone(res[key])
                if pattern == "burst":
                    # Simultaneous arrivals on 1 slow worker produce measurable queue wait.
                    self.assertGreater(res["queue_p95_ms"], 10.0)


if __name__ == "__main__":
    unittest.main()
