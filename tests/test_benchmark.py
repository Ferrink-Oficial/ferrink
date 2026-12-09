import json
from pathlib import Path
import shlex
import sys
import tempfile
import unittest

from PIL import Image

from pdfbench.corpus import Fixture, load
from pdfbench.engines import check_pdf, renderer
from pdfbench.fidelity import Page, page_difference, semantic_errors
from pdfbench.performance import arrival_schedule, open_trial, percentile, rate_cost, trial


# A protocol fixture whose only purpose is exercising framing and orchestration.
FAKE_WORKER = """
import json
import sys
payload = b'%PDF-1.7\\n%%EOF\\n'
for line in sys.stdin:
    assert json.loads(line)['path']
    sys.stdout.buffer.write(str(len(payload)).encode() + b'\\n' + payload)
    sys.stdout.buffer.flush()
"""


class BenchmarkTests(unittest.TestCase):
    def test_percentile_and_cost(self):
        self.assertEqual(percentile([3, 1, 2, 4], .5), 2)
        self.assertEqual(percentile([3, 1, 2, 4], .95), 4)
        self.assertAlmostEqual(rate_cost(5, 1, .5, .000024, .0000025), .00505)

    def test_seeded_arrivals_and_invalid_rates(self):
        self.assertEqual(arrival_schedule(4, 2, 3, "burst"), [0, 0, 0, 0])
        self.assertEqual(arrival_schedule(3, 2, 3, "ramp"), [0, 1, 2 ** .5])
        self.assertEqual(arrival_schedule(1, 2, 3), [0])
        self.assertEqual(arrival_schedule(5, 2, 3), arrival_schedule(5, 2, 3))
        self.assertNotEqual(arrival_schedule(5, 2, 3), arrival_schedule(5, 2, 4))
        self.assertTrue(all(a < b for a, b in zip(arrival_schedule(5, 2, 3),
                                                  arrival_schedule(5, 2, 3)[1:])))
        for count, rate in ((0, 1), (1, 0), (1, float("nan"))):
            with self.assertRaises(ValueError):
                arrival_schedule(count, rate, 3)

    def test_open_load_tracks_all_attempts(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            candidate = base / "candidate.py"
            candidate.write_text(FAKE_WORKER, encoding="utf-8")
            path = base / "fixture.html"
            path.write_text("<p>Sample</p>", encoding="utf-8")
            options = {"candidate": shlex.join([sys.executable, str(candidate)]),
                       "chromium": None, "warmup": 0, "jobs": 4, "arrival_rate": 100,
                       "seed": 4, "timeout": 10, "sample_ms": 10, "vcpus": 1,
                       "memory_gib": 1, "cpu_rate": .000024, "memory_rate": .0000025}
            result = open_trial("candidate", [path], 2, options)
            self.assertEqual(result["attempts"], 4)
            self.assertEqual(result["pdfs"], 4)
            self.assertEqual([job["job_id"] for job in result["jobs"]], ["0", "1", "2", "3"])
            for job in result["jobs"]:
                self.assertGreaterEqual(job["queue_ms"], 0)
                self.assertGreaterEqual(job["service_ms"], 0)
                self.assertGreaterEqual(job["end_s"], job["start_s"])
            self.assertGreaterEqual(result["p95_ms"], result["service_p95_ms"])

    def test_open_load_timeout_keeps_submitted_and_unarrived_jobs(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            candidate = base / "slow.py"
            candidate.write_text(FAKE_WORKER.replace("import sys", "import sys\nimport time\nn = 0").replace(
                "    assert json.loads(line)['path']", "    n += 1\n    if n > 1: time.sleep(2)\n    assert json.loads(line)['path']"), encoding="utf-8")
            path = base / "fixture.html"
            path.write_text("<p>Sample</p>", encoding="utf-8")
            options = {"candidate": shlex.join([sys.executable, str(candidate)]),
                       "chromium": None, "warmup": 0, "jobs": 4, "arrival_rate": .01,
                       "seed": 4, "timeout": 1, "sample_ms": 10, "vcpus": 1,
                       "memory_gib": 1, "cpu_rate": .000024, "memory_rate": .0000025}
            result = open_trial("candidate", [path], 1, options)
            self.assertTrue(result["timed_out"])
            self.assertEqual(result["scheduled"], 4)
            self.assertEqual(result["attempts"], 1)
            self.assertEqual(result["not_arrived"], 3)
            self.assertEqual(result["render_failures"], 1)
            self.assertEqual(len(result["jobs"]), 4)
            self.assertIsNone(result["modeled_usd_per_1000"])

    def test_pdf_gate(self):
        check_pdf(b"%PDF-1.7\n%%EOF\n")
        with self.assertRaises(ValueError):
            check_pdf(b"%PDF-1.7\n")

    def test_semantics_requires_order_and_page_counter(self):
        fixture = Fixture("example", "", Path("unused"), ordered_ids=("ROW1", "ROW2"),
                          repeated_text="HEADER")
        page = Page((595, 842), "HEADER ROW1 ROW2 PAG 1 / 1", {})
        self.assertEqual(semantic_errors(fixture, [page]), [])
        page.text = "HEADER ROW2 ROW1 PAG 2 / 1"
        self.assertEqual(len(semantic_errors(fixture, [page])), 2)

    def test_raster_comparison_preserves_pixels_across_page_size_rounding(self):
        with tempfile.TemporaryDirectory() as tmp:
            before, after = (Path(tmp) / name for name in ("before.png", "after.png"))
            Image.new("RGB", (9, 10), "white").save(before)
            image = Image.new("RGB", (10, 10), "white")
            image.save(after)
            self.assertEqual(page_difference(before, after, 24), 0)
            image.putpixel((1, 1), (0, 0, 0))
            image.save(after)
            self.assertAlmostEqual(page_difference(before, after, 24), .01)

    def test_manifest_rejects_path_outside_corpus(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            outside = base / "outside.html"
            outside.touch()
            corpus = base / "corpus"
            corpus.mkdir()
            manifest = {"fixtures": [{"name": "example", "description": "", "html": "../outside.html"}]}
            (corpus / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "Invalid fixture path"):
                load(corpus)

    def test_candidate_framing_and_concurrent_trial(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            candidate = base / "candidate.py"
            candidate.write_text(FAKE_WORKER, encoding="utf-8")
            command = shlex.join([sys.executable, str(candidate)])
            path = base / "fixture.html"
            path.write_text("<p>Sample</p>", encoding="utf-8")
            with renderer("candidate", command) as render:
                check_pdf(render(path, ""))
                check_pdf(render(path, ""))
            options = {
                "candidate": command, "chromium": None, "warmup": 1, "jobs": 3,
                "seconds": 0, "timeout": 10, "sample_ms": 10, "vcpus": 1,
                "memory_gib": 1, "cpu_rate": .000024, "memory_rate": .0000025,
            }
            result = trial("candidate", [path], 2, options)
            self.assertEqual(result["pdfs"], 6)
            self.assertGreater(result["pdf_per_s"], 0)
            self.assertGreater(result["peak_pss_mib"], 0)


if __name__ == "__main__":
    unittest.main()
