import hashlib
import io
import json
from pathlib import Path
import shlex
import sys
import tempfile
import unittest

from PIL import Image
from pypdf import PdfReader, PdfWriter
from pypdf.generic import ArrayObject, NameObject, NumberObject, StreamObject

from pdfbench.__main__ import audit_jobs, write_report
from pdfbench.corpus import generate, load
from pdfbench.pdf_size import stored_pdf_bytes
from pdfbench.performance import trial
from pdfbench.wpt import classify_error, compare_pdfs_pdfium, load_manifest, run_wpt


def _make_pdf_bytes(color: str, pages: int = 1) -> bytes:
    buf = io.BytesIO()
    imgs = [Image.new("RGB", (100, 140), color) for _ in range(pages)]
    imgs[0].save(buf, format="PDF", save_all=True, append_images=imgs[1:])
    return buf.getvalue()


FAKE_WPT_CANDIDATE = """
import json
import sys

PDF_MAP = {mapping}
for line in sys.stdin:
    path = json.loads(line)['path']
    for key, action in PDF_MAP.items():
        if key in path:
            if action['kind'] == 'error':
                sys.stderr.write(action['message'] + '\\n')
                sys.stderr.flush()
                sys.exit(1)
            payload = bytes.fromhex(action['hex'])
            sys.stdout.buffer.write(str(len(payload)).encode() + b'\\n' + payload)
            sys.stdout.buffer.flush()
            break
"""


