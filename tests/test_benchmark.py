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
from pdfbench.performance import percentile, rate_cost, trial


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
