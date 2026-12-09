"""Micro and macro instrumentation tests for M5.

Micro: simulated clock, failure/fallback counters, and exact latency aggregation.
Macro: inject corrupt PDF output, timeout, and fallback in real worker
subprocesses and verify that none disappear from denominators or costs.
"""

import hashlib
from pathlib import Path
import shlex
import sys
import tempfile
import unittest

from reportlab.pdfgen import canvas

from pdfbench.audit import audit_result
from pdfbench.comparison import comparison_report
from pdfbench.corpus import Fixture
from pdfbench.ledger import build_ledger
from pdfbench.performance import arrival_schedule, execute_render, open_trial, percentile, trial
from pdfbench.plan import canonical_json


FAULT_WORKER = '''
import json, sys, time
from pathlib import Path

valid_pdf = Path(sys.argv[1]).read_bytes()
mode = sys.argv[2]
count = 0
for line in sys.stdin:
    json.loads(line)
    count += 1
    if mode == "corrupt_and_fallback":
        if count == 1:
            pdf = valid_pdf
        elif count == 2:
            # Syntactically framed PDF that fails structural/semantic audit.
            pdf = b"%PDF-1.7\\ncorrupted body\\n%%EOF\\n"
        else:
            # Primary render fails -> triggers fallback renderer.
            sys.stdout.buffer.write(b"0\\n")
            sys.stdout.buffer.flush()
            continue
    elif mode == "timeout":
        if count == 1:
            pdf = valid_pdf
        else:
            time.sleep(3)
            pdf = valid_pdf
    else:
        pdf = valid_pdf
    sys.stdout.buffer.write(str(len(pdf)).encode() + b"\\n" + pdf)
    sys.stdout.buffer.flush()
'''


def _make_valid_pdf(path: Path) -> bytes:
    pdf = canvas.Canvas(str(path))
    pdf.drawString(50, 750, "REQUIRED_TEXT")
    pdf.showPage()
    pdf.save()
    return path.read_bytes()


class InstrumentationMicroTests(unittest.TestCase):
    def test_simulated_clock_aggregation_and_fallback_counter(self):
        # Simulated clock arrivals, queue waits, service times, and failure/fallback outcomes.
        arrivals = arrival_schedule(5, 2.0, seed=42, pattern="poisson")
        self.assertEqual(arrivals, arrival_schedule(5, 2.0, seed=42, pattern="poisson"))
        self.assertEqual(arrivals[0], 0.0)
        self.assertTrue(all(b >= a for a, b in zip(arrivals, arrivals[1:])))

        # Known simulated service and queue latencies (in ms) with nearest-rank percentiles.
        service_ms = [10.0, 20.0, 30.0, 40.0, 100.0]
        self.assertAlmostEqual(percentile(service_ms, 0.50), 30.0)
        self.assertAlmostEqual(percentile(service_ms, 0.95), 100.0)
        self.assertAlmostEqual(percentile(service_ms, 0.99), 100.0)

        # Fallback counter and error preservation on execute_render.
        def failing_primary(_path, _html):
            raise RuntimeError("unsupported feature")

        def ok_fallback(_path, _html):
            return b"%PDF-1.7\n%%EOF\n", None

        def failing_fallback(_path, _html):
            raise ValueError("fallback crashed")

        pdf, profile, error, fb, primary_err = execute_render(failing_primary, ok_fallback, Path("a.html"), "<p/>")
        self.assertEqual(pdf, b"%PDF-1.7\n%%EOF\n")
        self.assertIsNone(profile)
        self.assertIsNone(error)
        self.assertTrue(fb)
        self.assertIn("unsupported feature", primary_err)

        pdf2, _, error2, fb2, primary_err2 = execute_render(failing_primary, failing_fallback, Path("a.html"), "<p/>")
        self.assertIsNone(pdf2)
        self.assertTrue(fb2)
        self.assertIn("Fallback failed", error2)
        self.assertIn("unsupported feature", primary_err2)


