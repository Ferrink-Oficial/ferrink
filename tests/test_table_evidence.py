"""Failure accounting for the M3 benchmark report."""
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from table_benchmark import attempt, parse_metrics, parse_resources, summarize
from tests.fidelity.invoice import corpus


class TableBenchmarkEvidenceTest(unittest.TestCase):
    def test_process_resources_and_invalid_values(self):
        self.assertEqual(parse_resources("1.25\t0.02\t42\n"), {
            "user_ns": 1250000000, "system_ns": 20000000, "peak_rss_bytes": 43008,
        })
        for raw in ("", "NaN\t0\t1", "-1\t0\t1", "0\t0\t-1", "0\tbad\t1"):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                parse_resources(raw)

    def test_distribution_excludes_failed_attempts_but_counts_them(self):
        rows = [{"fixture": "a", "mode": "x", "result": "semantic-pass",
                 "metrics": {"total_ns": value}} for value in (10, 20, 30, 40)]
        rows.append({"fixture": "a", "mode": "x", "result": "failure"})
        summary, = summarize(rows)
        self.assertEqual(summary["attempts"], 5)
        distribution = summary["total_ns_distribution_of_semantic_passes"]
        for key, expected in {"sample_count": 4, "p50": 25, "p95": 38.5,
                              "p99": 39.7, "iqr": 15}.items():
            self.assertAlmostEqual(distribution[key], expected)

    def test_missing_native_stage_data_and_duplicate_metrics_fail(self):
        with self.assertRaisesRegex(ValueError, "missing"):
            parse_metrics("total_ns\t10\n", native=True)
        with self.assertRaisesRegex(ValueError, "duplicate"):
            parse_metrics("total_ns\t10\ntotal_ns\t20\n", native=False)

    def test_pdf_reader_error_and_timeout_remain_in_attempt_count(self):
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp) / "broken.pdf"
            fixture = corpus.Fixture("table", "Test fixture", Path(temp) / "source.html")
            output.write_bytes(b"%PDF-1.7\n%%EOF\n")
            def fake_run(command, **kwargs):
                Path(command[command.index("-o") + 1]).write_text("0.01\t0.00\t10")
                return subprocess.CompletedProcess(args=[], returncode=0, stdout="total_ns\t10", stderr="")

            with patch("table_benchmark.subprocess.run", side_effect=fake_run):
                failure = attempt("weasyprint", fixture, output, {})
            with patch("table_benchmark.subprocess.run", side_effect=subprocess.TimeoutExpired([], 90)):
                timeout = attempt("weasyprint", fixture, output, {})
        self.assertEqual(failure["result"], "failure")
        self.assertEqual(timeout["result"], "timeout")
        summary, = summarize([failure, timeout])
        self.assertEqual(summary["attempts"], 2)
        self.assertEqual(summary["semantic_passes"], 0)
        self.assertEqual(summary["timeouts"], 1)
        self.assertEqual(summary["median_metrics_of_semantic_passes"], {})
