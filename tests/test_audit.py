"""Post-run benchmark auditing retains every attempt and catches regressions."""

from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from reportlab.pdfgen import canvas

from pdfbench.audit import audit_result
from pdfbench.corpus import Fixture
from pdfbench.fidelity import Page


class AuditTests(unittest.TestCase):
    def test_all_attempts_and_semantic_regressions(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "fixture.html"
            fixture = Fixture("fixture", "test", source, min_pages=2, max_pages=2,
                              required_text=("required",), ordered_ids=("ID1", "ID2"),
                              repeated_text="header", page_counter=True)

            def make_pdf(name, pages):
                path = root / name
                pdf = canvas.Canvas(str(path))
                for lines in pages:
                    for index, line in enumerate(lines):
                        pdf.drawString(50, 750 - 20 * index, line)
                    pdf.showPage()
                pdf.save()
                return str(path)

            good = make_pdf("good.pdf", [["header", "required", "ID1", "PAG 1 / 2"],
                                         ["header", "ID2", "PAG 2 / 2"]])
            bad = make_pdf("bad.pdf", [["header", "required", "ID2", "PAG 1 / 2"],
                                       ["ID1", "PAG 2 / 2"]])
            one = make_pdf("one.pdf", [["header", "required", "ID1", "ID2", "PAG 1 / 1"]])
            corrupt = root / "corrupt.pdf"
            corrupt.write_bytes(b"%PDF-1.7\ninvalid\n%%EOF")
            jobs = [{"source": str(source), "artifact": artifact, "error": error}
                    for artifact, error in ((good, None), (bad, None), (one, None),
                                            (str(corrupt), None), (None, None),
                                            (None, "timeout"))]
            report = audit_result({"jobs": jobs}, [fixture])
            self.assertEqual(report, {"mode": "full", "sampling_rule": "100% of attempted jobs",
                                      "attempts": 6, "audited": 6, "valid": 1,
                                      "fidelity_approved": False})
            self.assertEqual(jobs[0]["audit_status"], "valid")
            self.assertIn("pdf_size_breakdown", jobs[0])
            self.assertTrue(any("reordered" in error for error in jobs[1]["audit_errors"]))
            self.assertTrue(any("repeated text" in error for error in jobs[1]["audit_errors"]))
            self.assertTrue(any("Page count" in error for error in jobs[2]["audit_errors"]))
            self.assertTrue(all(job["audit_status"] == "invalid" for job in jobs[1:]))
            self.assertIn("timeout", jobs[-1]["audit_errors"][0])

    def test_unknown_source_and_reaudit_clear_stale_results(self):
        job = {"source": "missing", "artifact": "missing.pdf", "error": None,
               "pdf_size_breakdown": {"stale": 1}, "audit_status": "valid"}
        result = audit_result({"jobs": [job]}, [])
        self.assertEqual(result["valid"], 0)
        self.assertNotIn("pdf_size_breakdown", job)
        self.assertEqual(job["audit_status"], "invalid")

    def test_pdfium_failure_and_semantic_disagreement_are_invalid(self):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            path = root / "valid.pdf"
            pdf = canvas.Canvas(str(path))
            pdf.drawString(50, 750, "required")
            pdf.showPage()
            pdf.save()
            fixture = Fixture("fixture", "test", root / "fixture.html",
                              required_text=("required",), page_counter=False)
            job = {"source": str(fixture.html), "artifact": str(path), "error": None}
            with patch("pdfbench.audit.pdfium_pages", side_effect=ValueError("reader failure")):
                self.assertEqual(audit_result({"jobs": [job]}, [fixture])["valid"], 0)
                self.assertIn("reader failure", job["audit_errors"][0])
            with patch("pdfbench.audit.pdfium_pages", return_value=[Page((1, 1), "", {})]):
                self.assertEqual(audit_result({"jobs": [job]}, [fixture])["valid"], 0)
                self.assertTrue(any("PDFium: Missing text" in error for error in job["audit_errors"]))


if __name__ == "__main__":
    unittest.main()