class InstrumentationMacroTests(unittest.TestCase):
    def test_corruption_timeout_and_fallback_remain_in_denominators_and_costs(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            valid_pdf_path = base / "valid.pdf"
            _make_valid_pdf(valid_pdf_path)
            script = base / "fault_worker.py"
            script.write_text(FAULT_WORKER, encoding="utf-8")
            html = base / "doc.html"
            html.write_text("<p>REQUIRED_TEXT</p>", encoding="utf-8")
            fixture = Fixture("doc", "fault test", html, min_pages=1, max_pages=1,
                              required_text=("REQUIRED_TEXT",), page_counter=False)

            fallback_cmd = shlex.join([sys.executable, str(script), str(valid_pdf_path), "valid"])
            corrupt_fb_cmd = shlex.join([sys.executable, str(script), str(valid_pdf_path), "corrupt_and_fallback"])
            timeout_cmd = shlex.join([sys.executable, str(script), str(valid_pdf_path), "timeout"])

            # 1. Inject corruption (job 2) + fallback (job 3) in a real cold closed batch.
            audit_dir_1 = base / "audit1"
            audit_dir_1.mkdir()
            opts_1 = {
                "candidate": corrupt_fb_cmd, "chromium": None, "warmup": 0, "jobs": 3,
                "seconds": 0, "timeout": 10, "sample_ms": 10, "vcpus": 1, "memory_gib": 1,
                "cpu_rate": 0.0, "memory_rate": 0.0, "temperature": "cold",
                "audit_directory": str(audit_dir_1),
                "fallback_engine": "candidate", "fallback_candidate": fallback_cmd,
            }
            res_1 = trial("candidate", [html], 1, opts_1)
            audit_1 = audit_result(res_1, [fixture])
            res_1["audit"] = audit_1
            self.assertEqual(audit_1["mode"], "full")
            self.assertEqual(res_1["attempts"], 3)
            self.assertEqual(res_1["fallbacks"], 1)
            self.assertEqual(audit_1["audited"], 3)
            # Job 1 valid, job 2 corrupt (invalid in audit), job 3 fallback valid -> 2 valid of 3 attempts.
            self.assertEqual(audit_1["valid"], 2)
            self.assertEqual(sum(j["audit_status"] == "invalid" for j in res_1["jobs"]), 1)
            fb_jobs = [j for j in res_1["jobs"] if j["fallback"]]
            self.assertEqual(len(fb_jobs), 1)
            self.assertEqual(fb_jobs[0]["fallback_engine"], "candidate")
            self.assertIsNotNone(fb_jobs[0]["primary_error"])

            # 2. Inject timeout in a real open batch.
            audit_dir_2 = base / "audit2"
            audit_dir_2.mkdir()
            opts_2 = {
                "candidate": timeout_cmd, "chromium": None, "warmup": 0, "jobs": 3,
                "seconds": 0, "timeout": 1, "sample_ms": 10, "vcpus": 1, "memory_gib": 1,
                "cpu_rate": 0.0, "memory_rate": 0.0, "temperature": "cold",
                "arrival_rate": 100.0, "arrival_pattern": "burst", "seed": 7,
                "audit_directory": str(audit_dir_2),
            }
            res_2 = open_trial("candidate", [html], 1, opts_2)
            audit_2 = audit_result(res_2, [fixture])
            res_2["audit"] = audit_2
            self.assertTrue(res_2["timed_out"])
            self.assertEqual(res_2["attempts"], 2)
            self.assertEqual(audit_2["attempts"], 2)
            self.assertEqual(audit_2["valid"], 1)

            # 3. Verify ledger and comparison retain all attempts, fallbacks, timeouts, and costs.
            batches = [
                {"case": "doc", "engine": "candidate", "workers": 1, "repeat": 1},
                {"case": "doc", "engine": "candidate", "workers": 1, "repeat": 2},
                {"case": "doc", "engine": "weasyprint", "workers": 1, "repeat": 1},
                {"case": "doc", "engine": "weasyprint", "workers": 1, "repeat": 2},
            ]
            plan = {"batches": batches}
            digest = hashlib.sha256(canonical_json(plan)).hexdigest()
            ref_job = {"job_id": "0-0", "attempt": 1, "audit_status": "valid"}
            ref_res = {"case": "doc", "engine": "weasyprint", "workers": 1, "attempts": 3,
                       "jobs": [ref_job, ref_job, ref_job],
                       "audit": {"attempts": 3, "audited": 3, "valid": 3},
                       "p95_ms": 20.0, "elapsed_s": 0.5, "timed_out": False, "dispatch_missed": 0}
            results_doc = {
                "plan": plan,
                "plan_sha256": digest,
                "results": [
                    {**res_1, "case": "doc", "engine": "candidate", "workers": 1, "repeat": 1},
                    {**res_2, "case": "doc", "engine": "candidate", "workers": 1, "repeat": 2},
                    {**ref_res, "repeat": 1},
                    {**ref_res, "repeat": 2},
                ],
            }
            zero_costs = {"startup": 1.0, "idle": 0.0, "queue": 0.0, "processing": 2.0, "storage": 0.0, "other": 0.0}
            costs = [{**batch, "costs": zero_costs} for batch in batches]
            coverage = {"doc": {"candidate": True, "weasyprint": True}}
            ledger = build_ledger(results_doc, costs, coverage)
            cand_r1 = next(r for r in ledger["records"] if r["engine"] == "candidate" and r["repeat"] == 1)
            cand_r2 = next(r for r in ledger["records"] if r["engine"] == "candidate" and r["repeat"] == 2)
            self.assertEqual(cand_r1["attempts"], 3)
            self.assertEqual(cand_r1["valid"], 2)
            self.assertEqual(cand_r1["fallbacks"], 1)
            self.assertEqual(cand_r1["costs"]["processing"], 2.0)
            self.assertTrue(cand_r2["timed_out"])
            self.assertEqual(cand_r2["attempts"], 2)
            self.assertEqual(cand_r2["valid"], 1)

            # Comparison must fail closed (inconclusive) when a batch timed out.
            comp = comparison_report(
                ledger["records"], candidate="candidate", references=("weasyprint",),
                coverage=coverage, seed=7, resamples=200, confidence=0.95,
            )
            entry = comp["comparisons"][0]
            self.assertEqual(entry["status"], "inconclusive")
            self.assertTrue(any("batch failed" in reason for reason in entry["reasons"]))

            # With two completed batches containing corrupt PDFs + fallbacks, the full cost of
            # all attempts (including the invalid corrupt PDF) stays in the denominator.
            completed_records = [
                cand_r1,
                {**cand_r1, "repeat": 2},
                next(r for r in ledger["records"] if r["engine"] == "weasyprint" and r["repeat"] == 1),
                next(r for r in ledger["records"] if r["engine"] == "weasyprint" and r["repeat"] == 2),
            ]
            comp_ok = comparison_report(
                completed_records, candidate="candidate", references=("weasyprint",),
                coverage=coverage, seed=7, resamples=200, confidence=0.95,
            )
            entry_ok = comp_ok["comparisons"][0]
            self.assertEqual(entry_ok["status"], "compared")
            # Candidate: cost 6.0 / 4 valid -> 1500.0/1k; reference: cost 6.0 / 6 valid -> 1000.0/1k => ratio 1.5.
            self.assertAlmostEqual(entry_ok["comparison"]["cost_ratio"], 1.5)
            self.assertFalse(entry_ok["comparison"]["thresholds_met"])
            self.assertFalse(entry_ok["comparison"]["latency_gate_eligible"])


if __name__ == "__main__":
    unittest.main()