class WptAndAuditTests(unittest.TestCase):
    def test_load_manifest_validates_paths_ids_and_hashes(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            test_file = root / "a.html"
            ref_file = root / "a-ref.html"
            test_file.write_text("<p>A</p>", encoding="utf-8")
            ref_file.write_text("<p>A</p>", encoding="utf-8")
            manifest_path = root / "manifest.json"
            manifest = {
                "source_repo": "https://example.invalid/wpt",
                "commit": "abc123",
                "license": "BSD-3-Clause",
                "cases": [
                    {
                        "id": "case-a",
                        "category": "page",
                        "relation": "==",
                        "test": "a.html",
                        "reference": "a-ref.html",
                        "test_sha256": hashlib.sha256(test_file.read_bytes()).hexdigest(),
                        "reference_sha256": hashlib.sha256(ref_file.read_bytes()).hexdigest(),
                    }
                ],
            }
            manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
            loaded = load_manifest(manifest_path)
            self.assertEqual(len(loaded.cases), 1)

            for bad_id in ("../escape", "a/b", ".hidden", ""):
                manifest["cases"][0]["id"] = bad_id
                manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "Invalid or duplicate WPT case id"):
                    load_manifest(manifest_path)
            manifest["cases"][0]["id"] = "case-a"

            manifest["cases"][0]["test_sha256"] = "0" * 64
            manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "SHA-256 mismatch"):
                load_manifest(manifest_path)

            outside = root.parent / f"outside-{root.name}.html"
            outside.write_text("<p>x</p>", encoding="utf-8")
            try:
                manifest["cases"][0]["test"] = f"../{outside.name}"
                manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "outside manifest directory"):
                    load_manifest(manifest_path)
            finally:
                outside.unlink(missing_ok=True)

    def test_shipped_wpt_manifest_loads_and_matches_hashes(self):
        manifest = load_manifest(Path("tests/wpt_print/manifest.json"))
        self.assertEqual(len(manifest.cases), 8)
        self.assertTrue(Path("tests/wpt_print/LICENSE").is_file())

    def test_classify_error_is_strict_to_candidate_unsupported(self):
        self.assertEqual(
            classify_error("candidate", "test render failed: pdf-worker: [styles:unsupported_feature] grid"),
            "unsupported",
        )
        self.assertEqual(
            classify_error("candidate", "test render failed: pdf-worker: unsupported CSS property"),
            "unsupported",
        )
        self.assertEqual(
            classify_error("candidate", "test render failed: [normalization:resource_denied] mailto:"),
            "error",
        )
        self.assertEqual(
            classify_error("weasyprint", "test render failed: NotImplementedError: unsupported"),
            "error",
        )

    def test_compare_pdfs_pdfium_pass_and_visual_diff(self):
        white_one = _make_pdf_bytes("white", pages=1)
        black_one = _make_pdf_bytes("black", pages=1)
        white_two = _make_pdf_bytes("white", pages=2)

        match = compare_pdfs_pdfium(white_one, white_one, dpi=72, pixel_delta=24, max_pixel_fraction=0.005)
        self.assertTrue(match["matched"])
        self.assertEqual(match["max_changed_pixel_fraction"], 0.0)

        diff = compare_pdfs_pdfium(white_one, black_one, dpi=72, pixel_delta=24, max_pixel_fraction=0.005)
        self.assertFalse(diff["matched"])
        self.assertGreater(diff["max_changed_pixel_fraction"], 0.9)

        page_mismatch = compare_pdfs_pdfium(white_one, white_two, dpi=72, pixel_delta=24, max_pixel_fraction=0.005)
        self.assertFalse(page_mismatch["matched"])
        self.assertFalse(page_mismatch["same_page_count"])

    def test_run_wpt_records_all_statuses_including_corrupt_pdf_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            white = _make_pdf_bytes("white")
            black = _make_pdf_bytes("black")
            corrupt = b"%PDF-1.7\ncorrupt\n%%EOF\n"
            names = (
                "pass-test.html", "pass-ref.html",
                "diff-test.html", "diff-ref.html",
                "unsup-test.html", "unsup-ref.html",
                "err-test.html", "err-ref.html",
            )
            files = {}
            for name in names:
                path = root / name
                path.write_text(f"<p>{name}</p>", encoding="utf-8")
                files[name] = hashlib.sha256(path.read_bytes()).hexdigest()

            manifest_path = root / "manifest.json"
            manifest_path.write_text(
                json.dumps(
                    {
                        "source_repo": "https://example.invalid/wpt",
                        "commit": "deadbeef",
                        "license": "BSD-3-Clause",
                        "cases": [
                            {
                                "id": "case-pass",
                                "category": "page",
                                "relation": "==",
                                "test": "pass-test.html",
                                "reference": "pass-ref.html",
                                "test_sha256": files["pass-test.html"],
                                "reference_sha256": files["pass-ref.html"],
                            },
                            {
                                "id": "case-diff",
                                "category": "tables",
                                "relation": "==",
                                "test": "diff-test.html",
                                "reference": "diff-ref.html",
                                "test_sha256": files["diff-test.html"],
                                "reference_sha256": files["diff-ref.html"],
                            },
                            {
                                "id": "case-unsup",
                                "category": "counters",
                                "relation": "==",
                                "test": "unsup-test.html",
                                "reference": "unsup-ref.html",
                                "test_sha256": files["unsup-test.html"],
                                "reference_sha256": files["unsup-ref.html"],
                            },
                            {
                                "id": "case-err",
                                "category": "breaks",
                                "relation": "==",
                                "test": "err-test.html",
                                "reference": "err-ref.html",
                                "test_sha256": files["err-test.html"],
                                "reference_sha256": files["err-ref.html"],
                            },
                        ],
                    }
                ),
                encoding="utf-8",
            )
            mapping = {
                "pass-test.html": {"kind": "pdf", "hex": white.hex()},
                "pass-ref.html": {"kind": "pdf", "hex": white.hex()},
                "diff-test.html": {"kind": "pdf", "hex": white.hex()},
                "diff-ref.html": {"kind": "pdf", "hex": black.hex()},
                "unsup-test.html": {"kind": "error", "message": "pdf-worker: [styles:unsupported_feature] @page\nline2"},
                "unsup-ref.html": {"kind": "pdf", "hex": white.hex()},
                "err-test.html": {"kind": "pdf", "hex": corrupt.hex()},
                "err-ref.html": {"kind": "pdf", "hex": white.hex()},
            }
            worker = root / "worker.py"
            worker.write_text(FAKE_WPT_CANDIDATE.format(mapping=repr(mapping)), encoding="utf-8")
            cmd = shlex.join([sys.executable, str(worker)])
            out = root / "out"
            failed = run_wpt(
                manifest_path,
                ["candidate"],
                {"candidate": cmd, "dpi": 72, "pixel_delta": 24, "max_pixel_fraction": 0.005, "timeout": 10},
                out,
            )
            self.assertTrue(failed)
            report = json.loads((out / "wpt-results.json").read_text(encoding="utf-8"))
            self.assertIn("machine", report)
            self.assertIn("python", report)
            self.assertEqual(
                report["summary"]["candidate"],
                {"total": 4, "pass": 1, "visual_diff": 1, "unsupported": 1, "error": 1},
            )
            statuses = {row["id"]: row["status"] for row in report["results"]}
            self.assertEqual(
                statuses,
                {"case-pass": "pass", "case-diff": "visual_diff", "case-unsup": "unsupported", "case-err": "error"},
            )
            summary_lines = (out / "summary.md").read_text(encoding="utf-8").splitlines()
            unsup_lines = [line for line in summary_lines if "| case-unsup |" in line]
            self.assertEqual(len(unsup_lines), 1)

    def test_stored_pdf_bytes_accounts_fonts_contents_shared_and_xref(self):
        writer = PdfWriter()
        page = writer.add_blank_page(width=200, height=200)
        shared_content = StreamObject()
        shared_content._data = b"q Q"
        shared_ref = writer._add_object(shared_content)
        page[NameObject("/Contents")] = ArrayObject([shared_ref, shared_ref])

        font_stream = StreamObject()
        font_stream._data = b"FONTBYTES123"
        font_ref = writer._add_object(font_stream)
        page[NameObject("/Resources")] = writer._add_object(
            writer._root_object.__class__({
                NameObject("/Font"): writer._root_object.__class__({
                    NameObject("/F1"): writer._root_object.__class__({
                        NameObject("/FontFile2"): font_ref,
                    })
                })
            })
        )
        other_stream = StreamObject()
        other_stream._data = b"METADATA"
        page[NameObject("/Metadata")] = writer._add_object(other_stream)

        xref_stream = StreamObject()
        xref_stream._data = b"XREFDATA"
        xref_stream[NameObject("/Type")] = NameObject("/XRef")
        page[NameObject("/XRefSample")] = writer._add_object(xref_stream)

        buf = io.BytesIO()
        writer.write(buf)
        raw = buf.getvalue()
        reader = PdfReader(io.BytesIO(raw), strict=True)
        breakdown = stored_pdf_bytes(reader, len(raw))
        self.assertEqual(breakdown["font_stream_bytes"], len(b"FONTBYTES123"))
        self.assertEqual(breakdown["content_stream_bytes"], len(b"q Q"))
        self.assertEqual(breakdown["other_stream_bytes"], len(b"METADATA"))
        self.assertEqual(sum(breakdown.values()), len(raw))

        with self.assertRaisesRegex(ValueError, "exceed the PDF file size"):
            stored_pdf_bytes(reader, 1)

    def test_extended_corpus_generates_and_loads(self):
        with tempfile.TemporaryDirectory() as tmp:
            corpus_dir = Path(tmp) / "corpus"
            generate(corpus_dir, extended=True)
            fixtures = load(corpus_dir)
            names = {fixture.name for fixture in fixtures}
            self.assertIn("table-10000", names)
            self.assertIn("dense-text", names)
            self.assertIn("modern-layout", names)
            self.assertIn("mixed-scripts", names)

    def test_trial_respawns_candidate_and_audits_valid_pdfs(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            good = root / "good.html"
            bad = root / "bad.html"
            good.write_text("<p>GOOD_TOKEN</p>", encoding="utf-8")
            bad.write_text("<p>BAD_TOKEN</p>", encoding="utf-8")

            writer = PdfWriter()
            writer.add_blank_page(width=200, height=200)
            # Build a tiny valid PDF with GOOD_TOKEN via Pillow or pypdf: use Report-free text stream
            pdf_buf = io.BytesIO()
            page = writer.pages[0]
            content = StreamObject()
            content._data = b"BT /F1 12 Tf 10 100 Td (GOOD_TOKEN) Tj ET"
            page[NameObject("/Contents")] = writer._add_object(content)
            font_dict = writer._root_object.__class__({
                NameObject("/Type"): NameObject("/Font"),
                NameObject("/Subtype"): NameObject("/Type1"),
                NameObject("/BaseFont"): NameObject("/Helvetica"),
            })
            page[NameObject("/Resources")] = writer._add_object(
                writer._root_object.__class__({
                    NameObject("/Font"): writer._root_object.__class__({
                        NameObject("/F1"): writer._add_object(font_dict)
                    })
                })
            )
            writer.write(pdf_buf)
            good_pdf = pdf_buf.getvalue()

            worker_script = root / "mixed_worker.py"
            worker_script.write_text(
                "import json, sys\n"
                f"GOOD = bytes.fromhex({good_pdf.hex()!r})\n"
                "for line in sys.stdin:\n"
                "    p = json.loads(line)['path']\n"
                "    if 'bad.html' in p:\n"
                "        sys.exit(1)\n"
                "    sys.stdout.buffer.write(str(len(GOOD)).encode() + b'\\n' + GOOD)\n"
                "    sys.stdout.buffer.flush()\n",
                encoding="utf-8",
            )
            cmd = shlex.join([sys.executable, str(worker_script)])
            audit_dir = root / "audited"
            audit_dir.mkdir()
            options = {
                "candidate": cmd, "chromium": None, "warmup": 0, "jobs": 4,
                "seconds": 0, "timeout": 10, "sample_ms": 10, "vcpus": 1,
                "memory_gib": 1, "cpu_rate": .000024, "memory_rate": .0000025,
                "audit_directory": str(audit_dir),
            }
            result = trial("candidate", [good, bad], 1, options)
            # Warmup runs good; measured loop runs good, bad, good, bad -> 2 pdfs, 2 render_failures
            self.assertEqual(result["attempts"], 4)
            self.assertEqual(result["pdfs"], 2)
            self.assertEqual(result["render_failures"], 2)
            self.assertIsNotNone(result["cpu_ms_pdf"])
            self.assertIsNotNone(result["p95_ms"])

            fixtures = load(
                Path(
                    self._write_manifest(root, [
                        {"name": "good", "description": "g", "html": "good.html",
                         "required_text": ["GOOD_TOKEN"], "page_counter": False},
                        {"name": "bad", "description": "b", "html": "bad.html",
                         "required_text": ["BAD_TOKEN"], "page_counter": False},
                    ])
                )
            )
            audit_jobs(result, fixtures, options)
            self.assertEqual(result["audited_valid_pdfs"], 2)
            self.assertEqual(result["audit_failures"], 0)
            self.assertGreater(result["valid_pdf_per_s"], 0)

    @staticmethod
    def _write_manifest(root: Path, fixtures: list[dict]) -> Path:
        (root / "manifest.json").write_text(json.dumps({"fixtures": fixtures}), encoding="utf-8")
        return root

    def test_write_report_audited_and_failure_denominators(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            records = [
                {
                    "case": "invoice",
                    "engine": "candidate",
                    "workers": 1,
                    "repeat": 1,
                    "pdf_per_s": 10.0,
                    "valid_pdf_per_s": 8.0,
                    "audited_valid_pdfs": 8,
                    "audit_failures": 2,
                    "render_failures": 1,
                    "p95_ms": 50.0,
                    "cpu_ms_pdf": 40.0,
                    "peak_pss_mib": 20.0,
                    "modeled_usd_per_1000": 0.01,
                    "modeled_usd_per_1000_valid": 0.0125,
                },
                {
                    "case": "invoice",
                    "engine": "candidate",
                    "workers": 1,
                    "repeat": 2,
                    "batch_error": "timeout",
                },
                {
                    "case": "invoice",
                    "engine": "candidate",
                    "workers": 1,
                    "repeat": 3,
                    "batch_error": "timeout",
                },
            ]
            write_report(out, records, {"context": "test"})
            summary = (out / "summary.md").read_text(encoding="utf-8")
            self.assertIn("Valid PDF/s", summary)
            self.assertIn("Render Failures", summary)
            self.assertIn("Audit Failures", summary)
            self.assertIn("Batch Errors", summary)
            # Failed reps count as 0.0 PDF/s, so median of [10.0, 0.0, 0.0] is 0.00
            self.assertIn("| invoice | candidate | 1 | 3 | 0.00 | 0.00 | 1 | 2 | 2 |", summary)

            # Non-audited run with render_failures should not show Valid PDF/s nan columns
            non_audit_dir = out / "no-audit"
            non_audit_dir.mkdir()
            write_report(non_audit_dir, [{
                "case": "mixed",
                "engine": "candidate",
                "workers": 1,
                "repeat": 1,
                "pdf_per_s": 5.0,
                "render_failures": 2,
                "p95_ms": 20.0,
                "cpu_ms_pdf": 15.0,
                "peak_pss_mib": 12.0,
                "modeled_usd_per_1000": 0.02,
            }], {"context": "test"})
            non_audit_summary = (non_audit_dir / "summary.md").read_text(encoding="utf-8")
            self.assertNotIn("Valid PDF/s", non_audit_summary)
            self.assertIn("Render Failures", non_audit_summary)
            self.assertIn("| mixed | candidate | 1 | 1 | 5.00 | 2 | 0 |", non_audit_summary)


if __name__ == "__main__":
    unittest.main()
